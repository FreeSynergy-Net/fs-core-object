//! The release of the Unicode data the stored compare keys were made with, and the re-key step.
//!
//! A compare key depends on the NFC, the case fold and the character properties of ONE release of the ICU4X data (the path crate names it
//! in `ICU4X_RELEASE`). A library lock of the path crate does not bind this host: the host resolves its own lock. So the host stores the
//! release it ran next to the keys (`fs_member_meta`), and when it starts with another release the words that write refuse
//! (`member-keys-stale`) until `member_rekey` has made every key again under the data this host runs, with a collision check.
//!
//! Pattern: Version stamp beside derived data; the re-key is one transaction (all keys or none).

use std::collections::HashSet;
use std::sync::atomic::Ordering;

use fs_core_format_path::ICU4X_RELEASE;
use fs_objects::codec::{get_id, get_text, id_text, text};

use crate::member_tables::{META, NAME};
use crate::{ObjectHost, Refusal};

const RELEASE_NAME: &str = "icu4x";

/// The release this host runs, as text.
fn release() -> String {
    format!(
        "{}.{}.{}",
        ICU4X_RELEASE.0, ICU4X_RELEASE.1, ICU4X_RELEASE.2
    )
}

impl ObjectHost {
    /// Reads the stored release (stores the current one when there is none) and notes whether the stored keys are stale.
    pub(crate) async fn check_key_release(&self) -> Result<(), Refusal> {
        let c = self.store.begin().await?;
        let r = async {
            let rows = c
                .query(
                    "SELECT value FROM fs_member_meta WHERE name = ?",
                    vec![text(RELEASE_NAME)],
                )
                .await?;
            if let Some(row) = rows.first() {
                return Ok(get_text(row, 0)? != release());
            }
            c.upsert(&META, &["name"], vec![text(RELEASE_NAME), text(&release())])
                .await?;
            Ok(false)
        }
        .await;
        let stale = c.finish(r).await?;
        self.keys_stale.store(stale, Ordering::SeqCst);
        Ok(())
    }

    /// Refuses a write while the stored keys were made by another release.
    pub(crate) fn keys_current(&self) -> Result<(), Refusal> {
        if self.keys_stale.load(Ordering::SeqCst) {
            Err(Refusal::KeysStale)
        } else {
            Ok(())
        }
    }

    /// Makes every compare key of every member again under the Unicode data this host runs, in ONE transaction, and stores the release.
    /// The host's owner calls it (never a wire word, never a person). Nothing is changed when two members of one folder would get the same
    /// key (`key-collision`, with how many) or a root names a format this host does not know (`format-unknown`).
    ///
    /// Only one format exists today (`portable`), so every key is made by it; a second format must make this function ask each member's
    /// root (the exhaustive match in `member_format::word` stops the build until it does).
    pub async fn member_rekey(&self, now: i64) -> Result<usize, Refusal> {
        self.member_tables(now).await?;
        let kinds: Vec<_> = self
            .kinds
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|k| k.members.is_some())
            .cloned()
            .collect();
        let c = self.store.begin().await?;
        let r = async {
            let mut taken = HashSet::new();
            let mut collisions = 0;
            let mut changes = Vec::new();
            for kind in &kinds {
                let Some(m) = &kind.members else { continue };
                let sql = format!(
                    "SELECT t.object, t.{title}, t.{parent}, t.{format} FROM {table} t",
                    title = kind.title,
                    parent = m.parent,
                    format = m.format,
                    table = kind.table.name,
                );
                for row in c.query(&sql, Vec::new()).await? {
                    let (id, name) = (get_id(&row, 0)?, get_text(&row, 1)?);
                    let parent = match row.get(2) {
                        Some(turso::Value::Text(t)) => Some(t.clone()),
                        _ => None,
                    };
                    if parent.is_none() {
                        let word = get_text(&row, 3).map_err(|_| Refusal::FormatUnknown)?;
                        crate::member_format::from_word(&word).ok_or(Refusal::FormatUnknown)?;
                        continue;
                    }
                    let (_, compare) = crate::member_format::stored(
                        fs_core_format_path::PathFormat::Portable,
                        &name,
                    )?;
                    let unique = (
                        m.space_of(&kind.kind),
                        parent.unwrap_or_default(),
                        compare.clone(),
                    );
                    if !taken.insert(unique) {
                        collisions += 1;
                    }
                    changes.push((kind.clone(), m.clone(), id, compare));
                }
            }
            if collisions > 0 {
                return Err(Refusal::KeyCollision(collisions));
            }
            for (kind, m, id, compare) in &changes {
                let sql = format!(
                    "UPDATE {} SET {} = ? WHERE object = ?",
                    kind.table.name, m.key
                );
                c.exec(&sql, vec![text(compare), text(&id_text(*id))])
                    .await?;
                c.exec(
                    &format!("UPDATE {} SET name_key = ? WHERE id = ?", NAME.name),
                    vec![text(compare), text(&id_text(*id))],
                )
                .await?;
            }
            c.upsert(&META, &["name"], vec![text(RELEASE_NAME), text(&release())])
                .await?;
            Ok::<_, Refusal>(changes.len())
        }
        .await;
        let done = match r {
            Ok(n) => c.finish(Ok(n)).await.map_err(Refusal::from),
            Err(e) => {
                let _ = c
                    .finish::<()>(Err(fs_objects::Error::Unavailable("re-key".to_owned())))
                    .await;
                Err(e)
            }
        }?;
        self.keys_stale.store(false, Ordering::SeqCst);
        Ok(done)
    }
}

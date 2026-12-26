//! The release of the Unicode data the stored compare keys were made with, and the re-key step.
//!
//! A compare key depends on the NFC, the case fold and the character properties of ONE release of the ICU4X data (the path crate names it
//! in `ICU4X_RELEASE`). A library lock of the path crate does not bind this host: the host resolves its own lock. So the host stores the
//! release it ran next to the keys (`fs_member_meta`), and when it starts with another release the words that write refuse
//! (`member-keys-stale`) until `member_rekey` has made every key again under the data this host runs, with a collision check.
//!
//! Pattern: Version stamp beside derived data; the re-key is one transaction (all keys or none).

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use fs_core_format_path::ICU4X_RELEASE;
use fs_core_value::ObjectId;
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

    /// Makes every compare key of every member again under the Unicode data this host runs, in ONE transaction, and stores the stamp.
    /// The host's owner calls it (never a wire word, never a person).
    ///
    /// `renames` is the owners' answer to an earlier `key-collision`: members (by id) that get a new name in the same transaction, with
    /// their envelope name, so the collision is gone before any key is written. Nothing at all is changed when two members of one folder
    /// would still get the same key (`key-collision`, with the ids of every member in a clashing group), when a rename names a member
    /// that is no member or a root (`record-unseen`), or a root names a format this host does not know (`format-unknown`). The new keys
    /// are written in two steps (a placeholder first), so two members that swap keys do not trip the unique name index. The re-key is
    /// derived data and writes no activity entry; a rename in it moves the revision of the member (card 86).
    ///
    /// Only one format exists today (`portable`), so every key is made by it; a second format must make this function ask each member's
    /// root (the exhaustive match in `member_format::word` stops the build until it does).
    pub async fn member_rekey(
        &self,
        now: i64,
        renames: &[(ObjectId, String)],
    ) -> Result<usize, Refusal> {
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
        let r = self.rekey_in(&c, &kinds, now, renames).await;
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

    async fn rekey_in(
        &self,
        c: &fs_objects::Conn<'_>,
        kinds: &[std::sync::Arc<crate::KindData>],
        now: i64,
        renames: &[(ObjectId, String)],
    ) -> Result<usize, Refusal> {
        let mut groups: HashMap<(String, String, String), Vec<ObjectId>> = HashMap::new();
        let mut changes = Vec::new();
        let mut renames_seen = 0;
        for kind in kinds {
            let Some(m) = &kind.members else { continue };
            let sql = format!(
                "SELECT t.object, t.{title}, t.{parent}, t.{format} FROM {table} t",
                title = kind.title,
                parent = m.parent,
                format = m.format,
                table = kind.table.name,
            );
            for row in c.query(&sql, Vec::new()).await? {
                let id = get_id(&row, 0)?;
                let rename = renames.iter().find(|(r, _)| *r == id).map(|(_, n)| n);
                let parent = match row.get(2) {
                    Some(turso::Value::Text(t)) => Some(t.clone()),
                    _ => None,
                };
                let Some(parent) = parent else {
                    let word = get_text(&row, 3).map_err(|_| Refusal::FormatUnknown)?;
                    crate::member_format::from_word(&word).ok_or(Refusal::FormatUnknown)?;
                    if rename.is_some() {
                        return Err(Refusal::RecordUnseen);
                    }
                    continue;
                };
                renames_seen += usize::from(rename.is_some());
                let name = rename.cloned().map_or_else(|| get_text(&row, 1), Ok)?;
                let (name, compare) =
                    crate::member_format::stored(fs_core_format_path::PathFormat::Portable, &name)?;
                groups
                    .entry((m.space_of(&kind.kind), parent, compare.clone()))
                    .or_default()
                    .push(id);
                changes.push((kind.clone(), m.clone(), id, name, compare, rename.is_some()));
            }
        }
        if renames_seen != renames.len() {
            return Err(Refusal::RecordUnseen);
        }
        let clashing: Vec<ObjectId> = groups
            .values()
            .filter(|ids| ids.len() > 1)
            .flatten()
            .copied()
            .collect();
        if !clashing.is_empty() {
            return Err(Refusal::KeyCollision(clashing));
        }
        // Step one: every re-keyed name gets a placeholder nobody else can hold (a real key never holds a colon), so a swap is legal.
        for (_, _, id, ..) in &changes {
            let sql = format!("UPDATE {} SET name_key = ? WHERE id = ?", NAME.name);
            let placeholder = format!("rekey:{}", id_text(*id));
            c.exec(&sql, vec![text(&placeholder), text(&id_text(*id))])
                .await?;
        }
        for (kind, m, id, name, compare, renamed) in &changes {
            let sql = format!(
                "UPDATE {} SET {} = ?{} WHERE object = ?",
                kind.table.name,
                m.key,
                if *renamed {
                    format!(", {} = ?", kind.title)
                } else {
                    String::new()
                }
            );
            let mut params = vec![text(compare)];
            if *renamed {
                params.push(text(name));
            }
            params.push(text(&id_text(*id)));
            c.exec(&sql, params).await?;
            c.exec(
                &format!("UPDATE {} SET name_key = ? WHERE id = ?", NAME.name),
                vec![text(compare), text(&id_text(*id))],
            )
            .await?;
            if *renamed {
                fs_objects::envelope::touch(c, *id, Some(name), now).await?;
            }
        }
        c.upsert(&META, &["name"], vec![text(RELEASE_NAME), text(&release())])
            .await?;
        Ok(changes.len())
    }
}

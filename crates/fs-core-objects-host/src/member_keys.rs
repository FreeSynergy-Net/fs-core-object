//! The stamp of the Unicode data the stored compare keys were made with, and the re-key step.
//!
//! A compare key depends on the NFC, the case fold and the character properties of ONE state of the Unicode data. A library lock of the
//! path crate does not bind this host: the host resolves its own lock, and a version number can lie. So the host stores the path crate's
//! `data_stamp()` (a hash over the whole scalar sweep of the data that actually runs) next to the keys (`fs_member_meta`), and when it
//! starts with another stamp the words that write refuse (`member-keys-stale`) until `member_rekey` has made every key again under the data
//! this host runs, with a collision check.
//!
//! Pattern: Version stamp beside derived data; the re-key is one transaction (all keys or none).

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use fs_core_objects_store::codec::{get_id, get_text, id_text, text};
use fs_core_value::ObjectId;
use fs_object_path::data_stamp;

use crate::member_tables::{META, NAME};
use crate::{ObjectHost, Refusal};

/// The name of the stamp row in `fs_member_meta`.
const RELEASE_NAME: &str = "icu4x";

impl ObjectHost {
    /// Reads the stored stamp (stores the current one when there is none) and notes whether the stored keys are stale.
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
                return Ok(get_text(row, 0)? != data_stamp());
            }
            c.upsert(
                &META,
                &["name"],
                vec![text(RELEASE_NAME), text(&data_stamp())],
            )
            .await?;
            Ok(false)
        }
        .await;
        let stale = c.finish(r).await?;
        self.keys_stale.store(stale, Ordering::SeqCst);
        Ok(())
    }

    /// Refuses a write while the stored keys were made under other Unicode data.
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
    /// are written in two steps (a placeholder first), so two members that swap keys do not trip the unique name index. The new keys are
    /// derived data and are not logged; a rename in it is logged as an update by the member's owner (old and new name) and moves the
    /// member's revision.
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
                    .finish::<()>(Err(fs_core_objects_store::Error::Unavailable(
                        "re-key".to_owned(),
                    )))
                    .await;
                Err(e)
            }
        }?;
        self.keys_stale.store(false, Ordering::SeqCst);
        Ok(done)
    }

    async fn rekey_in(
        &self,
        c: &fs_core_objects_store::Conn<'_>,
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
                    let root =
                        crate::member_format::from_word(&word).ok_or(Refusal::FormatUnknown)?;
                    // The re-key makes every key as a portable tree's; a tree of another format would get wrong keys.
                    if root != fs_object_path::PathFormat::Portable {
                        return Err(Refusal::RekeyFormat);
                    }
                    if rename.is_some() {
                        return Err(Refusal::RecordUnseen);
                    }
                    continue;
                };
                renames_seen += usize::from(rename.is_some());
                let old_name = get_text(&row, 1)?;
                let name = rename.cloned().unwrap_or_else(|| old_name.clone());
                let (name, compare) =
                    crate::member_format::stored(fs_object_path::PathFormat::Portable, &name)?;
                groups
                    .entry((m.space_of(&kind.kind), parent, compare.clone()))
                    .or_default()
                    .push(id);
                changes.push(Change {
                    kind: kind.clone(),
                    member: m.clone(),
                    id,
                    old_name,
                    name,
                    compare,
                    renamed: rename.is_some(),
                });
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
        for ch in &changes {
            let sql = format!("UPDATE {} SET name_key = ? WHERE id = ?", NAME.name);
            let placeholder = format!("rekey:{}", id_text(ch.id));
            c.exec(&sql, vec![text(&placeholder), text(&id_text(ch.id))])
                .await?;
        }
        for ch in &changes {
            self.write_change(c, ch, now).await?;
        }
        c.upsert(
            &META,
            &["name"],
            vec![text(RELEASE_NAME), text(&data_stamp())],
        )
        .await?;
        Ok(changes.len())
    }
}

/// One member as the re-key plans it.
struct Change {
    kind: std::sync::Arc<crate::KindData>,
    member: crate::MemberSpec,
    id: ObjectId,
    old_name: String,
    name: String,
    compare: String,
    renamed: bool,
}

impl ObjectHost {
    /// Writes the new key of one member (kind table and name table). A RENAME also moves the envelope name and is logged like a rename by
    /// the owner: one update entry with the old and the new name; the keys alone are derived data and are not logged.
    async fn write_change(
        &self,
        c: &fs_core_objects_store::Conn<'_>,
        ch: &Change,
        now: i64,
    ) -> Result<(), Refusal> {
        let (kind, m, id) = (&ch.kind, &ch.member, ch.id);
        let title = if ch.renamed {
            format!(", {} = ?", kind.title)
        } else {
            String::new()
        };
        let sql = format!(
            "UPDATE {} SET {} = ?{title} WHERE object = ?",
            kind.table.name, m.key
        );
        let mut params = vec![text(&ch.compare)];
        if ch.renamed {
            params.push(text(&ch.name));
        }
        params.push(text(&id_text(id)));
        c.exec(&sql, params).await?;
        c.exec(
            &format!("UPDATE {} SET name_key = ? WHERE id = ?", NAME.name),
            vec![text(&ch.compare), text(&id_text(id))],
        )
        .await?;
        if ch.renamed {
            let revision =
                fs_core_objects_store::envelope::touch(c, id, Some(&ch.name), now).await?;
            let owner = c
                .query(
                    "SELECT attributed_to_id, attributed_to_kind, attributed_to_frozen_copy FROM objects WHERE id = ?",
                    vec![fs_core_objects_store::codec::id_value(id)],
                )
                .await?;
            let owner = owner.first().ok_or(Refusal::RecordUnseen)?;
            let owner = fs_core_objects_store::codec::person_of(owner, 0)?;
            let change = fs_core_objects_store::log::FieldChange {
                field: crate::host::kebab(&kind.title),
                row_key: None,
                old: Some(fs_core_objects_store::log_codec::LogValue::Text(
                    ch.old_name.clone(),
                )),
                new: Some(fs_core_objects_store::log_codec::LogValue::Text(
                    ch.name.clone(),
                )),
            };
            let stamp = fs_core_objects_store::Stamp {
                revision: Some(revision),
                ..fs_core_objects_store::Stamp::default()
            };
            fs_core_objects_store::log::log_stamped(
                c,
                id,
                fs_core_objects_store::log::Kind::Update,
                &owner,
                now,
                &[change],
                &stamp,
            )
            .await?;
        }
        Ok(())
    }
}

//! The links of a kind: a reference field whose target is NOT checked when it is written, and that a read shows as a target only to an asker
//! who sees it.
//!
//! An absent target and a target the asker may not see are ONE state with ONE word, [`DANGLING`]: the reader learns nothing about whether the
//! target exists, and a link never carries a field of its target. Sight is judged again at every read.
//!
//! A reference field with `on_gone = "clear"` is checked when it is written like any reference, and reads as EMPTY (not `dangling`) when its
//! target is gone or unseen.
//!
//! Pattern: Resolver over a read (the same sight clause as every read, applied to the target's kind).

use fs_core_objects_store::Conn;
use fs_core_objects_store::codec::{id_value, parse_id, text};
use fs_core_value::PersonRef;

use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal};

/// What a link shows when its target is absent or not seen by the asker.
pub const DANGLING: &str = "dangling";

impl ObjectHost {
    /// Replaces the value of every link field in `values` by [`DANGLING`] unless the asker sees the live target.
    pub(crate) async fn resolve_links(
        &self,
        c: &Conn<'_>,
        spec: &KindData,
        asker: &PersonRef,
        values: &mut [(String, String)],
    ) -> Result<(), Refusal> {
        if spec.links.is_empty() && spec.on_gone_clear.is_empty() {
            return Ok(());
        }
        for (name, value) in values.iter_mut() {
            let is_link = spec.links.contains(name);
            let clears = spec.on_gone_clear.contains(name);
            if !is_link && !clears {
                continue;
            }
            // A link shows `dangling`; a reference that clears when its target is gone shows nothing (a stored id stays for a restore).
            let gone = if is_link { DANGLING } else { "" };
            let Some(declared) = spec.refs.iter().find(|r| &r.field == name) else {
                gone.clone_into(value);
                continue;
            };
            let seen = match parse_id(value) {
                Some(id) => self.target_seen(c, &declared.target, id, asker).await?,
                None => false,
            };
            if !seen {
                gone.clone_into(value);
            }
        }
        Ok(())
    }

    /// Whether the asker sees the LIVE record `id` of the kind `target` (the same sight clause as every read).
    pub(crate) async fn target_seen(
        &self,
        c: &Conn<'_>,
        target: &str,
        id: fs_core_value::ObjectId,
        asker: &PersonRef,
    ) -> Result<bool, Refusal> {
        // A reference to an abstract host base (`Actor`) is judged by the REAL kind of the object: its registered kind (the type of its
        // row) must hold the base in its ancestry, and the sight clause is that kind's own.
        let real;
        let target_name = if crate::extends::is_poly_base(target) {
            let rows = c
                .query(
                    "SELECT o.type FROM objects o WHERE o.id = ? AND o.deleted IS NULL",
                    vec![id_value(id)],
                )
                .await?;
            let Some(row) = rows.first() else {
                return Ok(false);
            };
            let kind = fs_core_objects_store::codec::get_text(row, 0)?;
            let Ok(k) = self.kind(&kind) else {
                return Ok(false);
            };
            if !k.ancestry.iter().any(|a| a == target) {
                return Ok(false);
            }
            real = kind;
            real.as_str()
        } else {
            target
        };
        let Ok(target) = self.kind(target_name) else {
            return Ok(false);
        };
        let (clause, params) = crate::sight::Seen::of_kind(&target, asker, self.now_ms()).clause();
        let sql = format!(
            "SELECT 1 FROM objects o WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL{clause}"
        );
        let mut all = vec![id_value(id), text(&target.kind)];
        all.extend(params);
        Ok(!c.query(&sql, all).await?.is_empty())
    }

    /// The change log of a record of `spec`, as the asker may read it: a reference with `on_gone` shows empty, before and after, while its
    /// target is gone or unseen (the log holds the raw id; nothing else may hand it out).
    pub(crate) async fn clear_gone_changes(
        &self,
        c: &Conn<'_>,
        spec: &KindData,
        asker: &PersonRef,
        changes: &mut [fs_core_objects_store::log::FieldChange],
    ) -> Result<(), Refusal> {
        use fs_core_objects_store::log_codec::LogValue;
        for change in changes.iter_mut() {
            if !spec.on_gone_clear.contains(&change.field) {
                continue;
            }
            let Some(declared) = spec.refs.iter().find(|r| r.field == change.field) else {
                continue;
            };
            for side in [&mut change.old, &mut change.new] {
                let id = match side {
                    Some(LogValue::Object(id)) => Some(*id),
                    Some(LogValue::Text(t)) => parse_id(t),
                    _ => None,
                };
                let seen = match id {
                    Some(id) => self.target_seen(c, &declared.target, id, asker).await?,
                    None => false,
                };
                if !seen && side.is_some() {
                    *side = Some(LogValue::Text(String::new()));
                }
            }
        }
        Ok(())
    }
}

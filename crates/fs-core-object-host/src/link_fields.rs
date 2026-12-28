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

use fs_core_value::PersonRef;
use fs_objects::Conn;
use fs_objects::codec::{id_value, parse_id, text};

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
            let seen = match (parse_id(value), self.kind(&declared.target)) {
                (Some(id), Ok(target)) => {
                    let (clause, params) = crate::sight::Seen::of_kind(&target, asker).clause();
                    let sql = format!(
                        "SELECT 1 FROM objects o WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL{clause}"
                    );
                    let mut all = vec![id_value(id), text(&target.kind)];
                    all.extend(params);
                    !c.query(&sql, all).await?.is_empty()
                }
                _ => false,
            };
            if !seen {
                gone.clone_into(value);
            }
        }
        Ok(())
    }
}

//! What a nest reads: the sequence of each group, who owns a path, whether two groups are tied already, and the stored approval.
//!
//! Pattern: Query methods over the host's store (read only).

use std::collections::BTreeSet;

use fs_core_objects_store::codec::{get_id, get_int, get_text, id_value, text};
use fs_core_value::{ObjectId, PersonRef};

use crate::group_nest::{Approval, Ends};
use crate::group_tables::{APPROVAL, LIST, NEST};
use crate::{ObjectHost, Refusal};

impl ObjectHost {
    /// The sequence of each of `groups`, in the order of the set (`None` = no nest or release has touched the group yet).
    pub(crate) async fn group_seqs(
        &self,
        groups: &BTreeSet<ObjectId>,
    ) -> Result<Vec<Option<i64>>, Refusal> {
        let ids: Vec<ObjectId> = groups.iter().copied().collect();
        let c = self.store.read().await;
        let mut seen = std::collections::BTreeMap::new();
        for chunk in ids.chunks(400) {
            let marks = vec!["?"; chunk.len()].join(", ");
            let sql = format!("SELECT id, seq FROM fs_group_seq WHERE id IN ({marks})");
            let rows = c
                .query(&sql, chunk.iter().map(|i| id_value(*i)).collect())
                .await?;
            for r in &rows {
                seen.insert(get_id(r, 0)?, get_int(r, 1)?);
            }
        }
        Ok(ids.iter().map(|i| seen.get(i).copied()).collect())
    }

    /// Whether the actor owns every group of `groups`: only then may a refusal say which rule it was (no oracle for groups one does not see).
    pub(crate) async fn owns_all(
        &self,
        actor: &PersonRef,
        groups: &BTreeSet<ObjectId>,
    ) -> Result<bool, Refusal> {
        let ids: Vec<ObjectId> = groups.iter().copied().collect();
        let c = self.store.read().await;
        let mut owned = 0;
        for chunk in ids.chunks(400) {
            let marks = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT COUNT(*) FROM objects WHERE attributed_to_id = ? AND id IN ({marks})"
            );
            let mut params = vec![text(&actor.id.canonical())];
            params.extend(chunk.iter().map(|i| id_value(*i)));
            let rows = c.query(&sql, params).await?;
            owned += rows
                .first()
                .map(|r| get_int(r, 0))
                .transpose()?
                .unwrap_or(0);
        }
        Ok(usize::try_from(owned).unwrap_or(0) == ids.len())
    }

    /// Whether the two groups are tied by a nest (either way) or a list (either way) already.
    pub(crate) async fn tied(&self, a: ObjectId, b: ObjectId) -> Result<bool, Refusal> {
        let c = self.store.read().await;
        for table in [NEST.name, LIST.name] {
            let sql = format!(
                "SELECT 1 FROM {table} WHERE (object = ? AND held = ?) OR (object = ? AND held = ?)"
            );
            let params = vec![id_value(a), id_value(b), id_value(b), id_value(a)];
            if !c.query(&sql, params).await?.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The stored approval of the holder's side for this nest.
    pub(crate) async fn approval_of(&self, ends: Ends<'_>) -> Result<Option<Approval>, Refusal> {
        let c = self.store.read().await;
        let sql = format!(
            "SELECT id, mode, approved_by, made_by FROM {} WHERE object = ? AND held = ?",
            APPROVAL.name
        );
        let rows = c
            .query(&sql, vec![id_value(ends.holder), id_value(ends.held)])
            .await?;
        rows.first()
            .map(|r| {
                Ok(Approval {
                    id: get_id(r, 0)?,
                    mode: get_text(r, 1)?,
                    approved_by: get_text(r, 2)?,
                    made_by: get_text(r, 3)?,
                })
            })
            .transpose()
    }
}

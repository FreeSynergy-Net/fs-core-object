//! The membership guard of a module unit (`ModuleWrite::GuardMember`): the principal is an effective member of a group, and stays one up to
//! the commit.
//!
//! The host reads the groups the group gains the people of (live groups only, through the nests), then the sequence of every one of them,
//! then the walk again (a nest that moved in between starts it again, `Limits::max_retries`), then the person edges. Every sequence it read
//! becomes a `Reading` of the unit: the sequence of a group moves on every change of its people, its nests and its trash, so a racing removal
//! of the edge, of a nest link on the way or a trash of a group on it refuses the whole unit and nothing is stored. Reading all the groups the
//! walk met (not only the path) is the safe superset: every edge and every nest of the path is among them.
//!
//! Pattern: Specification checked twice (read, then relied on inside the transaction as a `Reading`).

use fs_core_objects_store::Reading;
use fs_core_objects_store::codec::{id_value, text};
use fs_core_value::{ObjectId, PersonRef};

use crate::group_tables::seq_reading;
use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal};

impl ObjectHost {
    /// The readings that hold `person` an effective member of `group` (of the group kind `spec`) until the commit, or `guard-failed`
    /// (one code for a group that is not live, not of the kind, no group kind, and a person who is no member).
    pub(crate) async fn member_guard<'a>(
        &self,
        spec: &KindData,
        group: ObjectId,
        person: &PersonRef,
        now: i64,
    ) -> Result<Vec<Reading<'a>>, Refusal> {
        if spec.group.is_none() {
            return Err(Refusal::GuardFailed);
        }
        // The tables of the people of a group exist once a group word has written; a guard before that finds no edge.
        self.group_tables(now).await?;
        for _ in 0..=self.limits.max_retries {
            let reach = self.nest_reach_in(group, true, true).await?;
            let seqs = self.group_seqs(&reach.groups).await?;
            if self.nest_reach_in(group, true, true).await?.groups != reach.groups {
                continue;
            }
            if !self.is_live_of_kind(&spec.kind, group).await?
                || !self.edge_in(&reach.groups, person).await?
            {
                return Err(Refusal::GuardFailed);
            }
            return Ok(reach
                .groups
                .iter()
                .zip(seqs)
                .map(|(g, seen)| seq_reading(*g, seen))
                .collect());
        }
        Err(Refusal::Changed)
    }

    async fn is_live_of_kind(&self, kind: &str, group: ObjectId) -> Result<bool, Refusal> {
        let c = self.store.read().await;
        let sql = "SELECT 1 FROM objects o WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL";
        Ok(!c
            .query(sql, vec![id_value(group), text(kind)])
            .await?
            .is_empty())
    }

    /// Whether `person` has a person edge in one of the live `groups`.
    async fn edge_in(
        &self,
        groups: &std::collections::BTreeSet<ObjectId>,
        person: &PersonRef,
    ) -> Result<bool, Refusal> {
        let ids: Vec<ObjectId> = groups.iter().copied().collect();
        let c = self.store.read().await;
        for chunk in ids.chunks(400) {
            let marks = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT 1 FROM fs_group_person p JOIN objects o ON o.id = p.object \
                 WHERE p.object IN ({marks}) AND o.deleted IS NULL AND p.person = ? LIMIT 1"
            );
            let mut params: Vec<_> = chunk.iter().map(|i| id_value(*i)).collect();
            params.push(text(&person.id.canonical()));
            if !c.query(&sql, params).await?.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

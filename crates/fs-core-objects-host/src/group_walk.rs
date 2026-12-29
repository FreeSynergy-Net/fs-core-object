//! The walks over the nests of groups: every group a start group reaches DOWN (the groups whose people it gains) or UP (the groups that
//! gain its people), over every group still stored (a TRASHED group stays on the path: restoring it must not close a cycle; the reads that show people skip trashed groups, this guard walk does not), with the number of levels. Both are bounded by the number of groups one walk may meet and by
//! the compiled depth ceiling, so a stored graph can never make a walk run away.
//!
//! Pattern: breadth-first walk with a visited set, one query per level (the frontier in chunks).

use std::collections::BTreeSet;

use fs_core_objects_store::codec::{get_id, id_value};
use fs_core_value::ObjectId;

use crate::group_spec::MAX_DEPTH_CEILING;
use crate::{ObjectHost, Refusal};

/// The ids of one frontier a query takes at once.
const CHUNK: usize = 400;

/// What a walk met: the start and every group it reached, and how many levels below (or above) the start it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reach {
    /// The start and every live group reached, in id order.
    pub(crate) groups: BTreeSet<ObjectId>,
    /// The levels the walk went (0 = the start has no edge).
    pub(crate) height: u32,
}

impl ObjectHost {
    /// The groups `start` reaches over nest edges, trashed groups included: `down` follows holder to held (the groups whose people `start` gains), else held to
    /// holder (the groups that gain the people of `start`).
    pub(crate) async fn nest_reach(&self, start: ObjectId, down: bool) -> Result<Reach, Refusal> {
        self.nest_reach_in(start, down, false).await
    }

    /// The walk of `nest_reach`; with `live_only` a trashed group is not entered (it conveys no people: the walk of a membership).
    pub(crate) async fn nest_reach_in(
        &self,
        start: ObjectId,
        down: bool,
        live_only: bool,
    ) -> Result<Reach, Refusal> {
        let (from, to) = if down {
            ("object", "held")
        } else {
            ("held", "object")
        };
        let mut groups = BTreeSet::from([start]);
        let mut frontier = vec![start];
        let mut height = 0;
        let c = self.store.read().await;
        while !frontier.is_empty() {
            let mut next = BTreeSet::new();
            for chunk in frontier.chunks(CHUNK) {
                let marks = vec!["?"; chunk.len()].join(", ");
                let live = if live_only {
                    " AND o.deleted IS NULL"
                } else {
                    ""
                };
                let sql = format!(
                    "SELECT n.{to} FROM fs_group_nest n JOIN objects o ON o.id = n.{to} \
                     WHERE n.{from} IN ({marks}){live}"
                );
                let rows = c
                    .query(&sql, chunk.iter().map(|i| id_value(*i)).collect())
                    .await?;
                for row in &rows {
                    let id = get_id(row, 0)?;
                    if groups.insert(id) {
                        next.insert(id);
                    }
                }
            }
            if groups.len() > self.limits.max_nest_nodes {
                return Err(Refusal::NestTooWide);
            }
            if next.is_empty() {
                break;
            }
            height += 1;
            if height > u32::from(MAX_DEPTH_CEILING) {
                return Err(Refusal::NestTooDeep);
            }
            frontier = next.into_iter().collect();
        }
        Ok(Reach { groups, height })
    }
}

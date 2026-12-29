//! Who may manage a group: its OWNER, or (one hop only) an effective member of its managers group. The rule is ONE pure function
//! ([`GroupManage::may_manage`]); the host reads its inputs in ONE query ([`ObjectHost::rights_of`]) so the owner and the managers a decision
//! relies on were true at the same moment.
//!
//! The managers group counts only while it is LIVE and of the same name space: a trashed, purged, other-space or unset managers group is no
//! managers at all (fail closed). The walk that decides whether a person is an effective member uses HOST sight (every edge) but never
//! goes through a trashed group, so a rights decision never rests on a group that is in the trash. A mirrored group follows the same rule;
//! the writing words refuse it as before.
//!
//! A group may be its own managers group only when its owner says so explicitly (`group-managers-self` otherwise): then its members manage it,
//! by the owner's choice.
//!
//! Pattern: Specification (the pure rule) over a Value object (the rights read in one unit).

use std::collections::BTreeSet;

use fs_core_objects_store::codec::{get_int, get_opt_text, get_text, id_value, parse_id, text};
use fs_core_value::{ObjectId, Reference};

use crate::group_managers_tables::MANAGERS;
use crate::group_spec::{MAX_DEPTH_CEILING, ORIGIN_MIRRORED};
use crate::{ObjectHost, Refusal};

/// The ids one query takes at once.
const CHUNK: usize = 400;

/// Where the actor stands towards the managers group of a group, as far as the rule needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagersView {
    /// No managers: none is set, or the set one is trashed, purged or of another name space.
    NoManagers,
    /// A live managers group, and the actor is an effective member of it.
    Manager,
    /// A live managers group, and the actor is not in it.
    NotManager,
}

/// The rule of who manages a group.
///
/// Pattern: Specification - one pure rule, the same for every word that writes the edges of a group.
pub struct GroupManage;

impl GroupManage {
    /// Whether `actor` manages a group owned by `group_owner` whose managers stand as `managers`: the owner, or a member of the managers
    /// group. The managers group's own managers have no say here (one hop).
    #[must_use]
    pub fn may_manage(actor: &Reference, group_owner: &Reference, managers: ManagersView) -> bool {
        actor == group_owner || managers == ManagersView::Manager
    }
}

/// What the rights of a group rest on, read in ONE query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManageRights {
    /// The revision of the group (what a write under these rights compares and sets).
    pub revision: u64,
    /// The owner of the group.
    pub owner: Reference,
    /// Whether the identity service is the truth of the group (the writing words refuse it).
    pub mirrored: bool,
    /// The managers group, only while it is live and of the same name space.
    pub managers: Option<ObjectId>,
    /// The managers group as it is stored, live or not (the log of a change shows it).
    pub stored: Option<ObjectId>,
}

/// A decision and the rights it was made under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManageDecision {
    /// Whether the actor may manage the group.
    pub may: bool,
    /// The rights read for it.
    pub rights: ManageRights,
    /// The groups the decision rested on (the managers group and every live group below it) with their sequence as it was read BEFORE
    /// the edges: a write that relies on the decision carries these as readings, so a change of any of them re-decides it.
    pub walked: Vec<(ObjectId, Option<i64>)>,
}

impl ObjectHost {
    /// The rights of the live group `group` of `kind`: revision, owner, origin and the managers hop, from ONE query (so they are of one
    /// moment). The group is `record-unseen` when absent, trashed or of another kind.
    pub(crate) async fn rights_of(
        &self,
        kind: &str,
        group: ObjectId,
    ) -> Result<ManageRights, Refusal> {
        let (spec, g) = self.group_of_kind(kind)?;
        self.group_managers_tables(0).await?;
        let sql = format!(
            "SELECT o.rev, o.attributed_to_id, t.{}, m.managers, mo.type \
             FROM objects o JOIN {} t ON t.object = o.id \
             LEFT JOIN {} m ON m.object = o.id \
             LEFT JOIN objects mo ON mo.id = m.managers AND mo.deleted IS NULL \
             WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL",
            g.origin, spec.table.name, MANAGERS.name
        );
        let rows = {
            let c = self.store.read().await;
            c.query(&sql, vec![id_value(group), text(&spec.kind)])
                .await?
        };
        let row = rows.first().ok_or(Refusal::RecordUnseen)?;
        let stored = get_opt_text(row, 3)?
            .map(|t| parse_id(&t).ok_or(Refusal::Unavailable))
            .transpose()?;
        let managers = match (stored, get_opt_text(row, 4)?) {
            (Some(id), Some(managers_kind)) => self
                .group_of_kind(&managers_kind)
                .ok()
                .filter(|(_, mg)| mg.space_of(&managers_kind) == g.space_of(kind))
                .map(|_| id),
            _ => None,
        };
        Ok(ManageRights {
            revision: u64::try_from(get_int(row, 0)?).map_err(|_| Refusal::Unavailable)?,
            owner: Reference::parse(&get_text(row, 1)?).map_err(|_| Refusal::Unavailable)?,
            mirrored: get_text(row, 2)? == ORIGIN_MIRRORED,
            managers,
            stored,
        })
    }

    /// Whether `actor` may manage `group` of `kind`, with the rights and the groups the answer rests on.
    ///
    /// The order is fixed: the rights, the walk below the managers group, the sequence of every group of the walk, the walk again (it must
    /// be the same set, else `changed`), and only then the person edges. A walk over `Limits::max_nest_nodes` or the depth ceiling is no
    /// manager (never a decision on a partial walk). The writing word carries `walked` as readings inside its unit (a change of a sequence
    /// is `tree-moved`, the word decides again, bounded by `max_retries`): a person edge anywhere in the walk, a nest or release, a
    /// trash or restore of a group of it all bump a sequence, so a manager taken out at the moment of the decision does not pass.
    pub(crate) async fn group_may_manage(
        &self,
        kind: &str,
        group: ObjectId,
        actor: &Reference,
    ) -> Result<ManageDecision, Refusal> {
        let rights = self.rights_of(kind, group).await?;
        let (view, walked) = match rights.managers {
            None => (ManagersView::NoManagers, Vec::new()),
            Some(m) => {
                let Some(first) = self.live_below(m).await? else {
                    return Ok(ManageDecision {
                        may: actor == &rights.owner,
                        rights,
                        walked: Vec::new(),
                    });
                };
                let seqs = self.group_seqs(&first).await?;
                if self.live_below(m).await?.as_ref() != Some(&first) {
                    return Err(Refusal::Changed);
                }
                let view = if self.member_in(&first, actor).await? {
                    ManagersView::Manager
                } else {
                    ManagersView::NotManager
                };
                (view, first.into_iter().zip(seqs).collect())
            }
        };
        Ok(ManageDecision {
            may: GroupManage::may_manage(actor, &rights.owner, view),
            rights,
            walked,
        })
    }

    /// The live group `start` and every live group below it (a group it holds, over nest edges), or `None` when the walk met more groups
    /// than `Limits::max_nest_nodes` or went deeper than the compiled ceiling. It never goes through a trashed group.
    pub(crate) async fn live_below(
        &self,
        start: ObjectId,
    ) -> Result<Option<BTreeSet<ObjectId>>, Refusal> {
        self.group_tables(0).await?;
        let mut seen = BTreeSet::from([start]);
        let mut frontier = vec![start];
        let mut levels = 0;
        while !frontier.is_empty() {
            let c = self.store.read().await;
            let mut next = Vec::new();
            for chunk in frontier.chunks(CHUNK) {
                let marks = vec!["?"; chunk.len()].join(", ");
                let sql = format!(
                    "SELECT n.held FROM fs_group_nest n JOIN objects o ON o.id = n.held \
                     WHERE n.object IN ({marks}) AND o.deleted IS NULL"
                );
                let ids = chunk.iter().map(|i| id_value(*i)).collect();
                for row in c.query(&sql, ids).await? {
                    let id = fs_core_objects_store::codec::get_id(&row, 0)?;
                    if seen.insert(id) {
                        next.push(id);
                    }
                }
            }
            levels += 1;
            if seen.len() > self.limits.max_nest_nodes || levels > u32::from(MAX_DEPTH_CEILING) {
                return Ok(None);
            }
            frontier = next;
        }
        Ok(Some(seen))
    }

    /// Whether `person` is in the live group `start` or in a live group below it. A graph over a bound answers no.
    pub(crate) async fn effective_member(
        &self,
        start: ObjectId,
        person: &Reference,
    ) -> Result<bool, Refusal> {
        let Some(groups) = self.live_below(start).await? else {
            return Ok(false);
        };
        self.member_in(&groups, person).await
    }

    /// Whether `person` has a person edge in one of `groups`.
    pub(crate) async fn member_in(
        &self,
        groups: &BTreeSet<ObjectId>,
        person: &Reference,
    ) -> Result<bool, Refusal> {
        let who = text(&person.canonical());
        let groups: Vec<ObjectId> = groups.iter().copied().collect();
        let c = self.store.read().await;
        for chunk in groups.chunks(CHUNK) {
            let marks = vec!["?"; chunk.len()].join(", ");
            let sql = format!(
                "SELECT 1 FROM fs_group_person WHERE person = ? AND object IN ({marks}) LIMIT 1"
            );
            let mut params = vec![who.clone()];
            params.extend(chunk.iter().map(|i| id_value(*i)));
            if !c.query(&sql, params).await?.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

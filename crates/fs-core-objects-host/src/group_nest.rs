//! The words that tie a group to another: `group_nest` (the holder gains the people of the held group) and `group_release` (undo).
//!
//! A nest is PLANNED and then WRITTEN under what the plan read. The plan walks the nests below the held group and above the holder
//! (`group_walk.rs`), reads the sequence of every group those walks met, decides (cycle, depth, one relation per pair) after a second
//! walk, and builds the rows. The write bumps the sequence of both ends and re-reads every other one inside the unit; a nest or release
//! that committed in between changed one of them, the write answers `Moved`, and the word plans again, up to `Limits::max_retries`. So
//! two crossing nestings, and two chains that together would go too deep, cannot both pass.
//!
//! A refusal that names a rule (`nest-too-deep`, `nest-too-wide`, `group-held-twice`) folds into `nest-refused` unless the asker owns every
//! group of the path; `nest-cycle` stays UNFOLDED on purpose: it is the one bit that a path exists, and it is told only after the stored
//! approval of both sides has shown the asker may know the held group at all.
//!
//! Pattern: Optimistic concurrency - read, decide, write under the values read, retry a bounded number of times.

use std::collections::BTreeSet;

use fs_core_objects_store::log::{FieldChange, Kind};
use fs_core_objects_store::log_codec::LogValue;
use fs_core_objects_store::{
    Need, Put, Reading, Require, RowRemove, RowWrite, Stamp, Unit, new_id, put_and_log,
};
use fs_core_value::{BasicValue, ObjectId, PersonRef, Revision};
use fs_door_client::WriteGrant;

use crate::group_tables::{APPROVAL, nest_row, seq_bump, seq_reading};
use crate::host::Created;
use crate::{ObjectHost, Refusal, caller};

/// What a plan decided and the unit relies on.
pub(crate) struct NestPlan {
    /// The group the unit is an `Update` of (the one the actor owns), its kind and its revision.
    pub(crate) on: ObjectId,
    pub(crate) on_kind: String,
    pub(crate) rev: u64,
    /// Whether the actor must own `on` (a nest: the holder's owner; a release: the owner of either end, checked by the plan).
    pub(crate) owned: bool,
    /// The other end, its kind: it must be live.
    pub(crate) other: ObjectId,
    pub(crate) other_kind: String,
    pub(crate) rows: Vec<RowWrite<'static>>,
    pub(crate) readings: Vec<Reading<'static>>,
    pub(crate) removes: Vec<RowRemove<'static>>,
    pub(crate) change: FieldChange,
}

/// The two ends of a nest and the kinds they are of.
#[derive(Clone, Copy)]
pub(crate) struct Ends<'a> {
    pub(crate) holder_kind: &'a str,
    pub(crate) holder: ObjectId,
    pub(crate) held_kind: &'a str,
    pub(crate) held: ObjectId,
}

impl ObjectHost {
    /// The holder gains the people of `held`: only the owner of the holder, only with the approval of the holder's side stored (the flow
    /// that asks and approves is another head), never a cycle, never deeper than `max_depth`, never a pair that is tied already.
    pub async fn group_nest(
        &self,
        holder_kind: &str,
        holder: ObjectId,
        held_kind: &str,
        held: ObjectId,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let ends = Ends {
            holder_kind,
            holder,
            held_kind,
            held,
        };
        let actor = caller::person(grant.call())?;
        self.group_tables(now).await?;
        for _ in 0..=self.limits.max_retries {
            let plan = self.nest_plan(ends, &actor, now).await?;
            match self.nest_write(plan, &actor, now).await {
                Err(Refusal::TreeMoved | Refusal::Changed) => {}
                done => return done,
            }
        }
        Err(Refusal::NestRaced)
    }

    /// Reads and decides a nest: the sequences first, the walks that decide after them.
    pub(crate) async fn nest_plan(
        &self,
        ends: Ends<'_>,
        actor: &PersonRef,
        now: i64,
    ) -> Result<NestPlan, Refusal> {
        let (hs, hg) = self.group_of_kind(ends.holder_kind)?;
        let (ts, tg) = self.group_of_kind(ends.held_kind)?;
        if hg.space_of(ends.holder_kind) != tg.space_of(ends.held_kind) {
            return Err(Refusal::GroupSpaceDiffers);
        }
        let (rev, owner, origin) = self.group_state(&hs, &hg, ends.holder).await?;
        if owner != actor.id.canonical() {
            return Err(Refusal::RecordUnseen);
        }
        // The stored approval comes FIRST and answers ONE code whether or not the held group exists, so the nest says nothing about a
        // group the actor neither owns nor holds an approval for. The side that widens (the holder) approved, and the side that asked
        // (the held group's owner) made the request: an approval of one writer alone is none.
        let approval = self
            .approval_of(ends)
            .await?
            .ok_or(Refusal::ApprovalMissing)?;
        let (_, held_owner, held_origin) =
            self.group_state(&ts, &tg, ends.held)
                .await
                .map_err(|e| match e {
                    Refusal::RecordUnseen => Refusal::ApprovalMissing,
                    other => other,
                })?;
        if approval.approved_by != owner || approval.made_by != held_owner {
            return Err(Refusal::ApprovalMissing);
        }
        if origin == crate::group_spec::ORIGIN_MIRRORED
            || held_origin == crate::group_spec::ORIGIN_MIRRORED
        {
            return Err(Refusal::GroupMirrored);
        }
        // Read: every walk, then the sequence of every group the walks met.
        let down = self.nest_reach(ends.held, true).await?;
        let up = self.nest_reach(ends.holder, false).await?;
        let met: BTreeSet<ObjectId> = down.groups.union(&up.groups).copied().collect();
        let seqs = self.group_seqs(&met).await?;
        // Decide: walk again; a graph that changed under the first walk is planned again.
        let (down2, up2) = (
            self.nest_reach(ends.held, true).await?,
            self.nest_reach(ends.holder, false).await?,
        );
        if down2 != down || up2 != up {
            return Err(Refusal::TreeMoved);
        }
        if ends.holder == ends.held || down.groups.contains(&ends.holder) {
            return Err(Refusal::NestCycle);
        }
        let seen_all = self.owns_all(actor, &met).await?;
        let refuse = |specific: Refusal| {
            if seen_all {
                specific
            } else {
                Refusal::NestRefused
            }
        };
        let depth = u32::from(hg.max_depth.min(tg.max_depth));
        if up.height + 1 + down.height > depth {
            return Err(refuse(Refusal::NestTooDeep));
        }
        if self.tied(ends.holder, ends.held).await? {
            return Err(refuse(Refusal::GroupHeldTwice));
        }
        let mut rows = vec![nest_row(
            new_id(now)?,
            ends.holder,
            ends.held,
            &approval.mode,
            &approval.approved_by,
            actor,
            now,
        )];
        let mut readings = Vec::new();
        for (group, seen) in met.iter().zip(&seqs) {
            if *group == ends.holder || *group == ends.held {
                let (row, reading) = seq_bump(*group, *seen);
                rows.push(row);
                readings.push(reading);
            } else {
                readings.push(seq_reading(*group, *seen));
            }
        }
        Ok(NestPlan {
            on: ends.holder,
            on_kind: ends.holder_kind.to_owned(),
            other: ends.held,
            other_kind: ends.held_kind.to_owned(),
            rev,
            owned: true,
            rows,
            readings,
            removes: vec![RowRemove {
                table: &APPROVAL,
                id: approval.id,
            }],
            change: FieldChange {
                field: "nested".to_owned(),
                row_key: Some(ends.held.canonical()),
                old: None,
                new: Some(LogValue::Object(ends.held)),
            },
        })
    }

    /// Writes a planned nest or release as an `Update` of the group the actor owns (`plan.holder`) under its readings.
    pub(crate) async fn nest_write(
        &self,
        plan: NestPlan,
        actor: &PersonRef,
        now: i64,
    ) -> Result<Created, Refusal> {
        let unit = Unit {
            object: plan.on,
            put: Put::Update {
                expect: Revision::from_number(plan.rev).ok_or(Refusal::Changed)?,
                name: None,
            },
            activity: Kind::Update,
            actor,
            now,
            rows: plan.rows,
            changes: vec![plan.change],
            stamp: Stamp::default(),
            requires: vec![
                Require {
                    field: crate::change_rows::RECORD.to_owned(),
                    object: plan.on,
                    kind: &plan.on_kind,
                    need: Need::Live,
                    owner: plan.owned.then_some(actor),
                    any_of: Vec::new(),
                    revision: None,
                },
                Require {
                    field: "held".to_owned(),
                    object: plan.other,
                    kind: &plan.other_kind,
                    need: Need::Live,
                    owner: None,
                    any_of: Vec::new(),
                    revision: None,
                },
            ],
            readings: plan.readings,
            removes: plan.removes,
        };
        let revision = put_and_log(&self.store, &unit).await.map_err(|e| match e {
            fs_core_objects_store::Error::Required { field }
                if field == crate::change_rows::RECORD =>
            {
                Refusal::RecordUnseen
            }
            fs_core_objects_store::Error::Required { field } => Refusal::ReferenceUnseen(field),
            fs_core_objects_store::Error::NotFound(_) => Refusal::RecordUnseen,
            other => other.into(),
        })?;
        Ok(Created {
            id: plan.on,
            revision: revision.number(),
        })
    }
}

/// A stored approval of a nest: its row, the direction word and who approved.
pub(crate) struct Approval {
    pub(crate) id: ObjectId,
    pub(crate) mode: String,
    pub(crate) approved_by: String,
    pub(crate) made_by: String,
}

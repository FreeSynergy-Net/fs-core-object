//! `items_apply`: several item operations on the parts of ONE container in ONE unit.
//!
//! The operations run one after the other over a working copy of the part rows (so two puts at the end get two keys, a move sees the row a
//! put made before it), the rows and removals are merged (a row written twice is written once; a row written and then removed is not
//! written), and the part rules (unique, names, one-of, max) are verified on the END state of the whole batch: removing a card AND the
//! connectors that name it passes where a lone remove answers `still-named`. One unit, one revision, one activity.
//!
//! A batch that removes every row and adds every row again can need up to twice the sum of the part maxima and is refused as too long: the
//! caller splits it in two batches.
//!
//! The revision the unit expects is the one the FIRST load saw; a later change of the container makes the write answer `changed` and the
//! batch runs again, bounded by `Limits::max_retries`. A row that a put made and a later operation of the same batch removed is not written,
//! but the log of the unit keeps both changes (the batch is one activity that says what was asked).
//!
//! Pattern: Unit of work over the store, as the single item words; Composite - a batch is a list of the same small plans.

use fs_core_door_client::WriteGrant;
use fs_core_value::ObjectId;
use fs_object::Place;
use fs_objects::log::{FieldChange, Kind};
use fs_objects::{Need, Put, Require, Stamp, Unit, put_and_log};

use crate::change_rows::record;
use crate::item_batch_rows::{Gone, Written, merge, written_as_tried};
use crate::item_plans::{Act, Ctx};
use crate::item_words::checked_fields;
use crate::items::{Loaded, id_of, part_of};
use crate::{ObjectHost, Refusal, caller};

/// One operation of a batch, on one part of the container.
#[derive(Clone, Debug)]
pub enum ItemOp {
    /// A new part at `place` (`item = None`), or the named fields of an existing part replaced (`item = Some((id, content_etag))`).
    Put {
        /// The part.
        part: String,
        /// The part row to replace and the content etag read for it; `None` makes a new one.
        item: Option<(ObjectId, String)>,
        /// Where a new part goes (`Place::Last` for a replace).
        place: Place,
        /// The fields, by their kebab names, as text.
        given: Vec<(String, String)>,
    },
    /// A part moved inside its container (the etag read for it).
    Move {
        /// The part.
        part: String,
        /// The part row and its etag.
        item: (ObjectId, String),
        /// Where it goes.
        place: Place,
    },
    /// A part removed (the etag read for it).
    Remove {
        /// The part.
        part: String,
        /// The part row and its etag.
        item: (ObjectId, String),
    },
}

/// The most operations of one batch, whatever the kind says (the unit stays bounded).
pub const MAX_BATCH: usize = 8192;

/// A refusal of one attempt, and whether the write lost a race on the container's revision (so a new read may succeed).
pub(crate) struct Tried(pub(crate) Refusal, pub(crate) bool);

impl From<Refusal> for Tried {
    fn from(r: Refusal) -> Self {
        Self(r, false)
    }
}

impl ItemOp {
    fn part(&self) -> &str {
        match self {
            Self::Put { part, .. } | Self::Move { part, .. } | Self::Remove { part, .. } => part,
        }
    }

    /// The part, the plan act and the given fields of the operation.
    fn split(&self) -> (&String, Act, &[(String, String)]) {
        match self {
            Self::Put {
                part,
                item,
                place,
                given,
            } => (part, Act::Put(item.clone(), *place), given.as_slice()),
            Self::Move { part, item, place } => {
                (part, Act::Move(item.0, item.1.clone(), *place), &[][..])
            }
            Self::Remove { part, item } => (part, Act::Remove(item.0, item.1.clone()), &[][..]),
        }
    }

    /// The existing row the operation names (`None` for a new part).
    fn item_id(&self) -> Option<ObjectId> {
        match self {
            Self::Put { item, .. } => item.as_ref().map(|i| i.0),
            Self::Move { item, .. } | Self::Remove { item, .. } => Some(item.0),
        }
    }
}

impl ObjectHost {
    /// Runs `ops` on the parts of `container` (a record of `kind` the caller owns) in ONE unit: either every operation is written, or
    /// nothing. The part rules are checked on the end state of the whole batch.
    ///
    /// # Errors
    /// an empty batch, one longer than the sum of the part maxima of the kind (and never over [`MAX_BATCH`]) is `value-invalid` (an item named twice is too); the refusals of the item words (`record-unseen`, `part-unknown`, `part-full`, `item-unseen`,
    /// `changed`, field refusals) and the part rules (`duplicate`, `sum-mismatch`, `still-named`, `name-unknown`) on the end state.
    pub async fn items_apply(
        &self,
        kind: &str,
        container: ObjectId,
        ops: &[ItemOp],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<(), Refusal> {
        self.items_apply_with(kind, container, None, &[], ops, grant, now)
            .await
    }

    /// `items_apply` and, in the SAME unit, the record's own fields: `own` names fields of the record row (the same names and checks
    /// as `update`: a read-only field, a part field or an unknown name is refused), written with the part rows under one revision and
    /// one activity, so either every part operation and every record field lands or nothing does. The record row is read again at
    /// every attempt; a racing writer makes the write answer `changed` and the batch runs again, as for the parts alone.
    ///
    /// # Errors
    /// As [`ObjectHost::items_apply`], and the refusals of a record field (`field-unknown`, `field-read-only`, `value-invalid`,
    /// `reference-unseen`).
    #[allow(clippy::too_many_arguments)]
    pub async fn items_apply_with(
        &self,
        kind: &str,
        container: ObjectId,
        expect: Option<u64>,
        own: &[(String, String)],
        ops: &[ItemOp],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<(), Refusal> {
        let spec = self.kind(kind)?;
        // The record's own fields are written under the revision the CALLER read (a stale form never overwrites newer fields): without
        // it a call with `own` is refused, and a lost race on it is `changed`, never retried.
        let expect = match (own.is_empty(), expect) {
            (true, _) => None,
            (false, Some(e)) => {
                Some(fs_core_value::Revision::from_number(e).ok_or(Refusal::Changed)?)
            }
            (false, None) => return Err(Refusal::MissingField("expect".to_owned())),
        };
        // The bound is data: the parts of the kind can hold at most the sum of their maxima, so a batch longer than that cannot be valid.
        let most = spec
            .parts
            .iter()
            .map(|p| p.max as usize)
            .sum::<usize>()
            .clamp(1, MAX_BATCH);
        let mut named = std::collections::HashSet::new();
        let named_twice = ops
            .iter()
            .filter_map(|o| o.item_id().map(|id| (o.part(), id)))
            .any(|key| !named.insert(key));
        if (ops.is_empty() && own.is_empty()) || ops.len() > most || named_twice {
            return Err(Refusal::Invalid(vec![fs_objects::Problem {
                field: "items".to_owned(),
                reason: "batch-invalid".to_owned(),
            }]));
        }
        spec.offers("update")?;
        let actor = caller::person(grant.call())?;
        let mut tries = 0;
        loop {
            match self
                .batch_attempt(&spec, container, (expect, own), ops, &actor, now)
                .await
            {
                // Only a write that lost a race on the container's revision is read and tried again; an etag the CALLER handed in that
                // is stale is the caller's answer (`changed`) at once.
                Err(Tried(Refusal::Changed | Refusal::OrderRaced, true))
                    if tries < self.limits.max_retries && own.is_empty() =>
                {
                    tries += 1;
                }
                Err(Tried(refusal, _)) => return Err(refusal),
                Ok(()) => return Ok(()),
            }
        }
    }

    async fn batch_attempt(
        &self,
        spec: &crate::KindData,
        container: ObjectId,
        (expect, own): (Option<fs_core_value::Revision>, &[(String, String)]),
        ops: &[ItemOp],
        actor: &fs_core_value::PersonRef,
        now: i64,
    ) -> Result<(), Tried> {
        let mut work: Vec<(String, Loaded)> = Vec::new();
        let (mut rows, mut gone, mut changes): (Written, Gone, Vec<FieldChange>) =
            (Vec::new(), Vec::new(), Vec::new());
        let mut revision = None;
        let mut requires: Vec<Require<'_>> = vec![record(spec, container, Need::Live, actor)];
        for op in ops {
            let (name, act, given) = op.split();
            let part = part_of(spec, name)?;
            if part.native_only {
                return Err(Refusal::PartNativeOnly(part.name).into());
            }
            let fields = checked_fields(spec, &part, given)?;
            if !work.iter().any(|(n, _)| n == name) {
                let loaded = self.load(spec, &part, container, actor, false).await?;
                revision.get_or_insert(loaded.revision);
                work.push((name.clone(), loaded));
            }
            let loaded = &mut work
                .iter_mut()
                .find(|(n, _)| n == name)
                .ok_or(Refusal::Unavailable)?
                .1;
            let plan = {
                let ctx = Ctx {
                    part: &part,
                    container,
                    loaded,
                    given: &fields,
                    now,
                    max_key_len: self.limits.max_key_len,
                };
                match act {
                    Act::Put(None, place) => ctx.create(place)?,
                    Act::Put(Some((id, tag)), _) => ctx.replace(id, &tag)?,
                    Act::Move(id, tag, place) => ctx.reorder(id, &tag, place)?,
                    Act::Remove(id, tag) => ctx.remove(id, &tag)?,
                }
            };
            requires.extend(self.part_requirements(spec, &part, &fields, actor)?);
            // The working copy moves on, so the next operation sees what this one did.
            for r in &plan.rows {
                let id = id_of(&part, &r.values)?;
                match loaded
                    .rows
                    .iter()
                    .position(|v| id_of(&part, v).is_ok_and(|x| x == id))
                {
                    Some(i) => loaded.rows[i].clone_from(&r.values),
                    None => loaded.rows.push(r.values.clone()),
                }
            }
            for g in &plan.gone {
                loaded
                    .rows
                    .retain(|v| !id_of(&part, v).is_ok_and(|x| x == g.id));
            }
            merge(&mut rows, &mut gone, plan.rows, plan.gone);
            changes.extend(plan.changes);
        }
        let title = self
            .record_in_unit(
                spec,
                container,
                own,
                actor,
                (&mut rows, &mut changes, &mut requires),
            )
            .await?;
        let all = work.first().map(|(_, l)| l.all.clone()).unwrap_or_default();
        crate::part_rules::verify(spec, all, &rows, &gone)?;
        let unit = Unit {
            object: container,
            put: Put::Update {
                expect: match (expect, revision) {
                    (Some(r), _) | (None, Some(r)) => r,
                    (None, None) => self.record_revision(spec, container, actor).await?,
                },
                name: title.as_deref(),
            },
            activity: Kind::Update,
            actor,
            now,
            rows,
            changes,
            stamp: Stamp::default(),
            requires,
            readings: Vec::new(),
            removes: gone,
        };
        put_and_log(&self.store, &unit)
            .await
            .map_err(written_as_tried)?;
        Ok(())
    }
}

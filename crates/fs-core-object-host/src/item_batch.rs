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
use fs_objects::{Need, Put, Require, RowRemove, RowWrite, Stamp, Unit, put_and_log};
use turso::Value;

use crate::change_rows::{RECORD, record};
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
struct Tried(Refusal, bool);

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

    /// The existing row the operation names (`None` for a new part).
    fn item_id(&self) -> Option<ObjectId> {
        match self {
            Self::Put { item, .. } => item.as_ref().map(|i| i.0),
            Self::Move { item, .. } | Self::Remove { item, .. } => Some(item.0),
        }
    }
}

type Written = Vec<RowWrite<'static>>;
type Gone = Vec<RowRemove<'static>>;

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
        let spec = self.kind(kind)?;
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
        if ops.is_empty() || ops.len() > most || named_twice {
            return Err(Refusal::Invalid(vec![fs_objects::Problem {
                field: "items".to_owned(),
                reason: "batch-invalid".to_owned(),
            }]));
        }
        spec.offers("update")?;
        let actor = caller::person(grant.call())?;
        let mut tries = 0;
        loop {
            match self.batch_attempt(&spec, container, ops, &actor, now).await {
                // Only a write that lost a race on the container's revision is read and tried again; an etag the CALLER handed in that
                // is stale is the caller's answer (`changed`) at once.
                Err(Tried(Refusal::Changed | Refusal::OrderRaced, true))
                    if tries < self.limits.max_retries =>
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
            let (name, act, given) = match op {
                ItemOp::Put {
                    part,
                    item,
                    place,
                    given,
                } => (part, Act::Put(item.clone(), *place), given.as_slice()),
                ItemOp::Move { part, item, place } => {
                    (part, Act::Move(item.0, item.1.clone(), *place), &[][..])
                }
                ItemOp::Remove { part, item } => {
                    (part, Act::Remove(item.0, item.1.clone()), &[][..])
                }
            };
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
        let all = work.first().map(|(_, l)| l.all.clone()).unwrap_or_default();
        crate::part_rules::verify(spec, all, &rows, &gone)?;
        let unit = Unit {
            object: container,
            put: Put::Update {
                expect: revision.ok_or(Refusal::Unavailable)?,
                name: None,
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

/// What a refused write is to the batch: only a lost race on the revision or on the order key is worth a new read.
fn written_as_tried(e: fs_objects::Error) -> Tried {
    match e {
        fs_objects::Error::Required { field } if field == RECORD => {
            Tried(Refusal::RecordUnseen, false)
        }
        fs_objects::Error::Required { field } => Tried(Refusal::ReferenceUnseen(field), false),
        fs_objects::Error::NotFound(_) => Tried(Refusal::RecordUnseen, false),
        fs_objects::Error::Changed { .. } => Tried(Refusal::Changed, true),
        other if crate::item_place::is_rank_clash(&other) => Tried(Refusal::OrderRaced, true),
        other => Tried(other.into(), false),
    }
}

/// Adds one plan's rows and removals: a row written twice is kept once (the last), a row written and then removed is not written.
fn merge(rows: &mut Written, gone: &mut Gone, new_rows: Written, new_gone: Gone) {
    let same = |a: &RowWrite<'_>, b: &RowWrite<'_>| {
        std::ptr::eq(a.table, b.table) && a.values.first() == b.values.first()
    };
    for r in new_rows {
        match rows.iter().position(|x| same(x, &r)) {
            Some(i) => rows[i] = r,
            None => rows.push(r),
        }
    }
    for g in new_gone {
        rows.retain(|x| {
            !(std::ptr::eq(x.table, g.table)
                && matches!(x.values.first(), Some(Value::Text(t)) if fs_objects::codec::parse_id(t) == Some(g.id)))
        });
        gone.push(g);
    }
}

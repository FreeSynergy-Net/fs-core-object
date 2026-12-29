//! `module_unit`: a module seat writes creates and updates of SEVERAL kinds of its own module in ONE transaction, all or nothing (a
//! guard decision: the record, the row that holds a unique challenge, the log row).
//!
//! The key is checked first, for every kind. Each write is checked exactly like `module_create` or `module_update` (the record belongs
//! to the stamp's principal, `word_written` columns only, a kind of its own words is refused, the update needs the revision the caller
//! saw), then every write goes into one transaction: a refusal of the store (a value that is unique and taken, a reference that is
//! gone, a revision that moved) refuses the WHOLE unit and nothing is written. A unit names a record at most once. The hourly ceiling
//! counts every create of its kind; the change log holds one change per write.
//!
//! Pattern: Prepared unit (`Prepared` and `UpdatePlan` are built and checked apart, one transaction writes them).

use std::collections::BTreeSet;
use std::sync::Arc;

use fs_core_objects_store::{Need, Require, put_many_and_log};
use fs_core_value::Revision;
use fs_door_client::WriteGrant;

use crate::create_prepared::Prepared;
use crate::kind_data::KindData;
use crate::module_key::ModuleKey;
use crate::module_service::{extra_of, own_words};
use crate::module_unit_types::{ModuleWrite, UnitDone};
use crate::update_plan::UpdatePlan;
use crate::{Created, ObjectHost, Refusal, caller};

/// The name a failed read-guard carries in the store's error.
const GUARD: &str = "guard";

enum Plan<'a> {
    Create(Prepared<'a>),
    Update(UpdatePlan<'a>),
}

impl<'a> Plan<'a> {
    fn readings_mut(&mut self) -> &mut Vec<fs_core_objects_store::Reading<'a>> {
        match self {
            Self::Create(c) => &mut c.readings,
            Self::Update(u) => &mut u.readings,
        }
    }

    fn requires_mut(&mut self) -> &mut Vec<Require<'a>> {
        match self {
            Self::Create(c) => &mut c.requires,
            Self::Update(u) => &mut u.requires,
        }
    }
}

impl ObjectHost {
    /// Writes `writes` (creates and updates of kinds of the module that holds `key`) in ONE transaction, for the principal of the stamp of
    /// `grant`; the answer holds one entry per write, in order.
    ///
    /// # Errors
    /// `unit-too-big` (no write, or more than `Limits::max_unit_writes`), `module-key-wrong` (first), the refusals of `module_create` and
    /// `module_update` for the write that fails, `record-unseen` (a record named twice), `value-taken` (a unique field already holds the
    /// value: also a second call with the same challenge), `changed`, `guard-failed` (a `Guard` record is not live, not the principal's or has moved). Nothing is written for any of them.
    pub async fn module_unit(
        &self,
        key: &ModuleKey,
        writes: &[ModuleWrite],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Vec<UnitDone>, Refusal> {
        if writes.len() > self.limits.max_unit_writes {
            return Err(Refusal::UnitTooBig);
        }
        let (guards, work): (Vec<&ModuleWrite>, Vec<&ModuleWrite>) = writes.iter().partition(|w| {
            matches!(
                w,
                ModuleWrite::Guard { .. } | ModuleWrite::GuardMember { .. }
            )
        });
        let work: Vec<ModuleWrite> = work.into_iter().cloned().collect();
        let writes = &work[..];
        if writes.is_empty() {
            return Err(if guards.is_empty() {
                Refusal::UnitTooBig
            } else {
                Refusal::UnitNoWrite
            });
        }
        let mut guard_specs = Vec::with_capacity(guards.len());
        for g in &guards {
            guard_specs.push(match g {
                // The group kind of a membership guard is any group kind: the guard asks about the principal's own membership only.
                ModuleWrite::GuardMember { kind, .. } => {
                    self.kind(kind).map_err(|_| Refusal::GuardFailed)?
                }
                other => self.seat_kind(other.kind(), key)?,
            });
        }
        let mut specs: Vec<Arc<KindData>> = Vec::with_capacity(writes.len());
        for w in writes {
            specs.push(self.seat_kind(w.kind(), key)?);
        }
        let (owner, via) = caller::module_seat(grant.call())?;
        let creates = self.check_unit(writes, &specs, &owner).await?;
        let mut plans = self
            .prepare_unit(key, writes, &specs, &owner, &via, *grant, now)
            .await?;
        // The read-guards are checked inside the transaction, before the first write.
        for (g, spec) in guards.iter().zip(&guard_specs) {
            let (id, expect) = match g {
                ModuleWrite::Guard { id, expect, .. } => (id, expect),
                ModuleWrite::GuardMember { group, .. } => {
                    let seqs = self.member_guard(spec, *group, &owner, now).await?;
                    plans[0].readings_mut().extend(seqs);
                    continue;
                }
                _ => continue,
            };
            let revision = Revision::from_number(*expect).ok_or(Refusal::GuardFailed)?;
            plans[0].requires_mut().push(Require {
                field: GUARD.to_owned(),
                object: *id,
                kind: &spec.kind,
                need: Need::Live,
                // A shared kind is seen by everyone, so a guard on it needs no owner; any other kind must be the principal's own.
                owner: (!spec.is_shared()).then_some(&owner),
                any_of: Vec::new(),
                revision: Some(revision),
            });
        }
        let principal = owner.id.canonical();
        let mut taken_slots: Vec<(&str, usize)> = Vec::new();
        for (kind, n) in creates {
            if let Err(e) = self.module_create_slots(&principal, kind, now, n, false) {
                self.module_refund_slots(&principal, &taken_slots);
                return Err(e);
            }
            taken_slots.push((kind, n));
        }
        let units: Vec<_> = plans
            .iter()
            .map(|p| match p {
                Plan::Create(c) => c.unit(&owner, now),
                Plan::Update(u) => u.unit(&owner, now),
            })
            .collect();
        let written = put_many_and_log(&self.store, &units).await;
        let revisions = match written {
            Ok(r) => r,
            Err(e) => {
                // A refused unit uses no slot of the ceiling.
                self.module_refund_slots(&principal, &taken_slots);
                return Err(unit_refusal(e, &specs));
            }
        };
        Ok(units
            .iter()
            .zip(revisions)
            .map(|(u, r)| Created {
                id: u.object,
                revision: r.number(),
            })
            .collect())
    }
}

impl ObjectHost {
    /// The checks of every write of a unit that need no read of the unit (own words, offered create, computed columns, a record named
    /// once, the layer guard); answers the creates per kind.
    async fn check_unit<'w>(
        &self,
        writes: &'w [ModuleWrite],
        specs: &[Arc<KindData>],
        owner: &fs_core_value::PersonRef,
    ) -> Result<Vec<(&'w str, usize)>, Refusal> {
        let mut named = BTreeSet::new();
        let mut creates: Vec<(&str, usize)> = Vec::new();
        for (w, spec) in writes.iter().zip(specs) {
            if own_words(spec) {
                return Err(Refusal::WordNotOffered(format!(
                    "{}.module-unit",
                    spec.kind
                )));
            }
            match w {
                ModuleWrite::Create { kind, .. } => {
                    spec.offers_to_module("create")?;
                    match creates.iter_mut().find(|(k, _)| k == kind) {
                        Some((_, n)) => *n += 1,
                        None => creates.push((kind, 1)),
                    }
                }
                ModuleWrite::Guard { .. } | ModuleWrite::GuardMember { .. } => {}
                ModuleWrite::Update { id, fields, .. } => {
                    if let Some(name) = spec
                        .computed_actor
                        .iter()
                        .find(|n| fields.iter().any(|(g, _)| g == *n))
                    {
                        return Err(Refusal::ComputedColumnSet(name.clone()));
                    }
                    if !named.insert(*id) {
                        return Err(Refusal::RecordUnseen);
                    }
                    self.layer_guard(spec, *id, owner).await?;
                }
            }
        }
        Ok(creates)
    }
}

impl ObjectHost {
    /// Builds every write of a unit (nothing is written until every write passed its checks).
    #[allow(clippy::too_many_arguments)]
    async fn prepare_unit<'a>(
        &self,
        key: &ModuleKey,
        writes: &[ModuleWrite],
        specs: &'a [Arc<KindData>],
        owner: &'a fs_core_value::PersonRef,
        via: &str,
        grant: WriteGrant<'_>,
        now: i64,
    ) -> Result<Vec<Plan<'a>>, Refusal> {
        let mut plans = Vec::with_capacity(writes.len());
        for (w, spec) in writes.iter().zip(specs) {
            let extra = extra_of(key, grant, via);
            plans.push(match w {
                ModuleWrite::Create { fields, .. } => Plan::Create(self.prepare_create(
                    spec,
                    fields,
                    owner,
                    now,
                    &spec.word_written,
                    extra,
                )?),
                ModuleWrite::Guard { .. } | ModuleWrite::GuardMember { .. } => continue,
                ModuleWrite::Update {
                    id, expect, fields, ..
                } => Plan::Update(
                    self.prepare_update(
                        spec,
                        *id,
                        *expect,
                        fields,
                        owner,
                        now,
                        &spec.word_written,
                        extra,
                    )
                    .await?,
                ),
            });
        }
        Ok(plans)
    }
}

/// The refusal of a failed unit write: the store does not say which write failed, so every kind of the unit may claim a unique violation
/// of its own columns (the one-per-owner slot and a unique value name their table and column, so no other kind matches).
fn unit_refusal(e: fs_core_objects_store::Error, specs: &[Arc<KindData>]) -> Refusal {
    if matches!(&e, fs_core_objects_store::Error::Required { field } if field == GUARD)
        || matches!(&e, fs_core_objects_store::Error::Moved { .. })
    {
        return Refusal::GuardFailed;
    }
    let first = match e {
        fs_core_objects_store::Error::Required { field } => Refusal::ReferenceUnseen(field),
        other => other.into(),
    };
    specs.iter().fold(first, |r, s| {
        crate::unique::taken(crate::one_per_owner::taken(r, s), s)
    })
}

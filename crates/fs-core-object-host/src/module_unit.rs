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

use fs_core_door_client::WriteGrant;
use fs_core_value::ObjectId;
use fs_objects::put_many_and_log;

use crate::create_prepared::{Prepared, create_refusal};
use crate::kind_data::KindData;
use crate::module_key::ModuleKey;
use crate::module_service::{extra_of, own_words};
use crate::update_plan::UpdatePlan;
use crate::{Created, ObjectHost, Refusal, caller};

/// One write of a `module_unit`.
#[derive(Debug, Clone)]
pub enum ModuleWrite {
    /// A new record of `kind`.
    Create {
        /// The kind (a kind of the module of the key).
        kind: String,
        /// The fields, as `module_create` takes them.
        fields: Vec<(String, String)>,
    },
    /// A change of the record `id` of `kind` under the revision `expect` the caller saw.
    Update {
        /// The kind (a kind of the module of the key).
        kind: String,
        /// The record.
        id: ObjectId,
        /// The revision the caller saw (no retry).
        expect: u64,
        /// The fields, as `module_update` takes them.
        fields: Vec<(String, String)>,
    },
}

impl ModuleWrite {
    fn kind(&self) -> &str {
        match self {
            Self::Create { kind, .. } | Self::Update { kind, .. } => kind,
        }
    }
}

/// What one write of a unit has become: the record and its new revision.
pub type UnitDone = Created;

enum Plan<'a> {
    Create(Prepared<'a>),
    Update(UpdatePlan<'a>),
}

impl ObjectHost {
    /// Writes `writes` (creates and updates of kinds of the module that holds `key`) in ONE transaction, for the principal of the stamp of
    /// `grant`; the answer holds one entry per write, in order.
    ///
    /// # Errors
    /// `unit-too-big` (no write, or more than `Limits::max_unit_writes`), `module-key-wrong` (first), the refusals of `module_create` and
    /// `module_update` for the write that fails, `record-unseen` (a record named twice), `value-taken` (a unique field already holds the
    /// value: also a second call with the same challenge), `changed`. Nothing is written for any of them.
    pub async fn module_unit(
        &self,
        key: &ModuleKey,
        writes: &[ModuleWrite],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Vec<UnitDone>, Refusal> {
        if writes.is_empty() || writes.len() > self.limits.max_unit_writes {
            return Err(Refusal::UnitTooBig);
        }
        let mut specs: Vec<Arc<KindData>> = Vec::with_capacity(writes.len());
        for w in writes {
            specs.push(self.seat_kind(w.kind(), key)?);
        }
        let (owner, via) = caller::module_seat(grant.call())?;
        let mut named = BTreeSet::new();
        let mut creates: Vec<(&str, usize)> = Vec::new();
        for (w, spec) in writes.iter().zip(&specs) {
            if own_words(spec) {
                return Err(Refusal::WordNotOffered(format!(
                    "{}.module-unit",
                    spec.kind
                )));
            }
            match w {
                ModuleWrite::Create { kind, .. } => {
                    spec.offers("create")?;
                    match creates.iter_mut().find(|(k, _)| k == kind) {
                        Some((_, n)) => *n += 1,
                        None => creates.push((kind, 1)),
                    }
                }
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
                    self.layer_guard(spec, *id, &owner).await?;
                }
            }
        }
        let plans = self
            .prepare_unit(key, writes, &specs, &owner, &via, *grant, now)
            .await?;
        for (kind, n) in creates {
            self.module_create_slots(&owner.id.canonical(), kind, now, n, false)?;
        }
        let units: Vec<_> = plans
            .iter()
            .map(|p| match p {
                Plan::Create(c) => c.unit(&owner, now),
                Plan::Update(u) => u.unit(&owner, now),
            })
            .collect();
        let revisions = put_many_and_log(&self.store, &units).await.map_err(|e| {
            let refusal = create_refusal(e, &specs[0]);
            specs
                .iter()
                .fold(refusal, |r, s| crate::unique::taken(r, s))
        })?;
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

//! The service-side writes of a module: `module_update` (a machine seat or a run of a person changes a record of its own module) and
//! `module_create_many` (many records of one kind in ONE transaction, for the diagnostics of a run).
//!
//! The key is checked first. The record belongs to the stamp's PRINCIPAL person, never to the seat (the rule of `module_create`: a machine
//! owns nothing, an AI seat and a delegated stamp are refused). The writes go through the same paths as the generic create and update, so every
//! rule of them holds: `word_written` columns may be written, any other read-only or measured column is refused by the same code, a
//! computed column is never written. A kind of its own words (a group, a layered shelf, a tree of members) is refused here: its words are the
//! only way to write it. There is NO machine delete, trash or purge.
//!
//! Pattern: Capability (`ModuleKey`) over the one create path (`prepare_create`) and the one update path (`update_trusted`).

use fs_core_objects_store::log::FieldChange;
use fs_core_objects_store::log_codec::LogValue;
use fs_core_objects_store::{Unit, put_many_and_log};
use fs_core_value::ObjectId;
use fs_door_client::WriteGrant;

use crate::kind_data::KindData;
use crate::module_key::ModuleKey;
use crate::{Created, ObjectHost, Refusal, caller};

/// The stamp and the log line of a seat's write: the module, the seat and the origin.
pub(crate) fn extra_of<'a>(
    key: &ModuleKey,
    grant: WriteGrant<'_>,
    via: &str,
) -> crate::extra::Extra<'a> {
    let mut stamp = caller::stamp_of(grant.call());
    stamp.context = Some(format!("module:{} {via}", key.prefix()));
    crate::extra::Extra {
        native: true,
        stamp,
        changes: vec![FieldChange {
            field: "module-word".to_owned(),
            row_key: None,
            old: None,
            new: Some(LogValue::Text(key.prefix().to_owned())),
        }],
        ..crate::extra::Extra::default()
    }
}

impl ObjectHost {
    /// The kind of the module that holds `key`; an unknown kind answers like a wrong key.
    pub(crate) fn seat_kind(
        &self,
        kind: &str,
        key: &ModuleKey,
    ) -> Result<std::sync::Arc<KindData>, Refusal> {
        let spec = self.kind(kind).map_err(|_| Refusal::ModuleKeyWrong)?;
        if spec.module.as_deref() != Some(key.prefix()) {
            return Err(Refusal::ModuleKeyWrong);
        }
        Ok(spec)
    }

    /// Changes the record `id` of `kind`, a kind of the module that holds `key`, for the principal of the stamp of `grant` (a machine seat or
    /// a run of a person), under the revision `expect` the caller saw (no retry).
    ///
    /// # Errors
    /// `module-key-wrong` (first), `actor-not-a-person` (an AI, a person's own hand or any other seat), `delegated-not-served`,
    /// `word-not-offered` (a kind of its own words), `computed-column-set`, and the refusals of `update` (`field-read-only` for a column that
    /// is not `word_written`, `record-unseen` for a record that is not the principal's, `changed`).
    #[allow(clippy::too_many_arguments)]
    pub async fn module_update(
        &self,
        kind: &str,
        id: ObjectId,
        key: &ModuleKey,
        expect: u64,
        given: &[(String, String)],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let spec = self.seat_kind(kind, key)?;
        let (owner, via) = caller::module_seat(grant.call())?;
        if own_words(&spec) {
            return Err(Refusal::WordNotOffered(format!(
                "{}.module-update",
                spec.kind
            )));
        }
        if let Some(name) = spec
            .computed_actor
            .iter()
            .find(|n| given.iter().any(|(g, _)| g == *n))
        {
            return Err(Refusal::ComputedColumnSet(name.clone()));
        }
        self.layer_guard(&spec, id, &owner).await?;
        let extra = extra_of(key, *grant, &via);
        self.update_trusted(
            kind,
            id,
            expect,
            given,
            &owner,
            now,
            &spec.word_written,
            extra,
        )
        .await
    }

    /// Creates a record of `kind` for each of `rows`, all in ONE transaction (all or none), for the principal of the stamp of `grant`. Each
    /// row is checked exactly like one `module_create`; the hourly ceiling counts every row; the change log holds one change per row.
    ///
    /// # Errors
    /// Those of `module_create`, and `create-many-too-big` (no row, more rows than `Limits::max_create_many_rows`, more value bytes than
    /// `Limits::max_create_many_bytes`): nothing is written for any of them, and nothing is written when one row is refused.
    pub async fn module_create_many(
        &self,
        kind: &str,
        key: &ModuleKey,
        rows: &[Vec<(String, String)>],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Vec<Created>, Refusal> {
        let spec = self.seat_kind(kind, key)?;
        let (owner, via) = caller::module_seat(grant.call())?;
        spec.offers_to_module("create")?;
        if own_words(&spec) {
            return Err(Refusal::WordNotOffered(format!(
                "{}.module-create-many",
                spec.kind
            )));
        }
        let bytes: usize = rows
            .iter()
            .flat_map(|r| r.iter())
            .map(|(n, v)| n.len() + v.len())
            .sum();
        if rows.is_empty()
            || rows.len() > self.limits.max_create_many_rows
            || bytes > self.limits.max_create_many_bytes
        {
            return Err(Refusal::CreateManyTooBig);
        }
        // Everything is checked and built first; nothing is written until every row passed.
        let mut prepared = Vec::with_capacity(rows.len());
        for given in rows {
            let extra = extra_of(key, *grant, &via);
            prepared.push(self.prepare_create(
                &spec,
                given,
                &owner,
                now,
                &spec.word_written,
                extra,
            )?);
        }
        self.module_create_slots(&owner.id.canonical(), &spec.kind, now, rows.len(), true)?;
        let units: Vec<Unit<'_>> = prepared.iter().map(|p| p.unit(&owner, now)).collect();
        let revisions = put_many_and_log(&self.store, &units)
            .await
            .map_err(|e| crate::create_prepared::create_refusal(e, &spec))?;
        Ok(prepared
            .iter()
            .zip(revisions)
            .map(|(p, r)| Created {
                id: p.object,
                revision: r.number(),
            })
            .collect())
    }
}

/// Whether the kind has words of its own that are the only way to write it (people of a group, layers of a shelf, a tree of members, the
/// steps and the state of a run: a seat never sets a run's state directly).
pub(crate) fn own_words(spec: &KindData) -> bool {
    spec.group.is_some()
        || spec.layered.is_some()
        || spec.members.is_some()
        || spec.run_log.is_some()
}

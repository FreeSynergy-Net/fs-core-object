//! `module_write_create` and `module_write_update`: a module's word writes the `word_written` columns of its own kind for a PERSON'S OWN
//! HAND (the person describes themselves, picks their primary record).
//!
//! The key is checked first (`module-key-wrong`, an unknown kind answers the same). The grant must be a person's own hand: a run (also one a
//! person started), an AI seat, a machine seat and a delegated call are refused, and so is a stamp whose principal is not its caller. The
//! columns the kind marks `computed_actor` are filled by the HOST with the caller's actor id from the stamp: a caller or module that gives one
//! is refused (`computed-column-given`), and an update that names one is refused (`computed-column-set`: it never changes once set). Every
//! other rule of the generic word holds (owner, types, bounds, the revision the caller saw with no retry, `field-read-only` for a column
//! that is not `word_written`). The log of the unit says the word, the module and which columns came from the stamp.
//!
//! Pattern: Capability (`ModuleKey`) over the one create path and the one update path (`create_trusted`, `update_trusted`).

use fs_core_objects_store::log::Kind;
use fs_core_objects_store::{Need, Put};
use fs_core_value::{ObjectId, PersonRef, Revision};
use fs_door_client::{Verified, WriteGrant};

use crate::change_rows::lifecycle;
use crate::kind_data::KindData;
use crate::module_key::ModuleKey;
use crate::{Created, ObjectHost, Refusal, caller};

impl ObjectHost {
    /// Creates a record of `kind`, a kind of the module that holds `key`, as the person whose own hand `grant` is.
    ///
    /// # Errors
    /// `module-key-wrong` (first), `actor-not-a-person` (a run, an AI, a machine, or a stamp whose principal is not its caller),
    /// `delegated-not-served`, `computed-column-given`, and the refusals of `create` (`field-read-only` for a column that is not
    /// `word_written`).
    pub async fn module_write_create(
        &self,
        kind: &str,
        key: &ModuleKey,
        given: &[(String, String)],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let (spec, hand) = self.person_hand(kind, key, grant.call())?;
        if let Some(name) = spec.computed_actor.iter().find(|n| names(given, n)) {
            return Err(Refusal::ComputedColumnGiven(name.clone()));
        }
        let extra = crate::extra::Extra {
            native: true,
            stamp: stamp_of(key, &spec, grant.call()),
            computed_by: Some(hand.id.canonical()),
            ..crate::extra::Extra::default()
        };
        self.create_trusted(kind, given, &hand, now, &spec.word_written, extra)
            .await
    }

    /// Changes the record `id` of `kind` (owned by the person of `grant`) under the revision `expect` the caller saw.
    ///
    /// # Errors
    /// Those of `module_write_create`, `computed-column-set`, and the refusals of `update` (`record-unseen`, `changed`).
    #[allow(clippy::too_many_arguments)]
    pub async fn module_write_update(
        &self,
        kind: &str,
        id: ObjectId,
        key: &ModuleKey,
        expect: u64,
        given: &[(String, String)],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let (spec, hand) = self.person_hand(kind, key, grant.call())?;
        if let Some(name) = spec.computed_actor.iter().find(|n| names(given, n)) {
            return Err(Refusal::ComputedColumnSet(name.clone()));
        }
        self.layer_guard(&spec, id, &hand).await?;
        let extra = crate::extra::Extra {
            native: true,
            stamp: stamp_of(key, &spec, grant.call()),
            ..crate::extra::Extra::default()
        };
        self.update_trusted(
            kind,
            id,
            expect,
            given,
            &hand,
            now,
            &spec.word_written,
            extra,
        )
        .await
    }

    /// Moves the record `id` of `kind` (owned by the person of `grant`) to the trash under the revision `expect` the caller saw: the module's
    /// own word for a kind that makes the generic `delete` absent (the declared exception of the policy `absent`). The kind must hold the
    /// word set `records.trash`; `restore` stays the generic word.
    ///
    /// # Errors
    /// Those of `module_write_create`, `word-not-offered` (the kind has no trash), `record-unseen` and `changed`.
    pub async fn module_write_trash(
        &self,
        kind: &str,
        id: ObjectId,
        key: &ModuleKey,
        expect: u64,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let (spec, hand) = self.person_hand(kind, key, grant.call())?;
        if !spec.sets.contains(&fs_format_fsp::WordSet::Trash) {
            return Err(Refusal::WordNotOffered(format!("{}.trash", spec.kind)));
        }
        self.layer_guard(&spec, id, &hand).await?;
        let expect = Revision::from_number(expect).ok_or(Refusal::Changed)?;
        let mut unit = lifecycle(
            &spec,
            id,
            &hand,
            now,
            Put::Trash { expect },
            Kind::Delete,
            Need::Live,
        );
        unit.stamp = stamp_of(key, &spec, grant.call());
        self.run_group_seq(&spec, unit, now).await
    }

    /// The kind of the module that holds `key` and the person whose own hand the call is (key first, then the hand).
    fn person_hand(
        &self,
        kind: &str,
        key: &ModuleKey,
        call: &Verified,
    ) -> Result<(std::sync::Arc<KindData>, PersonRef), Refusal> {
        let spec = self.kind(kind).map_err(|_| Refusal::ModuleKeyWrong)?;
        if spec.module.as_deref() != Some(key.prefix()) {
            return Err(Refusal::ModuleKeyWrong);
        }
        let hand = caller::person(call)?;
        // The actor the host writes into a computed column is the caller AND the accountable principal; anything else is no own hand.
        if call.stamp().principal() != call.stamp().caller() {
            return Err(Refusal::ActorNotPerson);
        }
        Ok((spec, hand))
    }
}

/// Whether `given` names the column `name` (the wire spelling is the kebab name).
fn names(given: &[(String, String)], name: &str) -> bool {
    given.iter().any(|(n, _)| n == name)
}

/// The stamp of the write: the module word and the columns the host took from the stamp, so the log tells them from a given value.
fn stamp_of(key: &ModuleKey, spec: &KindData, call: &Verified) -> fs_core_objects_store::Stamp {
    let mut stamp = caller::stamp_of(call);
    let computed = spec.computed_actor.join(",");
    stamp.context = Some(format!(
        "module:{} person-hand computed-from-stamp:[{computed}]",
        key.prefix()
    ));
    stamp
}

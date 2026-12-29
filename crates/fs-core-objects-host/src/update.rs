//! The words `update`, `delete` and `restore`: a record changes under the revision the caller saw, goes to the trash, and comes back.
//!
//! All three run as ONE unit with the check "this live record of this kind is the caller's" INSIDE the transaction; a part row is
//! changed by its name (`step-2-label`), added by naming it whole and removed with `<part>-<n>-remove = true`.
//!
//! Pattern: Unit of work over the store, the same spine as `create`.

use fs_core_objects_store::log::Kind;
use fs_core_objects_store::{Need, Put, Unit, put_and_log};
use fs_core_value::{ObjectId, Revision};
use fs_door_client::WriteGrant;

use crate::change_rows::{RECORD, lifecycle};
use crate::host::Created;
use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal, caller};

impl ObjectHost {
    /// Changes the record `id` of `kind` under the revision `expect` the caller saw, as the person of `grant`.
    ///
    /// The fields named in `given` are replaced (same names and checks as `create`); a part row that exists is changed, one that does
    /// not is added (named whole), `<part>-<n>-remove = true` removes one. A record that is not the caller's, trashed or of another kind
    /// is `record-unseen`; a revision that is not the current one is `changed`. Nothing is written when anything is refused.
    pub async fn update(
        &self,
        kind: &str,
        id: ObjectId,
        expect: u64,
        given: &[(String, String)],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let actor = &caller::person_or_run(grant.call())?;
        let spec = self.kind(kind)?;
        self.layer_guard(&spec, id, actor).await?;
        self.update_trusted(
            kind,
            id,
            expect,
            given,
            actor,
            now,
            &[],
            crate::extra::Extra {
                stamp: caller::stamp_of(grant.call()),
                ..crate::extra::Extra::default()
            },
        )
        .await
    }

    /// The update of `update`, where the fields in `trusted` (the member words' own columns) may be written although read-only.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn update_trusted(
        &self,
        kind: &str,
        id: ObjectId,
        expect: u64,
        given: &[(String, String)],
        actor: &fs_core_value::PersonRef,
        now: i64,
        trusted: &[String],
        extra: crate::extra::Extra<'_>,
    ) -> Result<Created, Refusal> {
        let spec = self.kind(kind)?;
        let plan = self
            .prepare_update(&spec, id, expect, given, actor, now, trusted, extra)
            .await?;
        self.run_unique(&spec, &plan.unit(actor, now)).await
    }

    /// Moves the record `id` of `kind` to the trash under the revision `expect` the caller saw.
    pub async fn delete(
        &self,
        kind: &str,
        id: ObjectId,
        expect: u64,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let spec = self.kind(kind)?;
        spec.offers("delete")?;
        let actor = &caller::person(grant.call())?;
        self.layer_guard(&spec, id, actor).await?;
        let expect = Revision::from_number(expect).ok_or(Refusal::Changed)?;
        let unit = lifecycle(
            &spec,
            id,
            actor,
            now,
            Put::Trash { expect },
            Kind::Delete,
            Need::Live,
        );
        self.run_group_seq(&spec, unit, now).await
    }

    /// Takes the record `id` of `kind` out of the trash.
    pub async fn restore(
        &self,
        kind: &str,
        id: ObjectId,
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        let spec = self.kind(kind)?;
        spec.offers("restore")?;
        let actor = &caller::person(grant.call())?;
        self.layer_guard(&spec, id, actor).await?;
        let unit = lifecycle(
            &spec,
            id,
            actor,
            now,
            Put::Restore,
            Kind::Undo,
            Need::Trashed,
        );
        self.run_group_seq(&spec, unit, now).await
    }

    /// Runs a trash or a restore; of a GROUP kind it also bumps the sequence of the group, so a manager's decision that walked it is
    /// decided again (a trashed group is no longer a way to the managers).
    pub(crate) async fn run_group_seq(
        &self,
        spec: &KindData,
        mut unit: Unit<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        if spec.group.is_some() {
            self.group_tables(now).await?;
            let seen = self
                .group_seqs(&std::collections::BTreeSet::from([unit.object]))
                .await?[0];
            let (row, reading) = crate::group_tables::seq_bump(unit.object, seen);
            unit.rows.push(row);
            unit.readings.push(reading);
        }
        self.run(&unit).await
    }

    pub(crate) async fn run(&self, unit: &Unit<'_>) -> Result<Created, Refusal> {
        let revision = put_and_log(&self.store, unit).await.map_err(|e| match e {
            fs_core_objects_store::Error::Required { field } if field == RECORD => {
                Refusal::RecordUnseen
            }
            fs_core_objects_store::Error::Required { field } => Refusal::ReferenceUnseen(field),
            fs_core_objects_store::Error::NotFound(_) => Refusal::RecordUnseen,
            other => other.into(),
        })?;
        Ok(Created {
            id: unit.object,
            revision: revision.number(),
        })
    }
}

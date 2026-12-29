//! The words `update`, `delete` and `restore`: a record changes under the revision the caller saw, goes to the trash, and comes back.
//!
//! All three run as ONE unit with the check "this live record of this kind is the caller's" INSIDE the transaction; a part row is
//! changed by its name (`step-2-label`), added by naming it whole and removed with `<part>-<n>-remove = true`.
//!
//! Pattern: Unit of work over the store, the same spine as `create`.

use fs_core_door_client::WriteGrant;
use fs_core_value::{ObjectId, Revision};
use fs_objects::codec::{get_id, get_int, id_value, text};
use fs_objects::log::{FieldChange, Kind};
use fs_objects::log_codec::LogValue;
use fs_objects::{Need, Put, RowRemove, RowWrite, Unit, put_and_log};
use turso::Value;

use crate::change_rows::{
    RECORD, all_columns, lifecycle, merged, part_row, position_of, record, split_removes,
};
use crate::host::Created;
use crate::kind_data::KindData;
use crate::parts;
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
        spec.offers("update")?;
        let expect = Revision::from_number(expect).ok_or(Refusal::Changed)?;
        let (removes, rest) = split_removes(&spec, given);
        if let Some((part, _)) = removes.iter().find(|(p, _)| p.native_only) {
            return Err(Refusal::PartNativeOnly(part.name.clone()));
        }
        let sorted = parts::sort_trusted(&spec, &rest, trusted)?;
        if rest.is_empty() && removes.is_empty() {
            return Err(Refusal::MissingField("change".to_owned()));
        }
        let mut requires = self.requirements(&spec, &sorted, actor)?;
        requires.push(record(&spec, id, Need::Live, actor));
        let c = self.store.read().await;
        // First of all: is this a live record of this kind that the caller owns? Nothing else answers before that (no oracle for the
        // existence or the revision of another person's record).
        let sql = "SELECT o.rev FROM objects o WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL AND o.attributed_to_id = ?";
        let seen = c
            .query(
                sql,
                vec![id_value(id), text(&spec.kind), text(&actor.id.canonical())],
            )
            .await?;
        let Some(row) = seen.first() else {
            return Err(Refusal::RecordUnseen);
        };
        if get_int(row, 0)? != i64::try_from(expect.number()).unwrap_or(-1) {
            return Err(Refusal::Changed);
        }
        let top_sql = format!(
            "SELECT {} FROM {} WHERE object = ?",
            all_columns(spec.table),
            spec.table.name
        );
        let top = c.query(&top_sql, vec![id_value(id)]).await?;
        let Some(current) = top.first() else {
            return Err(Refusal::RecordUnseen);
        };
        let (row, mut changes) = merged(spec.table, current, &sorted.top, "", None)?;
        let mut rows = vec![RowWrite {
            table: spec.table,
            key: &["id"],
            values: row,
        }];
        let mut gone = Vec::new();
        for part in &spec.parts {
            let psql = format!(
                "SELECT {} FROM {} WHERE object = ? ORDER BY position",
                all_columns(part.table),
                part.table.name
            );
            let existing = c.query(&psql, vec![id_value(id)]).await?;
            let at = |n: u32| {
                existing.iter().find(|r| matches!(r.get(position_of(part)), Some(Value::Integer(p)) if *p == i64::from(n)))
            };
            for g in sorted.parts.iter().filter(|g| g.part.name == part.name) {
                rows.push(part_row(part, g, at(g.number), id, now, &mut changes)?);
            }
            for (_, n) in removes.iter().filter(|(p, _)| p.name == part.name) {
                let found = at(*n)
                    .ok_or_else(|| Refusal::UnknownField(format!("{}-{n}-remove", part.name)))?;
                gone.push(RowRemove {
                    table: part.table,
                    id: get_id(found, 0)?,
                });
                changes.push(FieldChange {
                    field: part.name.clone(),
                    row_key: Some(n.to_string()),
                    old: Some(LogValue::Text("present".to_owned())),
                    new: None,
                });
            }
        }
        let existing = if crate::part_rules::has_rules(&spec) {
            crate::part_rules::load(&c, &spec, id).await?
        } else {
            Vec::new()
        };
        crate::part_rules::verify(&spec, existing, &rows, &gone)?;
        rows.extend(extra.rows);
        drop(c);
        let name = sorted
            .top
            .iter()
            .find(|(col, _)| *col == spec.title)
            .map(|(_, t)| t.as_str());
        let unit = Unit {
            object: id,
            put: Put::Update { expect, name },
            activity: Kind::Update,
            actor,
            now,
            rows,
            changes,
            stamp: extra.stamp,
            requires,
            readings: extra.readings,
            removes: gone,
        };
        self.run(&unit)
            .await
            .map_err(|e| crate::unique::taken(e, &spec))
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

    async fn run(&self, unit: &Unit<'_>) -> Result<Created, Refusal> {
        let revision = put_and_log(&self.store, unit).await.map_err(|e| match e {
            fs_objects::Error::Required { field } if field == RECORD => Refusal::RecordUnseen,
            fs_objects::Error::Required { field } => Refusal::ReferenceUnseen(field),
            fs_objects::Error::NotFound(_) => Refusal::RecordUnseen,
            other => other.into(),
        })?;
        Ok(Created {
            id: unit.object,
            revision: revision.number(),
        })
    }
}

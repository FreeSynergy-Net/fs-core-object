//! The pieces of `items_apply` that are not the loop: the record's own fields in the same unit, the merge of the plans' rows, and what a
//! refused write is to the batch.
//!
//! Pattern: Unit of work (helpers of `item_batch`).

use fs_core_objects_store::log::FieldChange;
use fs_core_objects_store::{Require, RowRemove, RowWrite};
use turso::Value;

use crate::change_rows::RECORD;
use crate::item_batch_ops::Tried;
use crate::{ObjectHost, Refusal};
use fs_core_value::ObjectId;

pub(crate) type Written = Vec<RowWrite<'static>>;
pub(crate) type Gone = Vec<RowRemove<'static>>;

impl ObjectHost {
    /// The record's own fields of a batch (`own`, empty = none): their row, their log lines and their reference requirements go into the
    /// unit's lists; the answer is the new title when the title is among them.
    pub(crate) async fn record_in_unit<'a>(
        &self,
        spec: &'a crate::KindData,
        container: ObjectId,
        how: &crate::item_batch_ops::Apply<'_>,
        actor: &'a fs_core_value::PersonRef,
        out: (&mut Written, &mut Vec<FieldChange>, &mut Vec<Require<'a>>),
    ) -> Result<Option<String>, Tried> {
        let own = how.own;
        if own.is_empty() {
            return Ok(None);
        }
        let (rows, changes, requires) = out;
        let sorted = crate::parts::sort_trusted(spec, own, how.trusted)?;
        if !sorted.parts.is_empty() {
            return Err(Refusal::UnknownField(own[0].0.clone()).into());
        }
        requires.extend(self.requirements(spec, &sorted, actor)?);
        let (row, logged) = self.record_row(spec, container, &sorted).await?;
        rows.push(row);
        changes.extend(logged);
        Ok(sorted
            .top
            .iter()
            .find(|(c, _)| *c == spec.title)
            .map(|(_, t)| t.clone()))
    }

    /// The revision of the live record `container` of `spec` that the actor owns (a record-only batch has no part load to take it from).
    pub(crate) async fn record_revision(
        &self,
        spec: &crate::KindData,
        container: ObjectId,
        actor: &fs_core_value::PersonRef,
    ) -> Result<fs_core_value::Revision, Refusal> {
        let c = self.store.read().await;
        let sql = "SELECT o.rev FROM objects o WHERE o.id = ? AND o.type = ? AND o.deleted IS NULL AND o.attributed_to_id = ?";
        let found = c
            .query(
                sql,
                vec![
                    fs_core_objects_store::codec::id_value(container),
                    fs_core_objects_store::codec::text(&spec.kind),
                    fs_core_objects_store::codec::text(&actor.id.canonical()),
                ],
            )
            .await?;
        let row = found.first().ok_or(Refusal::RecordUnseen)?;
        u64::try_from(fs_core_objects_store::codec::get_int(row, 0)?)
            .ok()
            .and_then(fs_core_value::Revision::from_number)
            .ok_or(Refusal::Unavailable)
    }

    /// The record row of `container` with the given top fields merged in, and the changes to log.
    async fn record_row(
        &self,
        spec: &crate::KindData,
        container: ObjectId,
        sorted: &crate::parts::Sorted,
    ) -> Result<(RowWrite<'static>, Vec<FieldChange>), Refusal> {
        let c = self.store.read().await;
        let sql = format!(
            "SELECT {} FROM {} WHERE object = ?",
            crate::change_rows::all_columns(spec.table),
            spec.table.name
        );
        let top = c
            .query(
                &sql,
                vec![fs_core_objects_store::codec::id_value(container)],
            )
            .await?;
        let current = top.first().ok_or(Refusal::RecordUnseen)?;
        let (values, logged) =
            crate::change_rows::merged(spec.table, current, &sorted.top, "", None)?;
        Ok((
            RowWrite {
                table: spec.table,
                key: &["id"],
                values,
            },
            logged,
        ))
    }
}

/// What a refused write is to the batch: only a lost race on the revision or on the order key is worth a new read.
pub(crate) fn written_as_tried(e: fs_core_objects_store::Error) -> Tried {
    match e {
        fs_core_objects_store::Error::Required { field } if field == RECORD => {
            Tried(Refusal::RecordUnseen, false)
        }
        fs_core_objects_store::Error::Required { field } => {
            Tried(Refusal::ReferenceUnseen(field), false)
        }
        fs_core_objects_store::Error::NotFound(_) => Tried(Refusal::RecordUnseen, false),
        fs_core_objects_store::Error::Changed { .. } => Tried(Refusal::Changed, true),
        other if crate::item_place::is_rank_clash(&other) => Tried(Refusal::OrderRaced, true),
        other => Tried(other.into(), false),
    }
}

/// Adds one plan's rows and removals: a row written twice is kept once (the last), a row written and then removed is not written.
pub(crate) fn merge(rows: &mut Written, gone: &mut Gone, new_rows: Written, new_gone: Gone) {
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
                && matches!(x.values.first(), Some(Value::Text(t)) if fs_core_objects_store::codec::parse_id(t) == Some(g.id)))
        });
        gone.push(g);
    }
}

/// The audit trail tells a column a module's word wrote from a person's edit: one more line of the unit names the module.
pub(crate) fn mark_module(changes: &mut Vec<FieldChange>, how: &crate::item_batch_ops::Apply<'_>) {
    if let Some(prefix) = how.by {
        changes.push(FieldChange {
            field: "module-word".to_owned(),
            row_key: None,
            old: None,
            new: Some(fs_core_objects_store::log_codec::LogValue::Text(
                prefix.to_owned(),
            )),
        });
    }
}

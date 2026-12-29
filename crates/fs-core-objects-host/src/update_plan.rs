//! The checks of an update, apart from its write (`UpdatePlan`), so one transaction can write updates and creates of several kinds.
//!
//! Pattern: Prepared unit (the same split as `create_prepared`): `prepare_update` reads and checks, `UpdatePlan::unit` is the unit that writes.

use fs_core_objects_store::codec::{get_id, get_int, id_value, text};
use fs_core_objects_store::log::{FieldChange, Kind};
use fs_core_objects_store::log_codec::LogValue;
use fs_core_objects_store::{Need, Put, RowRemove, RowWrite, Unit};
use fs_core_value::{ObjectId, PersonRef, Revision};
use turso::Value;

use crate::change_rows::{all_columns, merged, part_row, position_of, record, split_removes};
use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal, parts};

/// One update, checked and built, not written yet.
pub(crate) struct UpdatePlan<'a> {
    object: ObjectId,
    name: Option<String>,
    expect: Revision,
    rows: Vec<RowWrite<'a>>,
    changes: Vec<FieldChange>,
    gone: Vec<RowRemove<'a>>,
    stamp: fs_core_objects_store::Stamp,
    pub(crate) requires: Vec<fs_core_objects_store::Require<'a>>,
    pub(crate) readings: Vec<fs_core_objects_store::Reading<'a>>,
}

impl<'a> UpdatePlan<'a> {
    /// The unit that writes it.
    pub(crate) fn unit(&'a self, actor: &'a PersonRef, now: i64) -> Unit<'a> {
        Unit {
            object: self.object,
            put: Put::Update {
                expect: self.expect,
                name: self.name.as_deref(),
            },
            activity: Kind::Update,
            actor,
            now,
            rows: self.rows.clone(),
            changes: self.changes.clone(),
            stamp: self.stamp.clone(),
            requires: self.requires.clone(),
            readings: self.readings.clone(),
            removes: self.gone.clone(),
        }
    }
}

impl ObjectHost {
    /// Checks the update of record `id` of `spec`'s kind and builds it (the checks of `update_trusted`, nothing is written).
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn prepare_update<'a>(
        &self,
        spec: &'a KindData,
        id: ObjectId,
        expect: u64,
        given: &[(String, String)],
        actor: &'a PersonRef,
        now: i64,
        trusted: &[String],
        extra: crate::extra::Extra<'a>,
    ) -> Result<UpdatePlan<'a>, Refusal> {
        if extra.native {
            spec.offers_to_module("update")?;
        } else {
            spec.offers("update")?;
        }
        let expect = Revision::from_number(expect).ok_or(Refusal::Changed)?;
        let (removes, rest) = split_removes(spec, given);
        if let Some((part, _)) = removes.iter().find(|(p, _)| p.native_only) {
            return Err(Refusal::PartNativeOnly(part.name.clone()));
        }
        let sorted = parts::sort_trusted(spec, &rest, trusted)?;
        if rest.is_empty() && removes.is_empty() {
            return Err(Refusal::MissingField("change".to_owned()));
        }
        let mut requires = self.requirements(spec, &sorted, actor)?;
        requires.push(record(spec, id, Need::Live, actor));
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
        let existing = if crate::part_rules::has_rules(spec) {
            crate::part_rules::load(&c, spec, id).await?
        } else {
            Vec::new()
        };
        crate::part_rules::verify(spec, existing, &rows, &gone)?;
        rows.extend(extra.rows);
        drop(c);
        let name = sorted
            .top
            .iter()
            .find(|(col, _)| *col == spec.title)
            .map(|(_, t)| t.clone());
        Ok(UpdatePlan {
            object: id,
            name,
            expect,
            rows,
            changes,
            gone,
            stamp: extra.stamp,
            requires,
            readings: extra.readings,
        })
    }
}

//! The small pieces of the change words: the removal markers, the merge of given fields into a current row, the part rows and the
//! requirement of the record itself.
//!
//! Pattern: Builder - the pieces of a change unit, built from the given fields and the current row.

use fs_core_objects_store::codec::{id_value, text};
use fs_core_objects_store::log::{FieldChange, Kind};
use fs_core_objects_store::log_codec::LogValue;
use fs_core_objects_store::{Need, Put, Require, RowWrite, Stamp, Table, Unit, new_id};
use fs_core_value::{ObjectId, PersonRef};
use turso::Value;

use crate::host::kebab;
use crate::kind_data::KindData;
use crate::parts::{self, Group, PartSpec};
use crate::{Refusal, fields};

/// The part rows to remove: the part and its number.
pub(crate) type Removals = Vec<(PartSpec, u32)>;

/// The part rows named `<part>-<n>-remove = true`, taken out of `given`; the rest stays.
pub(crate) fn split_removes(
    spec: &KindData,
    given: &[(String, String)],
) -> (Removals, Vec<(String, String)>) {
    let (mut removes, mut rest) = (Vec::new(), Vec::new());
    for (name, value) in given {
        let hit = spec.parts.iter().find_map(|p| {
            let n = name.strip_prefix(p.name.as_str())?.strip_prefix('-')?;
            let n = n.strip_suffix("-remove")?;
            Some((
                p.clone(),
                n.parse::<u32>().ok().filter(|n| (1..=p.max).contains(n))?,
            ))
        });
        match hit {
            Some(h) if value == "true" => removes.push(h),
            _ => rest.push((name.clone(), value.clone())),
        }
    }
    (removes, rest)
}

pub(crate) fn all_columns(table: &Table) -> String {
    table
        .cols
        .iter()
        .map(|c| c.name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The old value of a column as a log value (`None` when the column was empty).
pub(crate) fn old_logged(col: &fs_core_objects_store::Col, old: &Value) -> Option<LogValue> {
    fields::show_col(col, old).and_then(|t| fields::read(col, &t).ok().map(|(_, logged)| logged))
}

/// `current` with the given fields replaced; the changes of the activity, each with the row key `key` when it is a part row.
pub(crate) fn merged(
    table: &'static Table,
    current: &[Value],
    given: &[(&'static str, String)],
    prefix: &str,
    key: Option<u32>,
) -> Result<(Vec<Value>, Vec<FieldChange>), Refusal> {
    let mut row = current.to_vec();
    let mut changes = Vec::new();
    for (i, col) in table.cols.iter().enumerate() {
        let Some((_, typed)) = given.iter().find(|(n, _)| *n == col.name) else {
            continue;
        };
        let (value, logged) = fields::read(col, typed)?;
        changes.push(FieldChange {
            field: format!("{prefix}{}", kebab(col.name)),
            row_key: key.map(|k| k.to_string()),
            old: old_logged(col, &current[i]),
            new: Some(logged),
        });
        row[i] = value;
    }
    Ok((row, changes))
}

/// The field name the requirement of the record itself carries.
pub(crate) const RECORD: &str = "record";

pub(crate) fn record<'a>(
    spec: &'a KindData,
    id: ObjectId,
    need: Need,
    actor: &'a PersonRef,
) -> Require<'a> {
    Require {
        field: RECORD.to_owned(),
        need,
        object: id,
        kind: &spec.kind,
        owner: Some(actor),
        any_of: Vec::new(),
        revision: None,
    }
}

pub(crate) fn lifecycle<'a>(
    spec: &'a KindData,
    id: ObjectId,
    actor: &'a PersonRef,
    now: i64,
    put: Put<'a>,
    activity: Kind,
    need: Need,
) -> Unit<'a> {
    Unit {
        object: id,
        put,
        activity,
        actor,
        now,
        rows: Vec::new(),
        changes: Vec::new(),
        stamp: Stamp::default(),
        requires: vec![record(spec, id, need, actor)],
        readings: Vec::new(),
        removes: Vec::new(),
    }
}

pub(crate) fn rank_of(part: &PartSpec) -> usize {
    part.table
        .cols
        .iter()
        .position(|c| c.name == "rank")
        .unwrap_or(usize::MAX)
}

pub(crate) fn position_of(part: &PartSpec) -> usize {
    part.table
        .cols
        .iter()
        .position(|c| c.name == "position")
        .unwrap_or(usize::MAX)
}

/// The row of one named part: the existing one with the given fields replaced, or a new whole row.
pub(crate) fn part_row<'a>(
    part: &PartSpec,
    group: &Group,
    existing: Option<&Vec<Value>>,
    object: ObjectId,
    now: i64,
    changes: &mut Vec<FieldChange>,
) -> Result<RowWrite<'a>, Refusal> {
    let prefix = format!("{}.", part.name);
    let (values, logged) = if let Some(current) = existing {
        merged(
            part.table,
            current,
            &group.fields,
            &prefix,
            Some(group.number),
        )?
    } else {
        let own = [
            ("id", id_value(new_id(now)?)),
            ("object", id_value(object)),
            ("position", Value::Integer(i64::from(group.number))),
            ("rank", text(&crate::rank::of_number(group.number)?)),
        ];
        let label = format!("{}-{}-", part.name, group.number);
        let (v, mut l) = parts::row_of(part.table, &own, &group.fields, &label)?;
        for c in &mut l {
            c.row_key = Some(group.number.to_string());
            c.field = format!("{prefix}{}", c.field);
        }
        (v, l)
    };
    changes.extend(logged);
    Ok(RowWrite {
        table: part.table,
        key: &["id"],
        values,
    })
}

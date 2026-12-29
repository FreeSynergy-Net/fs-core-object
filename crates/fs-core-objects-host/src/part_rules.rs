//! The rules a sheet declares on a part, checked on the END state of a unit: a column unique within the container, a column that names a
//! row of another part of the same container, and a `one-of` group (the enum column says which columns are set).
//!
//! The end state is what the part tables of ONE container will hold when the unit commits: the rows as they are now, the rows the unit
//! writes in place of them, without the rows it removes. So a step renamed together with the rows that name it passes, and a step removed
//! while a row still names it does not. A name that nothing names any more is `name-unknown`; a name whose target this unit removed is
//! `still-named`.
//!
//! Pattern: Specification over the end state of a unit of work (pure data in, a refusal or nothing out).

use std::collections::HashSet;

use fs_core_objects_store::codec::id_value;
use fs_core_objects_store::{Conn, RowRemove, RowWrite, Table};
use turso::Value;

use crate::host::kebab;
use crate::kind_data::KindData;
use crate::parts::PartSpec;
use crate::{Refusal, fields};

/// A column (kebab) that names a column of a part of the same container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamesRule {
    /// The naming column.
    pub column: String,
    /// The part of the target column.
    pub part: String,
    /// The target column.
    pub target: String,
}

/// The `one-of` rule of a part: the select column (an enum) and, per word, the columns that must be set (the rest of the group empty).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OneOfRule {
    /// The select column.
    pub select: String,
    /// Every word of the select column with its columns.
    pub groups: Vec<(String, Vec<String>)>,
}

/// The rules of one part; all optional.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartRules {
    /// Columns whose value is unique among the rows of one container.
    pub unique: Vec<String>,
    /// Columns that name a row of another part of the same container (restrict).
    pub names: Vec<NamesRule>,
    /// The one-of group.
    pub one_of: Option<OneOfRule>,
}

impl PartRules {
    /// Whether any rule is declared.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.unique.is_empty() && self.names.is_empty() && self.one_of.is_none()
    }
}

/// The rows of every part of one container: part name and the full rows in column order.
pub(crate) type PartRows = Vec<(String, Vec<Vec<Value>>)>;

/// Whether the kind has any part rule at all (when none, nothing is read or checked).
pub(crate) fn has_rules(spec: &KindData) -> bool {
    spec.parts.iter().any(|p| !p.rules.is_empty())
}

/// The rows of every part of `object` as they are stored now.
pub(crate) async fn load(
    c: &Conn<'_>,
    spec: &KindData,
    object: fs_core_value::ObjectId,
) -> Result<PartRows, Refusal> {
    let mut out = Vec::new();
    for part in &spec.parts {
        let sql = format!(
            "SELECT {} FROM {} WHERE object = ? ORDER BY position, id",
            crate::change_rows::all_columns(part.table),
            part.table.name
        );
        let rows = c.query(&sql, vec![id_value(object)]).await?;
        out.push((
            part.name.clone(),
            rows.iter()
                .map(|r| {
                    (0..part.table.cols.len())
                        .filter_map(|i| r.get(i).cloned())
                        .collect()
                })
                .collect(),
        ));
    }
    Ok(out)
}

fn index(table: &Table, column: &str) -> Option<usize> {
    table.cols.iter().position(|c| kebab(c.name) == column)
}

fn text(table: &Table, row: &[Value], column: &str) -> Option<String> {
    index(table, column)
        .and_then(|i| row.get(i))
        .and_then(fields::show)
}

fn same_id(table: &Table, a: &[Value], b: &[Value]) -> bool {
    let i = index(table, "id").unwrap_or(0);
    a.get(i) == b.get(i)
}

/// The end state of the unit, per part: the rows as they are now, the rows the unit writes in place of them, without the rows it removes.
fn end_state(
    spec: &KindData,
    existing: PartRows,
    rows: &[RowWrite<'_>],
    removes: &[RowRemove<'_>],
) -> PartRows {
    let mut end = existing;
    for part in &spec.parts {
        if !end.iter().any(|(n, _)| *n == part.name) {
            end.push((part.name.clone(), Vec::new()));
        }
    }
    for part in &spec.parts {
        let Some(at) = end.iter().position(|(n, _)| *n == part.name) else {
            continue;
        };
        let list = &mut end[at].1;
        for w in rows.iter().filter(|w| w.table.name == part.table.name) {
            match list.iter().position(|r| same_id(part.table, r, &w.values)) {
                Some(i) => list[i].clone_from(&w.values),
                None => list.push(w.values.clone()),
            }
        }
        let idc = index(part.table, "id").unwrap_or(0);
        for gone in removes.iter().filter(|g| g.table.name == part.table.name) {
            let key = id_value(gone.id);
            list.retain(|r| r.get(idc) != Some(&key));
        }
    }
    end
}

fn rows_of<'a>(list: &'a PartRows, part: &str) -> &'a [Vec<Value>] {
    list.iter()
        .find(|(n, _)| n == part)
        .map_or(&[][..], |(_, r)| r.as_slice())
}

/// Checks the rules of every part against the end state of the unit.
///
/// # Errors
/// `duplicate`, `sum-mismatch`, `still-named` and `name-unknown`, each naming `<part>.<column>`.
pub(crate) fn verify(
    spec: &KindData,
    existing: PartRows,
    rows: &[RowWrite<'_>],
    removes: &[RowRemove<'_>],
) -> Result<(), Refusal> {
    if !has_rules(spec) {
        return Ok(());
    }
    let before = existing.clone();
    let end = end_state(spec, existing, rows, removes);
    for part in &spec.parts {
        let mine = rows_of(&end, &part.name);
        check_unique(part, mine)?;
        check_one_of(part, mine)?;
        for rule in &part.rules.names {
            let target = spec
                .parts
                .iter()
                .find(|p| p.name == rule.part)
                .ok_or_else(|| Refusal::NameUnknown(format!("{}.{}", part.name, rule.column)))?;
            let have: HashSet<String> = rows_of(&end, &target.name)
                .iter()
                .filter_map(|r| text(target.table, r, &rule.target))
                .collect();
            // What the target column held before the unit and no longer holds: removed or renamed by this unit.
            let gone: HashSet<String> = rows_of(&before, &target.name)
                .iter()
                .filter_map(|r| text(target.table, r, &rule.target))
                .filter(|v| !have.contains(v))
                .collect();
            for row in mine {
                let Some(v) = text(part.table, row, &rule.column) else {
                    continue;
                };
                if !have.contains(&v) {
                    let place = format!("{}.{}", part.name, rule.column);
                    return Err(if gone.contains(&v) {
                        Refusal::StillNamed(place)
                    } else {
                        Refusal::NameUnknown(place)
                    });
                }
            }
        }
    }
    Ok(())
}

fn check_unique(part: &PartSpec, rows: &[Vec<Value>]) -> Result<(), Refusal> {
    for column in &part.rules.unique {
        let mut seen = HashSet::new();
        for row in rows {
            if let Some(v) = text(part.table, row, column)
                && !seen.insert(v)
            {
                return Err(Refusal::Duplicate(format!("{}.{column}", part.name)));
            }
        }
    }
    Ok(())
}

fn check_one_of(part: &PartSpec, rows: &[Vec<Value>]) -> Result<(), Refusal> {
    let Some(rule) = &part.rules.one_of else {
        return Ok(());
    };
    let group: Vec<&String> = rule.groups.iter().flat_map(|(_, c)| c).collect();
    for row in rows {
        let bad = || Refusal::SumMismatch(format!("{}.{}", part.name, rule.select));
        let word = text(part.table, row, &rule.select).ok_or_else(bad)?;
        let (_, wanted) = rule
            .groups
            .iter()
            .find(|(w, _)| *w == word)
            .ok_or_else(bad)?;
        for column in &group {
            let set = index(part.table, column)
                .and_then(|i| row.get(i))
                .is_some_and(|v| !matches!(v, Value::Null));
            if set != wanted.contains(column) {
                return Err(bad());
            }
        }
    }
    Ok(())
}

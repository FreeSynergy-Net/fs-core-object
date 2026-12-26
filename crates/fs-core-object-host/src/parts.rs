//! Owned parts and field names: the kebab spelling of the wire, the read-only fields, and the child tables written and shown with a record.
//!
//! A part is a child table of a kind (columns `id`, `object` = the parent's object, `position` = its number, and its own fields). On the
//! wire a field of a part is named `<part>-<n>-<field>` (`step-2-title`), `n` from 1 to the part's `max`. The host writes the parent and
//! all its parts in one unit and shows them in the parent's list under the same names.
//!
//! Pattern: Value object (`PartSpec`), small pure functions over `KindSpec` data.

use fs_core_value::ObjectId;
use fs_objects::codec::{id_text, text};
use fs_objects::log::FieldChange;
use fs_objects::{Col, Conn, Table};
use turso::Value;

use crate::host::{KindSpec, kebab};
use crate::{Refusal, fields};

/// The columns the host fills itself; a caller never names them.
const OWN: [&str; 3] = ["id", "object", "position"];

/// One owned part of a kind: a child table with its own fields.
#[derive(Clone, Copy, Debug)]
pub struct PartSpec {
    /// The name of the part in kebab form (`step`).
    pub name: &'static str,
    /// The table: columns `id`, `object`, `position` and the part's fields.
    pub table: &'static Table,
    /// The most parts one record may hold (at least 1).
    pub max: u32,
}

/// The fields of one part row of a create.
pub(crate) struct Group {
    pub(crate) part: &'static PartSpec,
    pub(crate) number: u32,
    pub(crate) fields: Vec<(&'static str, String)>,
}

/// The fields of a create, sorted: the record's own columns and one group per part row.
pub(crate) struct Sorted {
    pub(crate) top: Vec<(&'static str, String)>,
    pub(crate) parts: Vec<Group>,
}

fn column(table: &'static Table, name: &str) -> Option<&'static Col> {
    table
        .cols
        .iter()
        .find(|c| !c.derived && !OWN.contains(&c.name) && kebab(c.name) == name)
}

/// Sorts `given` into the record's columns and the part rows; refuses an unknown, a read-only or a repeated field.
pub(crate) fn sort(spec: &KindSpec, given: &[(String, String)]) -> Result<Sorted, Refusal> {
    let mut out = Sorted {
        top: Vec::new(),
        parts: Vec::new(),
    };
    for (name, typed) in given {
        if is_read_only(spec, name) {
            return Err(Refusal::ReadOnly(name.clone()));
        }
        let unknown = || Refusal::UnknownField(name.clone());
        if let Some(col) = column(spec.table, name) {
            if out.top.iter().any(|(c, _)| *c == col.name) {
                return Err(unknown());
            }
            out.top.push((col.name, typed.clone()));
            continue;
        }
        let (part, number, col) = part_field(spec, name).ok_or_else(unknown)?;
        let at = out
            .parts
            .iter()
            .position(|g| g.part.name == part.name && g.number == number)
            .unwrap_or_else(|| {
                out.parts.push(Group {
                    part,
                    number,
                    fields: Vec::new(),
                });
                out.parts.len() - 1
            });
        let group = &mut out.parts[at];
        if group.fields.iter().any(|(c, _)| *c == col.name) {
            return Err(unknown());
        }
        group.fields.push((col.name, typed.clone()));
    }
    Ok(out)
}

/// A name the kind lists as read-only: the exact name, or for a part field `<part>-*-<field>` (every number at once).
fn is_read_only(spec: &KindSpec, name: &str) -> bool {
    if spec.read_only.contains(&name) {
        return true;
    }
    spec.parts.iter().any(|p| {
        let Some(rest) = name.strip_prefix(p.name).and_then(|r| r.strip_prefix('-')) else {
            return false;
        };
        rest.split_once('-').is_some_and(|(n, field)| {
            n.parse::<u32>().is_ok()
                && spec
                    .read_only
                    .contains(&format!("{}-*-{field}", p.name).as_str())
        })
    })
}

/// `<part>-<n>-<field>`: the part, its number (1 to `max`) and the column.
fn part_field(spec: &KindSpec, name: &str) -> Option<(&'static PartSpec, u32, &'static Col)> {
    spec.parts.iter().find_map(|p| {
        let rest = name.strip_prefix(p.name)?.strip_prefix('-')?;
        let (n, field) = rest.split_once('-')?;
        let number: u32 = n.parse().ok().filter(|n| (1..=p.max).contains(n))?;
        // One spelling per number: `step-01-title` is not `step-1-title`.
        if number.to_string() != n {
            return None;
        }
        Some((p, number, column(p.table, field)?))
    })
}

/// The row of `table`: the host's own columns from `own`, the rest from `given` (checked against the column); the changes to log.
pub(crate) fn row_of(
    table: &'static Table,
    own: &[(&str, Value)],
    given: &[(&'static str, String)],
    prefix: &str,
) -> Result<(Vec<Value>, Vec<FieldChange>), Refusal> {
    let mut row = Vec::with_capacity(table.cols.len());
    let mut changes = Vec::new();
    for col in table.cols {
        if let Some((_, v)) = own.iter().find(|(n, _)| *n == col.name) {
            row.push(v.clone());
        } else if let Some((_, typed)) = given.iter().find(|(n, _)| *n == col.name) {
            let (value, logged) = fields::read(col, typed)?;
            changes.push(FieldChange {
                field: kebab(col.name),
                row_key: None,
                old: None,
                new: Some(logged),
            });
            row.push(value);
        } else if col.null || col.derived {
            row.push(Value::Null);
        } else {
            return Err(Refusal::MissingField(format!(
                "{prefix}{}",
                kebab(col.name)
            )));
        }
    }
    Ok((row, changes))
}

/// The fields of the record row of `object` as kebab name and text (a field nobody said is absent).
pub(crate) async fn shown(
    c: &Conn<'_>,
    table: &Table,
    prefix: &str,
    object: &ObjectId,
) -> Result<Vec<(String, String)>, Refusal> {
    let cols: Vec<&str> = table
        .cols
        .iter()
        .map(|k| k.name)
        .filter(|n| !OWN.contains(n))
        .collect();
    let sql = format!(
        "SELECT {} FROM {} WHERE object = ?",
        cols.join(", "),
        table.name
    );
    let rows = c.query(&sql, vec![text(&id_text(*object))]).await?;
    Ok(rows.first().map_or_else(Vec::new, |r| {
        cols.iter()
            .zip(r)
            .filter_map(|(n, v)| fields::show(v).map(|t| (format!("{prefix}{}", kebab(n)), t)))
            .collect()
    }))
}

/// The part rows of `object`, in position order, as `<part>-<n>-<field>` and text.
pub(crate) async fn shown_parts(
    c: &Conn<'_>,
    part: &PartSpec,
    object: &ObjectId,
) -> Result<Vec<(String, String)>, Refusal> {
    let cols: Vec<&str> = part
        .table
        .cols
        .iter()
        .map(|k| k.name)
        .filter(|n| !matches!(*n, "id" | "object"))
        .collect();
    let sql = format!(
        "SELECT {} FROM {} WHERE object = ? ORDER BY position",
        cols.join(", "),
        part.table.name
    );
    let rows = c.query(&sql, vec![text(&id_text(*object))]).await?;
    let mut out = Vec::new();
    for r in &rows {
        let at = cols.iter().position(|n| *n == "position");
        let number = at
            .and_then(|i| r.get(i))
            .and_then(fields::show)
            .ok_or(Refusal::Unavailable)?;
        for (n, v) in cols.iter().zip(r).filter(|(n, _)| **n != "position") {
            if let Some(t) = fields::show(v) {
                out.push((format!("{}-{number}-{}", part.name, kebab(n)), t));
            }
        }
    }
    Ok(out)
}

/// The reference fields of a create: the name as the caller spelled it and the text of the target.
pub(crate) fn references(spec: &KindSpec, sorted: &Sorted) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (name, typed) in &sorted.top {
        if is_ref(spec.table, name) {
            out.push((kebab(name), typed.clone()));
        }
    }
    for g in &sorted.parts {
        for (name, typed) in &g.fields {
            if is_ref(g.part.table, name) {
                out.push((
                    format!("{}-{}-{}", g.part.name, g.number, kebab(name)),
                    typed.clone(),
                ));
            }
        }
    }
    out
}

fn is_ref(table: &Table, name: &str) -> bool {
    table
        .cols
        .iter()
        .any(|c| c.name == name && matches!(c.logical, fs_objects::Logical::Ref))
}

/// Every referenced object must be live and owned by `actor`; absent, trashed and not-seen answer the same.
pub(crate) async fn check_references(
    c: &Conn<'_>,
    refs: &[(String, String)],
    actor: &fs_core_value::PersonRef,
) -> Result<(), Refusal> {
    for (name, typed) in refs {
        let unseen = || Refusal::ReferenceUnseen(name.clone());
        let id = fs_objects::codec::parse_id(typed).ok_or_else(unseen)?;
        let rows = c
            .query(
                "SELECT 1 FROM objects o WHERE o.id = ? AND o.deleted IS NULL AND o.attributed_to_id = ?",
                vec![fs_objects::codec::id_value(id), text(&actor.id.canonical())],
            )
            .await?;
        if rows.is_empty() {
            return Err(unseen());
        }
    }
    Ok(())
}

//! Owned parts and field names: the kebab spelling of the wire, the read-only fields, and the child tables written and shown with a record.
//!
//! A part is a child table of a kind (columns `id`, `object` = the parent's object, `position` = its number, `rank` = its order key, and its own fields). On the
//! wire a field of a part is named `<part>-<n>-<field>` (`step-2-title`), `n` from 1 to the part's `max`. The host writes the parent and
//! all its parts in one unit and shows them in the parent's list under the same names.
//!
//! Pattern: Value object (`PartSpec`), small pure functions over `KindData` data.

use fs_core_objects_store::codec::{id_text, text};
use fs_core_objects_store::log::FieldChange;
use fs_core_objects_store::{Col, Conn, Table};
use fs_core_value::ObjectId;
use turso::Value;

use crate::host::kebab;
use crate::kind_data::KindData;
use crate::{Refusal, fields};

/// The columns the host fills itself; a caller never names them.
const OWN: [&str; 4] = ["id", "object", "position", "rank"];

/// One owned part of a kind: a child table with its own fields.
#[derive(Clone, Debug)]
pub struct PartSpec {
    /// The name of the part in kebab form (`step`).
    pub name: String,
    /// The table: columns `id`, `object`, `position` and the part's fields.
    pub table: &'static Table,
    /// The most parts one record may hold (at least 1).
    pub max: u32,
    /// The rules the sheet declares on this part (unique, names, one-of); checked on the end state of every unit.
    pub rules: crate::part_rules::PartRules,
    /// Only the module's own words write this part (`native_only` in the sheet): every generic word that would write it is refused.
    pub native_only: bool,
    /// The part is APPEND-ONLY (`append_only` in the sheet; always also `native_only`): rows only go on at the end, by `part_append`.
    pub append_only: bool,
}

impl PartSpec {
    /// A part `name` over `table`, at most `max` rows per record.
    #[must_use]
    pub fn new(name: &str, table: &'static Table, max: u32) -> Self {
        Self {
            name: name.to_owned(),
            table,
            max,
            rules: crate::part_rules::PartRules::default(),
            native_only: false,
            append_only: false,
        }
    }

    /// This part is append-only: written only by `part_append`, rows never changed or removed (it must be `native_only` too).
    #[must_use]
    pub fn append_only(mut self, append_only: bool) -> Self {
        self.append_only = append_only;
        self
    }

    /// This part written by the module's own words only.
    #[must_use]
    pub fn native_only(mut self, native_only: bool) -> Self {
        self.native_only = native_only;
        self
    }

    /// This part with the rules of its sheet.
    #[must_use]
    pub fn with_rules(mut self, rules: crate::part_rules::PartRules) -> Self {
        self.rules = rules;
        self
    }
}

/// The fields of one part row of a create.
pub(crate) struct Group {
    pub(crate) part: PartSpec,
    pub(crate) number: u32,
    pub(crate) fields: Vec<(&'static str, String)>,
}

/// The fields of a create, sorted: the record's own columns and one group per part row.
pub(crate) struct Sorted {
    pub(crate) top: Vec<(&'static str, String)>,
    pub(crate) parts: Vec<Group>,
}

pub(crate) fn column(table: &'static Table, name: &str) -> Option<&'static Col> {
    table
        .cols
        .iter()
        .find(|c| !c.derived && !OWN.contains(&c.name) && kebab(c.name) == name)
}

/// Sorts `given` into the record's columns and the part rows; refuses an unknown, a read-only or a repeated field.
///
/// The fields named in `trusted` (the host's own member columns) are not refused as read-only.
pub(crate) fn sort_trusted(
    spec: &KindData,
    given: &[(String, String)],
    trusted: &[String],
) -> Result<Sorted, Refusal> {
    let mut out = Sorted {
        top: Vec::new(),
        parts: Vec::new(),
    };
    for (name, typed) in given {
        let unknown = || Refusal::UnknownField(name.clone());
        // Unknown first (a name that is no field, or a part number out of range, is `field-unknown`), then read-only.
        let read_only = || Refusal::ReadOnly(name.clone());
        if let Some(col) = column(spec.table, name) {
            // No caller and no module word gives a column the host fills from the stamp or the owner column (the host adds them itself, after this check).
            if spec.computed_actor.contains(name)
                || spec
                    .one_per_owner
                    .as_ref()
                    .or(spec.unique_owner.as_ref())
                    .is_some_and(|c| kebab(c) == *name)
            {
                return Err(Refusal::ComputedColumnGiven(name.clone()));
            }
            if is_read_only(spec, name) && !trusted.contains(name) {
                return Err(read_only());
            }
            if out.top.iter().any(|(c, _)| *c == col.name) {
                return Err(unknown());
            }
            spec.check_name(&kebab(col.name), name, typed)?;
            out.top.push((col.name, typed.clone()));
            continue;
        }
        let (part, number, col) = part_field(spec, name).ok_or_else(unknown)?;
        if part.native_only {
            return Err(Refusal::PartNativeOnly(part.name.clone()));
        }
        spec.check_name(&format!("{}-*-{}", part.name, kebab(col.name)), name, typed)?;
        if is_read_only(spec, name) {
            return Err(read_only());
        }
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
pub(crate) fn is_read_only(spec: &KindData, name: &str) -> bool {
    if spec.read_only.iter().any(|r| r == name) {
        return true;
    }
    spec.parts.iter().any(|p| {
        let Some(rest) = name
            .strip_prefix(p.name.as_str())
            .and_then(|r| r.strip_prefix('-'))
        else {
            return false;
        };
        rest.split_once('-').is_some_and(|(n, field)| {
            n.parse::<u32>().is_ok() && spec.read_only.contains(&format!("{}-*-{field}", p.name))
        })
    })
}

/// `<part>-<n>-<field>`: the part, its number (1 to `max`) and the column.
pub(crate) fn part_field(spec: &KindData, name: &str) -> Option<(PartSpec, u32, &'static Col)> {
    spec.parts.iter().find_map(|p| {
        let rest = name.strip_prefix(p.name.as_str())?.strip_prefix('-')?;
        let (n, field) = rest.split_once('-')?;
        let number: u32 = n.parse().ok().filter(|n| (1..=p.max).contains(n))?;
        // One spelling per number: `step-01-title` is not `step-1-title`.
        if number.to_string() != n {
            return None;
        }
        Some((p.clone(), number, column(p.table, field)?))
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
            .filter_map(|(n, v)| {
                fields::show_named(table, n, v).map(|t| (format!("{prefix}{}", kebab(n)), t))
            })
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
        for (n, v) in cols
            .iter()
            .zip(r)
            .filter(|(n, _)| !matches!(**n, "position" | "rank"))
        {
            if let Some(t) = fields::show_named(part.table, n, v) {
                out.push((format!("{}-{number}-{}", part.name, kebab(n)), t));
            }
        }
    }
    Ok(out)
}

//! Planning the tables of a sheet: every name, type and count is checked here and nothing is built (nothing leaked).
//!
//! Pattern: Builder - the checked plan of a module's tables, before anything is built.

use crate::Refusal;
use crate::module_hist::{Hist, check_drops, check_history, default_literal};
use crate::module_types::Limits;
use fs_format_fsp::{FieldData, FieldType, KindSource, PartSource, Sees};

/// `name` as a column or table word: lower-case letters and digits joined by `_` (a `-` of the wire is turned into `_`), within `max`.
pub(crate) fn snake(name: &str, max: usize) -> Result<String, Refusal> {
    let s = name.replace('-', "_");
    let ok = !s.is_empty()
        && s.len() <= max
        && s.split('_').all(|w| {
            w.starts_with(|c: char| c.is_ascii_lowercase())
                && w.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        });
    if ok {
        Ok(s)
    } else {
        Err(Refusal::ColumnName(name.to_owned()))
    }
}

/// `CamelCase` of a kind key as a snake word (`PersonSettings` is `person_settings`).
pub(crate) fn snake_of_kind(kind: &str, max: usize) -> Result<String, Refusal> {
    let mut out = String::new();
    for (i, c) in kind.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    snake(&out, max).map_err(|_| Refusal::ColumnName(kind.to_owned()))
}

/// A field type is allowed: the closed set, an enum with words that are safe inside a `CHECK`. Builds nothing.
pub(crate) fn check_type(t: &FieldType, max: usize) -> Result<(), Refusal> {
    if let FieldType::Enum(words) = t {
        if words.is_empty() {
            return Err(Refusal::ColumnName("enum without words".to_owned()));
        }
        for w in words {
            // The words go into a CHECK: letters, digits, `-` and `_` only (no quote, no space).
            let ok = !w.is_empty()
                && w.len() <= max
                && w.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            if !ok {
                return Err(Refusal::ColumnName(w.clone()));
            }
        }
    }
    Ok(())
}

/// The checked plan of one table, before anything is leaked.
pub(crate) struct Plan {
    pub(crate) name: String,
    pub(crate) own: &'static [&'static str],
    /// The LIVE columns (not retired): the table as it is after the last version.
    pub(crate) fields: Vec<(String, FieldType, bool)>,
    /// Every column with its history, live or retired, in the order of the sheet.
    pub(crate) hist: Vec<Hist>,
    /// The kind keeps one record per owner: the table holds the host's column `owner` (an IRI, required) and a UNIQUE index over it.
    pub(crate) owner_slot: bool,
}

pub(crate) fn plan_table(
    name: String,
    part: bool,
    fields: &[FieldData],
    limits: &Limits,
) -> Result<Plan, Refusal> {
    if name.len() > limits.max_name * 3 {
        return Err(Refusal::TableNameInvalid(name));
    }
    if fields.len() > limits.max_fields {
        return Err(Refusal::ModuleTooLarge(name));
    }
    let mut out = Vec::new();
    let mut hist: Vec<Hist> = Vec::new();
    for f in fields {
        let col = snake(&f.name, limits.max_name)?;
        if crate::sql_words::refused(&col) {
            return Err(Refusal::ColumnName(f.name.clone()));
        }
        let reserved = ["id", "object", "position", "rank", "expect", "module_word"];
        if reserved.contains(&col.as_str()) || hist.iter().any(|h| h.name == col) {
            return Err(Refusal::ColumnName(f.name.clone()));
        }
        check_type(&f.field_type, limits.max_name)?; // checked now, built after every check passed
        let h = &f.history;
        let was = match &h.renamed {
            Some(r) => {
                let old = snake(&r.was, limits.max_name)?;
                if crate::sql_words::refused(&old) || reserved.contains(&old.as_str()) {
                    return Err(Refusal::ColumnName(r.was.clone()));
                }
                Some((old, r.in_version))
            }
            None => None,
        };
        if f.required && h.since > 1 && h.default.is_none() {
            return Err(Refusal::ColumnRequiredWithoutDefault(f.name.clone()));
        }
        let default = h
            .default
            .as_ref()
            .map(|d| default_literal(&f.name, &f.field_type, d))
            .transpose()?;
        if h.retired_in.is_none() {
            out.push((col.clone(), f.field_type.clone(), f.required));
        }
        hist.push(Hist {
            kebab: f.name.clone(),
            name: col,
            was,
            field_type: f.field_type.clone(),
            required: f.required,
            since: h.since,
            default,
            retired_in: h.retired_in,
        });
    }
    check_history(&hist)?;
    let own: &'static [&'static str] = if part {
        &["id", "object", "position", "rank"]
    } else {
        &["id", "object"]
    };
    Ok(Plan {
        name,
        own,
        fields: out,
        hist,
        owner_slot: false,
    })
}

/// The column of the one-per-owner slot: the host's, never a field of the sheet.
pub(crate) const OWNER_COLUMN: &str = "owner";

/// Adds the host's `owner` column (an IRI, required, from the first version) to the plan of a kind that keeps one record per owner; a
/// sheet field of that name is refused.
fn add_owner_slot(kind: &KindSource, top: &mut Plan) -> Result<(), Refusal> {
    if top.hist.iter().any(|h| h.name == OWNER_COLUMN) {
        return Err(Refusal::OnePerOwnerWrong(kind.kind.clone()));
    }
    top.fields
        .push((OWNER_COLUMN.to_owned(), FieldType::Iri, true));
    top.hist.push(Hist {
        kebab: OWNER_COLUMN.to_owned(),
        name: OWNER_COLUMN.to_owned(),
        was: None,
        field_type: FieldType::Iri,
        required: true,
        since: 1,
        default: None,
        retired_in: None,
    });
    top.owner_slot = true;
    Ok(())
}

/// A computed column names a word the host knows (the set is closed: today `actor`) and a top field of the kind.
fn check_computed(kind: &KindSource) -> Result<(), Refusal> {
    for (name, word) in &kind.computed {
        let known = matches!(word, fs_format_fsp::ComputedWord::Actor);
        if !known || !kind.fields.iter().any(|f| f.name == *name) {
            return Err(Refusal::ComputedInvalid(name.clone()));
        }
    }
    Ok(())
}

/// One kind of a sheet, checked: its table and the tables of its parts.
pub(crate) type Planned<'a> = (&'a KindSource, Plan, Vec<(&'a PartSource, Plan)>);

/// Checks every name, type and count of the sheet and plans the tables; builds nothing.
pub(crate) fn plan_module<'a>(
    prefix: &str,
    module: &str,
    kinds: &'a [KindSource],
    limits: &Limits,
) -> Result<Vec<Planned<'a>>, Refusal> {
    let mut plans: Vec<Planned<'a>> = Vec::new();
    let mut count = 0_usize;
    for kind in kinds {
        let k = snake_of_kind(&kind.kind, limits.max_name)?;
        check_entries(kind, limits)?;
        let mut top = plan_table(format!("{prefix}_{k}"), false, &kind.fields, limits)?;
        if kind.one_per_owner {
            add_owner_slot(kind, &mut top)?;
        }
        check_computed(kind)?;
        let mut part_plans = Vec::new();
        for part in &kind.parts {
            let p = snake(&part.name, limits.max_name)?;
            if part.max == 0 {
                return Err(Refusal::ColumnName(part.name.clone()));
            }
            if part.max as usize > limits.max_part_rows {
                return Err(Refusal::ModuleTooLarge(format!(
                    "{}.{}",
                    kind.kind, part.name
                )));
            }
            part_plans.push((
                part,
                plan_table(format!("{prefix}_{k}_{p}"), true, &part.fields, limits)?,
            ));
        }
        check_drops(kind, &top, &part_plans)?;
        count += 1 + part_plans.len();
        plans.push((kind, top, part_plans));
    }
    if count == 0 || count > limits.max_tables {
        return Err(Refusal::ModuleTooLarge(module.to_owned()));
    }
    Ok(plans)
}

/// The `read_only`, `refs` and `Sees::Flag` entries of a kind are checked against its fields: a misspelled name must not protect or
/// point at nothing, a reference field must have its entry and an entry must sit on a reference field.
fn check_entries(kind: &KindSource, limits: &Limits) -> Result<(), Refusal> {
    // The names a generic write knows: a top field, or `<part>-*-<field>` for every row of a part.
    let mut known: Vec<(String, bool)> = Vec::new();
    for f in &kind.fields {
        known.push((f.name.clone(), matches!(f.field_type, FieldType::Ref)));
    }
    for p in &kind.parts {
        for f in &p.fields {
            known.push((
                format!("{}-*-{}", p.name, f.name),
                matches!(f.field_type, FieldType::Ref),
            ));
        }
    }
    // The refs and read-only entries a part declares on its own columns count like the generic `<part>-*-<field>` entries of the kind.
    let mut refs: Vec<(String, String)> = kind.refs.clone();
    let mut read_only: Vec<String> = kind.read_only.clone();
    for p in &kind.parts {
        for (column, target) in &p.refs {
            refs.push((format!("{}-*-{column}", p.name), target.clone()));
        }
        for column in &p.read_only {
            read_only.push(format!("{}-*-{column}", p.name));
        }
    }
    let is_known = |name: &str| known.iter().any(|(n, _)| n == name);
    for name in &read_only {
        // `<part>-<n>-<field>` names one row; the same field of every row is `<part>-*-<field>`.
        let numbered = kind.parts.iter().any(|p| {
            p.fields.iter().any(|f| {
                name.strip_prefix(&format!("{}-", p.name))
                    .and_then(|rest| rest.strip_suffix(&format!("-{}", f.name)))
                    .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            })
        });
        if !is_known(name) && !numbered {
            return Err(Refusal::SheetEntryUnknown(name.clone()));
        }
    }
    for (field, _) in &refs {
        if !known.iter().any(|(n, is_ref)| n == field && *is_ref) {
            return Err(Refusal::SheetEntryUnknown(field.clone()));
        }
    }
    for (name, is_ref) in &known {
        if *is_ref && !refs.iter().any(|(f, _)| f == name) {
            return Err(Refusal::SheetEntryUnknown(name.clone()));
        }
    }
    if let Sees::Flag(field) = &kind.sees {
        let is_bool = kind
            .fields
            .iter()
            .any(|f| f.name == *field && matches!(f.field_type, FieldType::Bool));
        if !is_bool {
            return Err(Refusal::SheetEntryUnknown(field.clone()));
        }
    }
    // The title is spelled as a column word here; that it is a text field of the resolved kind is checked in `module.rs` (`MissingField`).
    snake(&kind.title, limits.max_name)?;
    Ok(())
}

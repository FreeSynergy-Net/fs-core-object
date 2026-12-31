//! The history of a column in a plan: its names, its version of joining and leaving, its default as an SQL literal, and the check that a
//! retired column is not one the kind still needs.
//!
//! Pattern: Value object (`Hist`) with its checks.

use crate::Refusal;
use crate::module_plan::Plan;
use fs_format_fsp::{FieldType, KindSource, PartSource, Scalar, Sees};

/// One column with its history, live or retired (the steps of a kind are derived from these).
pub(crate) struct Hist {
    /// The wire name (kebab), for the rules of a part and the title.
    pub(crate) kebab: String,
    /// The column name now.
    pub(crate) name: String,
    /// The column name before its rename and the version of the rename.
    pub(crate) was: Option<(String, u32)>,
    pub(crate) field_type: FieldType,
    pub(crate) required: bool,
    pub(crate) since: u32,
    /// The text of the default as an SQL literal (checked against the type).
    pub(crate) default: Option<String>,
    pub(crate) retired_in: Option<u32>,
}

/// An SQL literal for the default of a column, checked against the column type (`Ref`, `Iri` and `FreeText` take none; a text is a kebab word).
pub(crate) fn default_literal(name: &str, t: &FieldType, d: &Scalar) -> Result<String, Refusal> {
    let refused = || Refusal::ColumnDefaultRefused(name.to_owned());
    let safe = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    };
    match (t, d) {
        (FieldType::Int | FieldType::Utc, Scalar::Int(n)) => Ok(n.to_string()),
        (FieldType::Bool, Scalar::Bool(b)) => Ok(i64::from(*b).to_string()),
        (FieldType::Real, Scalar::Real(f)) => Ok(f.get().to_string()),
        (FieldType::Local, Scalar::Text(s)) => fs_core_time::WallTime::parse(s)
            .map(|w| w.to_seconds().to_string())
            .map_err(|_| refused()),
        (FieldType::Date, Scalar::Text(s)) => fs_core_time::Date::parse(s)
            .map(|d| d.to_days().to_string())
            .map_err(|_| refused()),
        (FieldType::Enum(words), Scalar::Text(s)) if words.contains(s) => Ok(format!("'{s}'")),
        (FieldType::Text | FieldType::Name, Scalar::Text(s)) if safe(s) => Ok(format!("'{s}'")),
        _ => Err(refused()),
    }
}

/// A retired column must not be one the kind still needs: its title, the flag of `Sees::Flag`, or a column a rule of its part names.
pub(crate) fn check_drops(
    kind: &KindSource,
    top: &Plan,
    part_plans: &[(&PartSource, Plan)],
) -> Result<(), Refusal> {
    let refused = |n: &str| Refusal::ColumnDropRefused(n.to_owned());
    for h in top.hist.iter().filter(|h| h.retired_in.is_some()) {
        let flag = kind
            .sees
            .iter()
            .any(|s| matches!(s, Sees::Flag(f) if *f == h.kebab));
        if h.kebab == kind.title || flag {
            return Err(refused(&h.kebab));
        }
    }
    for (part, plan) in part_plans {
        for h in plan.hist.iter().filter(|h| h.retired_in.is_some()) {
            let in_one_of = part.one_of.as_ref().is_some_and(|o| {
                o.select == h.kebab || o.groups.iter().any(|(_, cols)| cols.contains(&h.kebab))
            });
            let named = part
                .names
                .iter()
                .any(|n| n.column == h.kebab || (n.part == part.name && n.target == h.kebab));
            let other = kind.parts.iter().any(|p| {
                p.names
                    .iter()
                    .any(|n| n.part == part.name && n.target == h.kebab)
            });
            if part.unique.contains(&h.kebab) || in_one_of || named || other {
                return Err(refused(&format!("{}.{}", part.name, h.kebab)));
            }
        }
    }
    Ok(())
}

/// The versions of one column must be in order (it renames and retires after it joined, and retires no earlier than it renames), and no
/// column may take the name another column still has in the version the rename happens.
pub(crate) fn check_history(hist: &[Hist]) -> Result<(), Refusal> {
    let bad = |h: &Hist| Refusal::SheetEntryUnknown(h.kebab.clone());
    for h in hist {
        let renamed_at = h.was.as_ref().map(|(_, v)| *v);
        let late_rename = renamed_at.is_some_and(|r| r <= h.since);
        let early_drop = h.retired_in.is_some_and(|r| r <= h.since);
        let drop_before_rename = matches!((h.retired_in, renamed_at), (Some(d), Some(r)) if d < r);
        if late_rename || early_drop || drop_before_rename {
            return Err(bad(h));
        }
    }
    for h in hist {
        let Some((old, at)) = &h.was else { continue };
        // At the version of the rename another column, alive then, may not already carry the old name.
        let clash = hist.iter().any(|g| {
            !std::ptr::eq(g, h)
                && g.since < *at
                && g.retired_in.is_none_or(|r| r > *at)
                && match &g.was {
                    Some((was, in_version)) if *at < *in_version => was == old,
                    _ => g.name == *old,
                }
        });
        if clash {
            return Err(bad(h));
        }
    }
    Ok(())
}

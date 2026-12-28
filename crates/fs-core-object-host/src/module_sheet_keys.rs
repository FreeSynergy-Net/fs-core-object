//! The sheet keys that the host adds to a kind's plan or checks beyond the fields: `one_per_owner` (the host's `owner` column), `computed`
//! (a closed set of words, a top field) and `on_gone` (a reference field).
//!
//! Pattern: Specification - checks of a kind's keys, plus the one column the host adds to the plan.

use crate::Refusal;
use crate::module_hist::Hist;
use crate::module_plan::Plan;
use fs_format_fsp::{FieldType, KindSource};

/// The checks of the keys of `kind`, and the owner column added to `top` when the kind keeps one record per owner.
pub(crate) fn check(kind: &KindSource, top: &mut Plan) -> Result<(), Refusal> {
    if kind.one_per_owner {
        add_owner_slot(kind, top)?;
    }
    check_computed(kind)?;
    check_on_gone(kind)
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

/// An `on_gone` field is a reference field of the kind with its target entry (the reader checks the key sits on a reference).
fn check_on_gone(kind: &KindSource) -> Result<(), Refusal> {
    for (name, _) in &kind.on_gone {
        if !kind.refs.iter().any(|(field, _)| field == name) {
            return Err(Refusal::SheetEntryUnknown(name.clone()));
        }
    }
    Ok(())
}

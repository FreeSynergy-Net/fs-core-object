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
        top.owner_slot = true;
    }
    if let Some(member) = &kind.member {
        add_member_columns(kind, member, top)?;
    }
    check_unique(kind, top)?;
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

/// The compare key of a member's name: the host's column, written by the member words only.
pub(crate) const MEMBER_KEY_COLUMN: &str = "name_key";

/// The format column of a member kind whose sheet names no `format-role` field: the host's own column.
pub(crate) const MEMBER_FORMAT_COLUMN: &str = "member_format";

/// A kind that is a member of a tree (the sheet keys `member-of`, `parent`, `name-role`, ...): the host turns them into its `MemberSpec` columns.
/// The parent column is optional in the table (a root has none, whatever the sheet says of a member), the format column is an optional text
/// (set on a root only), and the host adds the compare key of the name. The name field must be the title of the kind. A key the host does not
/// serve yet (`order-role`) is refused, never ignored; the compare key rule comes from the format of the tree.
fn add_member_columns(
    kind: &KindSource,
    member: &fs_format_fsp::Member,
    top: &mut Plan,
) -> Result<(), Refusal> {
    let bad = || Refusal::NotMembers(kind.kind.clone());
    let snake_of = |name: &str| name.replace('-', "_");
    if member.order_role.is_some()
        || kind.title.replace('_', "-") != member.name_role.replace('_', "-")
    {
        return Err(bad());
    }
    let parent = snake_of(&member.parent);
    let slot = |top: &mut Plan, name: &str, optional: bool| -> bool {
        let found = top.fields.iter_mut().find(|(n, _, _)| n == name);
        let found = found.map(|(_, t, required)| {
            if optional {
                *required = false;
            }
            matches!(t, FieldType::Ref | FieldType::Text | FieldType::Name)
        });
        if let Some(h) = top.hist.iter_mut().find(|h| optional && h.name == name) {
            h.required = false;
        }
        found.unwrap_or(false)
    };
    if !slot(top, &parent, true) {
        return Err(bad());
    }
    let format = if let Some(field) = &member.format_role {
        let name = snake_of(field);
        if !slot(top, &name, true) {
            return Err(bad());
        }
        name
    } else {
        add_column(top, MEMBER_FORMAT_COLUMN, false);
        MEMBER_FORMAT_COLUMN.to_owned()
    };

    add_column(top, MEMBER_KEY_COLUMN, true);
    top.member = Some((parent, MEMBER_KEY_COLUMN.to_owned(), format));
    Ok(())
}

/// Adds a host column (text) to a plan, from the first version.
fn add_column(top: &mut Plan, name: &str, required: bool) {
    top.fields
        .push((name.to_owned(), FieldType::Text, required));
    top.hist.push(Hist {
        kebab: name.replace('_', "-"),
        name: name.to_owned(),
        was: None,
        field_type: FieldType::Text,
        required,
        since: 1,
        default: None,
        retired_in: None,
    });
}

/// A field marked `unique = true` is a live scalar column of the kind (the reader refused a multiple or non-scalar field); the plan keeps the
/// column names for the UNIQUE index. A name that is no field of the kind is refused.
fn check_unique(kind: &KindSource, top: &mut Plan) -> Result<(), Refusal> {
    // `value-taken` over a global index tells anyone that a value exists: a kind everybody sees (public by design) has one global index; a
    // kind only its owner sees has an index per owner (the value is taken only by the same person's own records).
    if !kind.unique.is_empty() && kind.sees != fs_format_fsp::Sees::Shared {
        if kind.sees != fs_format_fsp::Sees::Owner {
            return Err(Refusal::UniqueNotShared(kind.kind.clone()));
        }
        if !top.owner_slot {
            add_owner_slot(kind, top)?;
        }
        top.owner_scoped = true;
    }
    for name in &kind.unique {
        let column = name.replace('-', "_");
        if !top.fields.iter().any(|(n, _, _)| *n == column) {
            return Err(Refusal::SheetEntryUnknown(name.clone()));
        }
        top.unique.push(column);
    }
    Ok(())
}

//! The kind option `one_per_owner`: the host keeps at most ONE record of the kind per owner, live or in the trash.
//!
//! The kind names one column of its own table (`owner`, text or IRI, required) and a UNIQUE index over exactly that column. The host fills
//! the column with the creating actor's id inside the create, so the store's unique index refuses a second record in the same transaction
//! (never read-then-write): `one-per-owner-taken`. A trashed record keeps its slot until it is purged (a restore cannot collide); the purge
//! removes the row and so frees the slot. Nobody gives the column: it is read-only for every caller.
//!
//! Pattern: Specification (the kind's table must carry the column and the unique index) over the store's unique constraint.

use fs_core_value::PersonRef;

use crate::Refusal;
use crate::host::kebab;
use crate::kind_data::KindData;

/// The checks of a kind that sets `one_per_owner`: the column is a required, non-derived text or IRI column and the table holds a UNIQUE
/// index over exactly that column.
///
/// # Errors
/// [`Refusal::OnePerOwnerWrong`] naming the kind.
pub(crate) fn check(kinds: &[KindData]) -> Result<(), Refusal> {
    use fs_objects::spec::Logical::{Iri, Text};
    for k in kinds {
        let Some(column) = &k.one_per_owner else {
            continue;
        };
        let typed = k
            .table
            .col(column)
            .filter(|c| !c.derived)
            .is_some_and(|c| !c.null && matches!(c.logical, Text | Iri));
        let unique = k
            .table
            .indexes
            .iter()
            .any(|i| is_owner_index(i, k.table.name, column));
        if !typed || !unique || !k.read_only.contains(&kebab(column)) || k.layered.is_some() {
            return Err(Refusal::OnePerOwnerWrong(k.kind.clone()));
        }
    }
    Ok(())
}

/// Whether `sql` is `CREATE UNIQUE INDEX <name> ON <table> (<column>)`.
fn is_owner_index(sql: &str, table: &str, column: &str) -> bool {
    let words: Vec<&str> = sql.split_whitespace().collect();
    let head_ok = words.len() > 5
        && words[..3]
            .join(" ")
            .eq_ignore_ascii_case("CREATE UNIQUE INDEX")
        && words[4].eq_ignore_ascii_case("ON");
    let (Some(open), Some(close)) = (sql.rfind('('), sql.rfind(')')) else {
        return false;
    };
    let on_table = words
        .get(5)
        .is_some_and(|w| w.trim_end_matches('(') == table);
    head_ok && on_table && sql[open + 1..close].trim() == column
}

/// The fields of a create with the owner column filled from `actor`; a caller that names the column is refused.
///
/// # Errors
/// [`Refusal::ComputedColumnGiven`].
pub(crate) fn fill(
    spec: &KindData,
    given: &[(String, String)],
    actor: &PersonRef,
) -> Result<Vec<(String, String)>, Refusal> {
    let Some(column) = &spec.one_per_owner else {
        return Ok(given.to_vec());
    };
    let name = kebab(column);
    if given.iter().any(|(n, _)| *n == name) {
        return Err(Refusal::ComputedColumnGiven(name));
    }
    let mut row = given.to_vec();
    row.push((name, actor.id.canonical()));
    Ok(row)
}

/// A refusal of the store's unique index over the owner column of `spec`'s table is `one-per-owner-taken`; any other refusal stays.
pub(crate) fn taken(e: Refusal, spec: &KindData) -> Refusal {
    let Some(column) = &spec.one_per_owner else {
        return e;
    };
    match e {
        Refusal::Invalid(problems)
            if problems.iter().any(|p| {
                let reason = p.reason.to_lowercase();
                p.field == "store"
                    && reason.contains("unique")
                    && reason.contains(spec.table.name)
                    && reason.contains(column.as_str())
            }) =>
        {
            Refusal::OnePerOwnerTaken
        }
        other => other,
    }
}

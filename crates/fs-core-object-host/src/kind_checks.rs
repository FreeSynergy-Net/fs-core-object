//! The checks of kinds as a set: every name has a wire spelling, a table belongs to one kind or part.
//!
//! Pattern: Specification - rules a set of kinds must satisfy, checked as functions.

use crate::Refusal;
use crate::kind_data::KindData;

/// The columns of every kind and part must be spelled so that the wire can name them: lower-case words of letters and digits joined by
/// `_` (`due_date` is `due-date` on the wire); a name like `dueDate` could never be written, so it is refused when the kinds are built.
///
/// # Errors
/// [`Refusal::ColumnName`] naming the first column that has no wire spelling.
pub fn check_kinds(kinds: &[KindData]) -> Result<(), Refusal> {
    let tables = kinds
        .iter()
        .flat_map(|k| std::iter::once(k.table).chain(k.parts.iter().map(|p| p.table)));
    for table in tables {
        // A table name is lower snake case too (letters and digits joined by `_`), so two spellings of one table cannot exist.
        if !is_snake(table.name) {
            return Err(Refusal::ColumnName(table.name.to_owned()));
        }
        for col in table.cols {
            let ok = is_snake(col.name);
            // `id` and `expect` are the reserved parameter names of the change words.
            if !ok || col.name == "expect" || col.name == "module_word" {
                return Err(Refusal::ColumnName(col.name.to_owned()));
            }
        }
    }
    for k in kinds {
        if let Some(p) = k.parts.iter().find(|p| p.append_only && !p.native_only) {
            return Err(Refusal::AppendNeedsNative(format!("{}.{}", k.kind, p.name)));
        }
    }
    for k in kinds {
        word_written_ok(k)?;
        run_outcome_ok(k)?;
    }
    crate::members::check(kinds)?;
    crate::group_spec::check(kinds)?;
    crate::layer::check(kinds)
}

/// No part is declared with a maximum above the ceiling of `limits` (`max_part_rows`): a sheet that asks for more is refused by the planner,
/// a kind described in code by this check.
///
/// # Errors
/// [`Refusal::ModuleTooLarge`] naming `<kind>.<part>`.
pub(crate) fn check_part_ceiling(
    kinds: &[KindData],
    limits: &crate::Limits,
) -> Result<(), Refusal> {
    for k in kinds {
        if let Some(p) = k
            .parts
            .iter()
            .find(|p| p.max as usize > limits.max_part_rows)
        {
            return Err(Refusal::ModuleTooLarge(format!("{}.{}", k.kind, p.name)));
        }
    }
    Ok(())
}

/// The names of the tables a kind writes: its own and those of its parts.
fn table_names(kind: &KindData) -> Vec<&'static str> {
    std::iter::once(kind.table.name)
        .chain(kind.parts.iter().map(|p| p.table.name))
        .collect()
}

/// A table belongs to ONE kind or part: two kinds over the same table (or a part table shared) would mix their rows.
///
/// # Errors
/// [`Refusal::TableShared`] naming the first table used twice.
pub fn check_tables<'a>(kinds: impl IntoIterator<Item = &'a KindData>) -> Result<(), Refusal> {
    let mut seen: Vec<&'static str> = Vec::new();
    for kind in kinds {
        for name in table_names(kind) {
            // SQL table names are case-insensitive: `Tasks_Task` and `tasks_task` are one table.
            if seen.iter().any(|s| s.eq_ignore_ascii_case(name)) {
                return Err(Refusal::TableShared(name.to_owned()));
            }
            seen.push(name);
        }
    }
    Ok(())
}

/// Lower-case words of letters and digits (each starting with a letter) joined by `_`.
fn is_snake(name: &str) -> bool {
    name.split('_').all(|w| {
        !w.is_empty()
            && w.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && w.starts_with(|c: char| c.is_ascii_lowercase())
    })
}

/// Every name of `word_written` is a name of `read_only` AND a field of the kind (a record column, or `<part>-*-<column>` of a part): the
/// names are matched exactly, `*` stands only for the part number.
/// A kind that takes outcomes (`run_outcome`) names a part that is native-only and append-only with the columns `value`, `actor` and
/// `acting`, and two columns of its own table (the declared seat, the end state) that NO generic word writes: both are `read_only`, so a
/// person or a run of the person cannot name itself the seat or un-end the run. Anything else is refused, no host starts with it.
fn run_outcome_ok(kind: &KindData) -> Result<(), Refusal> {
    let Some(spec) = &kind.run_outcome else {
        return Ok(());
    };
    let wrong = || Refusal::RunOutcomeSpecWrong(kind.kind.clone());
    for column in [&spec.seat_column, &spec.ended_column] {
        let is_column = kind.table.cols.iter().any(|c| c.name == column);
        if !is_column || !kind.read_only.contains(&crate::host::kebab(column)) {
            return Err(wrong());
        }
    }
    let part = kind
        .parts
        .iter()
        .find(|p| p.name == spec.part)
        .ok_or_else(wrong)?;
    let has = |name: &str| part.table.cols.iter().any(|c| c.name == name);
    if !(part.native_only && part.append_only && has("value") && has("actor") && has("acting")) {
        return Err(wrong());
    }
    Ok(())
}

fn word_written_ok(kind: &KindData) -> Result<(), Refusal> {
    for name in &kind.word_written {
        let is_field = kind
            .table
            .cols
            .iter()
            .any(|c| crate::host::kebab(c.name) == *name)
            || kind.parts.iter().any(|p| {
                p.table
                    .cols
                    .iter()
                    .any(|c| format!("{}-*-{}", p.name, crate::host::kebab(c.name)) == *name)
            });
        if !kind.read_only.contains(name) || !is_field {
            return Err(Refusal::WordWrittenInvalid(name.clone()));
        }
    }
    Ok(())
}

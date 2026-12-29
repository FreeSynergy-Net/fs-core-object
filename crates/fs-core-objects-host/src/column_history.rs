//! The steps of a kind that has a history: the first version's tables as one `Create`, then, for every later version, the `ALTER TABLE`
//! statements its columns ask for (rename, drop, add; in this order inside a version, so a column renamed away and a new column with its old name can share a version). A kind with no history has one `Create` of the
//! tables as they are now, so the steps (and their fingerprints) of every existing module stay as they are.
//!
//! The history is read from the sheet, never guessed from a diff: a rename and a drop plus an add look the same in a diff. The statements are
//! written here from checked words only; a sheet never carries SQL.
//!
//! Pattern: Builder - the tables of version 1 and the ordered steps of a kind from its checked plans.

use fs_core_objects_store::{Col, Step, Table};

use crate::module_build::{build_table_with, leak, logical};
use crate::module_hist::Hist;
use crate::module_plan::Plan;

/// Whether any column of the plans has a history beyond its first version (a later `since`, a rename or a retirement).
fn has_history(plans: &[&Plan]) -> bool {
    plans
        .iter()
        .flat_map(|p| &p.hist)
        .any(|h| h.since > 1 || h.was.is_some() || h.retired_in.is_some())
}

/// The name a column has in version `v`.
fn name_at(h: &Hist, v: u32) -> &str {
    match &h.was {
        Some((old, in_version)) if v < *in_version => old,
        _ => &h.name,
    }
}

/// The table of version 1 of `plan`: the columns that exist from the start, under the names they had then.
fn first_table(plan: &Plan) -> Table {
    let cols: Vec<(String, fs_format_fsp::FieldType, bool)> = plan
        .hist
        .iter()
        .filter(|h| h.since <= 1)
        .map(|h| (name_at(h, 1).to_owned(), h.field_type.clone(), h.required))
        .collect();
    build_table_with(plan, &cols)
}

/// The steps of one kind: its tables (the top table first, then its parts) at `version`.
pub(crate) fn kind_steps(plans: &[&Plan], version: u32, now: &[Table]) -> Vec<Step> {
    if !has_history(plans) {
        return vec![Step::Create(leak(now.to_vec().into_boxed_slice()))];
    }
    let first: Vec<Table> = plans.iter().map(|p| first_table(p)).collect();
    let mut steps = vec![Step::Create(leak(first.into_boxed_slice()))];
    for v in 2..=version {
        for plan in plans {
            let mut sql: Vec<String> = Vec::new();
            for h in &plan.hist {
                if let Some((old, _)) = h.was.as_ref().filter(|(_, in_version)| *in_version == v) {
                    sql.push(format!(
                        "ALTER TABLE {} RENAME COLUMN {} TO {}",
                        plan.name, old, h.name
                    ));
                }
            }
            for h in plan.hist.iter().filter(|h| h.retired_in == Some(v)) {
                sql.push(format!(
                    "ALTER TABLE {} DROP COLUMN {}",
                    plan.name,
                    name_at(h, v)
                ));
            }
            for h in plan.hist.iter().filter(|h| h.since == v) {
                sql.push(add_column(plan, h, v));
            }
            steps.extend(sql.into_iter().map(|s| Step::Sql(leak(s.into_boxed_str()))));
        }
    }
    steps
}

/// `ALTER TABLE .. ADD COLUMN`: the column as it is defined in a table, and for a required column the default the rows that exist get.
fn add_column(plan: &Plan, h: &Hist, v: u32) -> String {
    let name: &'static str = leak(name_at(h, v).to_owned().into_boxed_str());
    let col = if h.required {
        Col::req(name, logical(&h.field_type))
    } else {
        Col::opt(name, logical(&h.field_type))
    };
    let default = match (&h.default, h.required) {
        (Some(d), true) => format!(" DEFAULT {d}"),
        _ => String::new(),
    };
    format!(
        "ALTER TABLE {} ADD COLUMN {}{default}",
        plan.name,
        col.def()
    )
}

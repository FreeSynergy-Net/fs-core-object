//! Building a module's tables and kinds from CHECKED plans: the logical type of a field, the table of a plan, the rules of a part, and the
//! kinds over the built tables. Everything here runs only after every check passed (the tables are made `&'static` by leaking).
//!
//! Pattern: Builder - plans in, tables and `KindData` out.

use fs_core_objects_store::spec::Logical;
use fs_core_objects_store::{Col, Table};
use fs_format_fsp::FieldType;

use crate::kind_data::KindData;
use crate::module_plan::{Plan, Planned, snake};
use crate::module_types::Limits;
use crate::part_rules::{NamesRule, OneOfRule, PartRules};
use crate::parts::PartSpec;

/// The rules of a part as the host holds them.
fn rules_of(part: &fs_format_fsp::PartSource) -> PartRules {
    PartRules {
        unique: part.unique.clone(),
        names: part
            .names
            .iter()
            .map(|n| NamesRule {
                column: n.column.clone(),
                part: n.part.clone(),
                target: n.target.clone(),
            })
            .collect(),
        one_of: part.one_of.as_ref().map(|o| OneOfRule {
            select: o.select.clone(),
            groups: o.groups.clone(),
        }),
    }
}

pub(crate) fn leak<T: ?Sized>(boxed: Box<T>) -> &'static T {
    Box::leak(boxed)
}

/// The logical type of a CHECKED field type (this one leaks the words of an enum).
pub(crate) fn logical(t: &FieldType) -> Logical {
    match t {
        // A `Name` is stored as text; its kebab syntax is checked by the format and the module's words (card 83), not by the column.
        FieldType::Text | FieldType::Name => Logical::Text,
        FieldType::FreeText => Logical::FreeText,
        FieldType::Int => Logical::Int,
        FieldType::Bool => Logical::Bool,
        FieldType::Utc => Logical::Utc,
        FieldType::Local => Logical::Local,
        FieldType::Date => Logical::Date,
        FieldType::Real => Logical::Real,
        FieldType::Iri => Logical::Iri,
        FieldType::Ref => Logical::Ref,
        // Never reached: `check_type` refuses a value object field when the kind is registered (`field-type-not-served`).
        FieldType::Object(_) => Logical::Text,
        FieldType::Enum(words) => {
            let words: Vec<&'static str> = words
                .iter()
                .map(|w| leak(w.clone().into_boxed_str()))
                .collect();
            Logical::Enum(leak(words.into_boxed_slice()))
        }
    }
}

/// The table of a plan, made `&'static` (call only after every check passed).
fn build_table(plan: &Plan) -> Table {
    build_table_with(plan, &plan.fields)
}

/// The table of a plan with the given columns (the live ones now, or those of an earlier version).
pub(crate) fn build_table_with(plan: &Plan, fields: &[(String, FieldType, bool)]) -> Table {
    let mut cols = vec![
        Col::req("id", Logical::Ref),
        Col::req("object", Logical::Ref),
    ];
    if plan.own.contains(&"rank") {
        cols.push(Col::req("position", Logical::Int));
        // The order key (host-written text, binary order): the part number in `position` never moves, a reorder writes only this.
        cols.push(Col::req("rank", Logical::Text));
    }
    for (name, field_type, required) in fields {
        let name: &'static str = leak(name.clone().into_boxed_str());
        let logical = logical(field_type);
        cols.push(if *required {
            Col::req(name, logical)
        } else {
            Col::opt(name, logical)
        });
    }
    let constraints: Vec<&'static str> = vec![
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ];
    let mut indexes: Vec<&'static str> = Vec::new();
    if plan.own.contains(&"rank") {
        let sql = format!(
            "CREATE UNIQUE INDEX {0}_rank_unique ON {0} (object, rank)",
            plan.name
        );
        indexes.push(leak(sql.into_boxed_str()));
    }
    if plan.owner_slot {
        let column = crate::module_sheet_keys::OWNER_COLUMN;
        let sql = format!(
            "CREATE UNIQUE INDEX {0}_owner_unique ON {0} ({column})",
            plan.name
        );
        indexes.push(leak(sql.into_boxed_str()));
    }
    for column in &plan.unique {
        let owner = crate::module_sheet_keys::OWNER_COLUMN;
        let over = if plan.owner_scoped {
            format!("{owner}, {column}")
        } else {
            column.clone()
        };
        let sql = format!(
            "CREATE UNIQUE INDEX {0}_{column}_unique ON {0} ({over})",
            plan.name
        );
        indexes.push(leak(sql.into_boxed_str()));
    }
    Table {
        name: leak(plan.name.clone().into_boxed_str()),
        cols: leak(cols.into_boxed_slice()),
        constraints: leak(constraints.into_boxed_slice()),
        indexes: leak(indexes.into_boxed_slice()),
    }
}

/// Builds (leaks) the tables of CHECKED plans and the kinds over them. The tables of each kind (top table and parts) are one step: a
/// kind added later appends a step, and the full sheet read again at the next start gives the same steps in the same order.
pub(crate) fn build_module(
    plans: &[Planned<'_>],
    limits: &Limits,
) -> (
    Vec<Vec<Table>>,
    Vec<Vec<fs_core_objects_store::Step>>,
    Vec<KindData>,
) {
    let mut tables: Vec<Vec<Table>> = Vec::new();
    let mut steps: Vec<Vec<fs_core_objects_store::Step>> = Vec::new();
    let mut data: Vec<KindData> = Vec::new();
    for (kind, top, part_plans) in plans {
        let table = leak(Box::new(build_table(top)));
        let mut group: Vec<Table> = vec![*table];
        // The title was checked as a text field of the kind.
        let title = snake(&kind.title, limits.max_name).unwrap_or_default();
        let mut d = KindData::new(&kind.kind, table, &title).version(kind.version);
        d.in_timeline = kind.in_timeline;
        d.read_only.clone_from(&kind.read_only);
        d.word_written.clone_from(&kind.word_written);
        d.on_gone_clear
            .extend(kind.on_gone.iter().map(|(name, _)| name.clone()));
        // The parent's sight is judged below, once every kind of the sheet is built.
        d.follows = kind.follows.as_ref().map(|field| crate::follows::Follows {
            column: field.replace('-', "_"),
            parent: kind
                .refs
                .iter()
                .find(|(f, _)| f == field)
                .map(|(_, target)| target.clone())
                .unwrap_or_default(),
            parent_spec: None,
        });
        if kind.one_per_owner {
            d = d.one_per_owner(crate::module_sheet_keys::OWNER_COLUMN);
        }
        d.unique.clone_from(&top.unique);
        if top.owner_scoped {
            d = d.unique_per_owner(crate::module_sheet_keys::OWNER_COLUMN);
        }
        if let (Some((parent, key, format)), Some(member)) = (&top.member, &kind.member) {
            let mut spec = crate::members::MemberSpec::new(parent, key, format);
            if let Some(space) = &member.name_space {
                spec = spec.with_space(space);
            }
            d = d.members(spec);
        }
        // A computed column was checked against the closed set of words before anything was built.
        d.computed_actor
            .extend(kind.computed.iter().map(|(name, _)| name.clone()));
        for (name, field_type, _) in &top.fields {
            if matches!(field_type, FieldType::Name) {
                d.name_columns.push(crate::host::kebab(name));
            }
        }
        d.sees.clone_from(&kind.sees);
        d.sets.clone_from(&kind.sets);
        d.ai_access = kind.ai_access;
        for (field, target) in &kind.refs {
            d = d.reference(field, target);
        }
        for (part, plan) in part_plans {
            let t = leak(Box::new(build_table(plan)));
            group.push(*t);
            d = d.part(
                PartSpec::new(&part.name, t, part.max)
                    .with_rules(rules_of(part))
                    .native_only(part.native_only),
            );
            for (name, field_type, _) in &plan.fields {
                if matches!(field_type, FieldType::Name) {
                    d.name_columns
                        .push(format!("{}-*-{}", part.name, crate::host::kebab(name)));
                }
            }
            for column in &part.read_only {
                d.read_only.push(format!("{}-*-{column}", part.name));
            }
            for (column, target) in &part.refs {
                d = d.reference(&format!("{}-*-{column}", part.name), target);
            }
        }
        let all: Vec<&Plan> = std::iter::once(top)
            .chain(part_plans.iter().map(|(_, p)| p))
            .collect();
        steps.push(crate::column_history::kind_steps(
            &all,
            kind.version,
            &group,
        ));
        tables.push(group);
        data.push(d);
    }
    mark_parent_sight(&mut data);
    (tables, steps, data)
}

/// A follower takes the sight of its parent kind when the parent is a kind of the same sheet (its `sees` list decides who else sees the
/// follower); a parent outside the sheet is judged as owner-only (narrower, fail closed).
fn mark_parent_sight(data: &mut [KindData]) {
    let parents: Vec<KindData> = data.to_vec();
    for d in data.iter_mut() {
        if let Some(f) = &mut d.follows {
            f.parent_spec = parents
                .iter()
                .find(|p| p.kind == f.parent)
                .map(|p| Box::new(p.clone()));
        }
    }
}

//! A module's kinds from its SHEET: tables built from the field lists at run time, registered with the store as the module's own domain,
//! and the kinds added to the running host. A new module needs no change of the core.
//!
//! Every name that comes from data is checked BEFORE any SQL is built: the module name (its checked snake form is the table prefix), the
//! kind, field and part names (lower snake case within a byte bound, the wire spells `_` as `-`), the field types (a closed set), the
//! counts (as data, [`Limits`]). The tables are made `&'static` (leaked) only after every check passed, and at most [`Limits::max_modules`]
//! times over the life of the host (a build slot is taken before the leak, also for a sheet the store then refuses), so a caller cannot
//! grow the memory by retrying. One registration runs at a time. The call is not a word on the wire.
//!
//! Pattern: Builder (data in, `KindData` and tables out) over the store's registration of a domain.

use fs_objects::spec::Logical;
use fs_objects::{Col, Domain, Step, Table};

use crate::kind_data::KindData;
use crate::module_plan::{Plan, Planned, plan_module, snake};
use crate::module_types::Limits;
use crate::parts::PartSpec;
use crate::{ObjectHost, Refusal};
use fs_core_format_sheet::{FieldType, KindSource};

/// A module the host registered: its table prefix, all its tables and its steps so far (one step per kind, in the order the kinds came).
pub(crate) struct Registered {
    pub(crate) prefix: String,
    pub(crate) tables: Vec<Table>,
    pub(crate) steps: Vec<Step>,
}

pub(crate) fn leak<T: ?Sized>(boxed: Box<T>) -> &'static T {
    Box::leak(boxed)
}

/// The logical type of a CHECKED field type (this one leaks the words of an enum).
fn logical(t: &FieldType) -> Logical {
    match t {
        FieldType::Text => Logical::Text,
        FieldType::FreeText => Logical::FreeText,
        FieldType::Int => Logical::Int,
        FieldType::Bool => Logical::Bool,
        FieldType::Utc => Logical::Utc,
        FieldType::Real => Logical::Real,
        FieldType::Iri => Logical::Iri,
        FieldType::Ref => Logical::Ref,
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
    let mut cols = vec![
        Col::req("id", Logical::Ref),
        Col::req("object", Logical::Ref),
    ];
    if plan.own.contains(&"position") {
        cols.push(Col::req("position", Logical::Int));
    }
    for (name, field_type, required) in &plan.fields {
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
    Table {
        name: leak(plan.name.clone().into_boxed_str()),
        cols: leak(cols.into_boxed_slice()),
        constraints: leak(constraints.into_boxed_slice()),
        indexes: &[],
    }
}

/// Builds (leaks) the tables of CHECKED plans and the kinds over them. The tables of each kind (top table and parts) are one step: a
/// kind added later appends a step, and the full sheet read again at the next start gives the same steps in the same order.
pub(crate) fn build_module(
    plans: &[Planned<'_>],
    limits: &Limits,
) -> (Vec<Vec<Table>>, Vec<KindData>) {
    let mut tables: Vec<Vec<Table>> = Vec::new();
    let mut data: Vec<KindData> = Vec::new();
    for (kind, top, part_plans) in plans {
        let table = leak(Box::new(build_table(top)));
        let mut group: Vec<Table> = vec![*table];
        // The title was checked as a text field of the kind.
        let title = snake(&kind.title, limits.max_name).unwrap_or_default();
        let mut d = KindData::new(&kind.kind, table, &title).version(kind.version);
        d.read_only.clone_from(&kind.read_only);
        d.sees.clone_from(&kind.sees);
        d.sets.clone_from(&kind.sets);
        d.ai_access = kind.ai_access;
        for (field, target) in &kind.refs {
            d = d.reference(field, target);
        }
        for (part, plan) in part_plans {
            let t = leak(Box::new(build_table(plan)));
            group.push(*t);
            d = d.part(PartSpec::new(&part.name, t, part.max));
        }
        tables.push(group);
        data.push(d);
    }
    (tables, data)
}

impl ObjectHost {
    /// The module is new, its kinds and tables are new, every title is a text field of its kind: still nothing built.
    pub(crate) fn check_new(
        &self,
        prefix: &str,
        is_new_module: bool,
        plans: &[Planned<'_>],
        limits: &Limits,
    ) -> Result<(), Refusal> {
        {
            let modules = self
                .modules
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let known = modules.iter().any(|m| m.prefix == prefix);
            if is_new_module && known {
                return Err(Refusal::ModuleExists(prefix.to_owned()));
            }
            if !is_new_module && !known {
                return Err(Refusal::ModuleUnknown(prefix.to_owned()));
            }
        }
        let have = self
            .kinds
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut seen_kinds: Vec<&str> = Vec::new();
        let mut seen_tables: Vec<String> = have
            .iter()
            .flat_map(|k| std::iter::once(k.table.name).chain(k.parts.iter().map(|p| p.table.name)))
            .map(str::to_ascii_lowercase)
            .collect();
        for (kind, top, part_plans) in plans {
            if seen_kinds.contains(&kind.kind.as_str()) || have.iter().any(|h| h.kind == kind.kind)
            {
                return Err(Refusal::KindExists(kind.kind.clone()));
            }
            seen_kinds.push(&kind.kind);
            for name in std::iter::once(&top.name).chain(part_plans.iter().map(|(_, p)| &p.name)) {
                let lower = name.to_ascii_lowercase();
                if seen_tables.contains(&lower) {
                    return Err(Refusal::TableShared(name.clone()));
                }
                seen_tables.push(lower);
            }
            for (field, target) in &kind.refs {
                let in_sheet = plans.iter().any(|(k, _, _)| k.kind == *target);
                if !in_sheet && !have.iter().any(|h| h.kind == *target) {
                    return Err(Refusal::ReferenceTargetUnknown(format!(
                        "{field}->{target}"
                    )));
                }
            }
            let title = snake(&kind.title, limits.max_name)?;
            let text_field = top.fields.iter().any(|(c, t, _)| {
                *c == title && matches!(t, FieldType::Text | FieldType::FreeText | FieldType::Ref)
            });
            if !text_field {
                return Err(Refusal::MissingField(kind.title.clone()));
            }
        }
        Ok(())
    }

    /// Registers the kinds of the module `module` from its sheet: builds their tables from the fields, registers them with the store as
    /// the module's own domain (prefix = the module name in snake form, table names `<prefix>_<kind>[_<part>]`) and adds the kinds to the
    /// running host. Nothing is registered when anything is refused.
    ///
    /// # Errors
    /// [`Refusal::ColumnName`] for a name or a type that is not allowed, [`Refusal::ModuleExists`] for a module that is registered already
    /// or too many modules, [`Refusal::KindExists`], [`Refusal::TableShared`], [`Refusal::Unavailable`] when the store refuses.
    pub async fn register_module(
        &self,
        module: &str,
        kinds: &[KindSource],
        now: i64,
    ) -> Result<(), Refusal> {
        let limits = self.limits;
        let prefix = snake(module, limits.max_name)?;
        if fs_objects::registry::RESERVED.contains(&prefix.as_str())
            || prefix == "fs"
            || prefix.starts_with("fs_")
            || prefix == "objects"
        {
            return Err(Refusal::ColumnName(module.to_owned()));
        }
        // One registration at a time over the whole call; the guard counts the builds.
        let mut builds = self.builds.lock().await;
        // 1. check everything, build nothing
        let plans = plan_module(&prefix, module, kinds, &limits)?;
        self.check_new(&prefix, true, &plans, &limits)?;
        // 2. take a build slot (also used up when the store refuses below), then build (leak)
        if *builds >= limits.max_modules {
            return Err(Refusal::BuildSlotsUsedUp);
        }
        *builds += 1;
        let (groups, data) = build_module(&plans, &limits);
        let tables: Vec<Table> = groups.iter().flatten().copied().collect();
        let steps: Vec<Step> = groups
            .iter()
            .map(|g| Step::Create(leak(g.clone().into_boxed_slice())))
            .collect();
        self.register_built(&prefix, tables, steps, data, now)
            .await?;
        Ok(())
    }

    /// Gives the store the domain of `prefix` (all its tables, all its steps), then adds the kinds to the host and notes the module.
    /// A step that was applied before stays; a new one runs forward.
    pub(crate) async fn register_built(
        &self,
        prefix: &str,
        tables: Vec<Table>,
        steps: Vec<Step>,
        data: Vec<KindData>,
        now: i64,
    ) -> Result<(), Refusal> {
        let domain = Domain::new(
            leak(prefix.to_owned().into_boxed_str()),
            "a module of the object host",
            leak(tables.clone().into_boxed_slice()),
            leak(steps.clone().into_boxed_slice()),
        );
        self.store.register_module_domain(&domain, now).await?;
        for k in data {
            self.register_kind(k)?;
        }
        let mut modules = self
            .modules
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(m) = modules.iter_mut().find(|m| m.prefix == prefix) {
            m.tables = tables;
            m.steps = steps;
        } else {
            modules.push(Registered {
                prefix: prefix.to_owned(),
                tables,
                steps,
            });
        }
        Ok(())
    }

    /// The host setting for the bounds of a module's sheet. Every number is cut to the compiled ceiling ([`Limits::default`]).
    #[must_use]
    pub fn with_limits(mut self, limits: crate::Limits) -> Self {
        let top = crate::Limits::default();
        self.limits = crate::Limits {
            max_modules: limits.max_modules.min(top.max_modules),
            max_tables: limits.max_tables.min(top.max_tables),
            max_fields: limits.max_fields.min(top.max_fields),
            max_name: limits.max_name.min(top.max_name),
            max_retries: limits.max_retries.min(top.max_retries),
            max_page: limits.max_page.min(top.max_page),
        };
        self
    }
}

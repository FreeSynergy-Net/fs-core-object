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

use fs_core_objects_store::{Domain, Step, Table};

use crate::kind_data::KindData;
use crate::module_build::{build_module, leak};
use crate::module_plan::{Planned, plan_module, snake};
use crate::module_types::Limits;
use crate::{ObjectHost, Refusal};
use fs_format_fsp::{FieldType, KindSource};

/// A module the host registered: its table prefix, all its tables and its steps so far (one step per kind, in the order the kinds came).
pub(crate) struct Registered {
    pub(crate) prefix: String,
    pub(crate) tables: Vec<Table>,
    pub(crate) steps: Vec<Step>,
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
        // A kind served without a table owns its name too.
        {
            let served = self
                .served
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((kind, _, _)) = plans
                .iter()
                .find(|(k, _, _)| served.iter().any(|s| s.kind == k.kind))
            {
                return Err(Refusal::KindExists(kind.kind.clone()));
            }
        }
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
            for (field, target) in kind
                .refs
                .iter()
                .chain(kind.parts.iter().flat_map(|p| p.refs.iter()))
            {
                let in_sheet = plans.iter().any(|(k, _, _)| k.kind == *target);
                if !in_sheet
                    && !crate::extends::is_poly_base(target)
                    && !have.iter().any(|h| h.kind == *target)
                {
                    return Err(Refusal::ReferenceTargetUnknown(format!(
                        "{field}->{target}"
                    )));
                }
            }
            let title = snake(&kind.title, limits.max_name)?;
            let text_field = top.fields.iter().any(|(c, t, _)| {
                *c == title
                    && matches!(
                        t,
                        FieldType::Text | FieldType::Name | FieldType::FreeText | FieldType::Ref
                    )
            });
            if !text_field {
                return Err(Refusal::MissingField(kind.title.clone()));
            }
        }
        Ok(())
    }

    /// Registers the kinds of the module `module` from its sheet: builds their tables from the fields, registers them with the store as
    /// the module's own domain (prefix = the module name in snake form, table names `<prefix>_<kind>[_<part>]`) and adds the kinds to the
    /// running host. Nothing is registered when anything is refused. `run_logs` names, per kind that is the header of a run, the spec of its
    /// steps part (`run_step_done`). `absent` is the word policy `absent` of the sheet as (kind, function) pairs (see
    /// [`crate::ABSENT_FUNCTIONS`]): every generic word of such a function answers `word-not-offered` for that kind. Both are required
    /// arguments (pass `&[]` for none), so a caller that loads a sheet cannot drop its policy by choosing another entry point.
    ///
    /// # Errors
    /// [`Refusal::ColumnName`] for a name or a type that is not allowed, [`Refusal::ModuleExists`] for a module that is registered already
    /// or too many modules, [`Refusal::KindExists`], [`Refusal::TableShared`], [`Refusal::Unavailable`] when the store refuses,
    /// `run-log-spec-wrong` and `absent-unknown`.
    pub async fn register_module(
        &self,
        module: &str,
        kinds: &[KindSource],
        run_logs: &[(&str, crate::run_log::RunLogSpec)],
        absent: &[(&str, &str)],
        now: i64,
    ) -> Result<crate::module_key::ModuleKey, Refusal> {
        let limits = self.limits;
        let prefix = snake(module, limits.max_name)?;
        if fs_core_objects_store::registry::RESERVED.contains(&prefix.as_str())
            || prefix == "fs"
            || prefix.starts_with("fs_")
            || prefix == "objects"
        {
            return Err(Refusal::ColumnName(module.to_owned()));
        }
        // One registration at a time over the whole call; the guard counts the builds.
        let mut builds = self.builds.lock().await;
        // A kind with no table is checked and noted aside; only the kinds with a table are planned and built.
        let hosted: Vec<KindSource> = kinds
            .iter()
            .filter(|k| matches!(k.store, fs_format_fsp::Store::Host))
            .cloned()
            .collect();
        let served = crate::served::check(&prefix, kinds, &hosted, self, &limits)?;
        let kinds = &hosted[..];
        if hosted.is_empty() && !served.is_empty() {
            // A sheet of table-less kinds only: nothing to build, the module is noted so its name is taken.
            let mut modules = self
                .modules
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if modules.iter().any(|m| m.prefix == prefix) {
                return Err(Refusal::ModuleExists(prefix));
            }
            // This path builds nothing, so the build counter does not bound it: the registered modules do.
            if modules.len() >= limits.max_modules {
                return Err(Refusal::BuildSlotsUsedUp);
            }
            crate::served::note(self, served)?;
            modules.push(Registered {
                prefix: prefix.clone(),
                tables: Vec::new(),
                steps: Vec::new(),
            });
            drop(modules);
            return Ok(crate::module_key::ModuleKey::new(&prefix));
        }
        // 1. check everything, build nothing
        let resolved = crate::extends::resolve(kinds)?;
        let plans = plan_module(&prefix, module, &resolved, &limits)?;
        self.check_new(&prefix, true, &plans, &limits)?;
        // 2. take a build slot (also used up when the store refuses below), then build (leak)
        if *builds >= limits.max_modules {
            return Err(Refusal::BuildSlotsUsedUp);
        }
        *builds += 1;
        let (groups, kind_steps, mut data) = build_module(&plans, &limits);
        crate::extends::mark_media(&mut data, kinds)?;
        crate::extends::mark_ancestry(&mut data, kinds)?;
        for d in &mut data {
            d.module = Some(prefix.clone());
            if let Some((_, spec)) = run_logs.iter().find(|(k, _)| *k == d.kind) {
                d.run_log = Some(spec.clone());
                // The log of a run is append-only by the host's rule: the sheet needs no key for it (it says `native_only`).
                if let Some(part) = d.parts.iter_mut().find(|p| p.name == spec.part) {
                    part.append_only = true;
                }
            }
            crate::kind_checks::run_log_ok(d)?;
            crate::kind_checks::computed_ok(d)?;
            crate::one_per_owner::check(std::slice::from_ref(d))?;
            crate::members::check(std::slice::from_ref(d))?;
            crate::follows::check(std::slice::from_ref(d))?;
        }
        crate::absent::apply(&mut data, absent)?;
        let tables: Vec<Table> = groups.iter().flatten().copied().collect();
        let steps: Vec<Step> = kind_steps.into_iter().flatten().collect();
        self.register_built(&prefix, tables, steps, data, now)
            .await?;
        crate::served::note(self, served)?;
        Ok(crate::module_key::ModuleKey::new(&prefix))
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
            max_module_creates_per_hour: limits
                .max_module_creates_per_hour
                .min(top.max_module_creates_per_hour),
            max_create_many_rows: limits.max_create_many_rows.min(top.max_create_many_rows),
            max_create_many_bytes: limits.max_create_many_bytes.min(top.max_create_many_bytes),
            max_create_many_per_hour: limits
                .max_create_many_per_hour
                .min(top.max_create_many_per_hour),
            max_unit_writes: limits.max_unit_writes.min(top.max_unit_writes),
            max_key_len: limits.max_key_len.min(top.max_key_len),
            max_page: limits.max_page.min(top.max_page),
            max_part_rows: limits.max_part_rows.min(top.max_part_rows),
            max_nest_nodes: limits.max_nest_nodes.min(top.max_nest_nodes),
        };
        self
    }
}

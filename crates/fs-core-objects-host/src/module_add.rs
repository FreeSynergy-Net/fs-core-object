//! Adding kinds to a module that is registered already: the new kinds' tables become one appended step of the module's domain.
//!
//! The checks and the build are the ones of a first registration ([`ObjectHost::register_module`]); the module must be known, a kind that
//! exists is refused, nothing is changed when anything is refused. A kind added later takes a build slot like a module does, so retrying
//! cannot grow the memory.
//!
//! Only the composition root may call `add_kinds` and `register_module`, and only with the name of the module whose own verified installed sheet it
//! read: the caller can name any module, so a request or another module must never reach it.
//!
//! Pattern: Command - one appended migration step per added kind; the steps already applied never change.

use fs_format_fsp::KindSource;

use crate::module_build::build_module;
use crate::module_plan::{plan_module, snake};
use crate::{ObjectHost, Refusal};

impl ObjectHost {
    /// Adds `kinds` (from a sheet) to the registered module `module`: builds their tables from the fields, appends one step per kind to the
    /// module's domain in the store and adds the kinds to the running host. The tables of the module so far and its applied steps stay as they
    /// are. Read again at the next start, the whole sheet (the earlier kinds first, the added ones after, in the same order) gives the same steps.
    /// `absent` is the word policy `absent` of the added kinds as (kind, function) pairs, as `register_module` takes it (required: pass `&[]`
    /// for none).
    ///
    /// # Errors
    /// [`Refusal::ModuleUnknown`] when the module is not registered, and the refusals of [`ObjectHost::register_module`] for a name or type
    /// that is not allowed ([`Refusal::ColumnName`]), a kind or table that exists ([`Refusal::KindExists`], [`Refusal::TableShared`]),
    /// [`Refusal::BuildSlotsUsedUp`], [`Refusal::Unavailable`] when the store refuses, and the refusals of `extends` ([`Refusal::Extends`]) and `absent-unknown`.
    pub async fn add_kinds(
        &self,
        module: &str,
        kinds: &[KindSource],
        absent: &[(&str, &str)],
        now: i64,
    ) -> Result<(), Refusal> {
        let limits = self.limits;
        let prefix = snake(module, limits.max_name)?;
        // A kind with no table is registered with its module sheet (owner-only and no-AI checked there), never added afterwards.
        if let Some(k) = kinds
            .iter()
            .find(|k| !matches!(k.store, fs_format_fsp::Store::Host))
        {
            return Err(Refusal::ServedKindWrong(k.kind.clone()));
        }
        let mut builds = self.builds.lock().await;
        // `extends` is resolved against the added kinds and the base kinds of the host (not against kinds registered earlier).
        let resolved = crate::extends::resolve(kinds)?;
        let plans = plan_module(&prefix, module, &resolved, &limits)?;
        self.check_new(&prefix, false, &plans, &limits)?;
        if *builds >= limits.max_modules {
            return Err(Refusal::BuildSlotsUsedUp);
        }
        *builds += 1;
        let (groups, kind_steps, mut data) = build_module(&plans, &limits);
        crate::extends::mark_media(&mut data, kinds)?;
        crate::extends::mark_ancestry(&mut data, kinds)?;
        crate::absent::apply(&mut data, absent)?;
        for d in &data {
            crate::kind_checks::run_log_ok(d)?;
            crate::kind_checks::computed_ok(d)?;
            crate::one_per_owner::check(std::slice::from_ref(d))?;
            crate::members::check(std::slice::from_ref(d))?;
            crate::follows::check(std::slice::from_ref(d))?;
        }
        let (mut tables, mut steps) = {
            let modules = self
                .modules
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            modules
                .iter()
                .find(|m| m.prefix == prefix)
                .map(|m| (m.tables.clone(), m.steps.clone()))
                .ok_or_else(|| Refusal::ModuleUnknown(prefix.clone()))?
        };
        for group in &groups {
            tables.extend(group.iter().copied());
        }
        steps.extend(kind_steps.into_iter().flatten());
        self.register_built(&prefix, tables, steps, data, now).await
    }
}

//! `module_create`: a module creates a record of its OWN kind from a machine seat (a package host's push, a workflow run of a person).
//!
//! The key is checked first (`module-key-wrong`, before anything is read). The record belongs to the stamp's PRINCIPAL person, never to the
//! seat: a machine owns nothing, an AI seat is refused, and the log names the module word, the seat and the origin, so it is visible that the
//! person pressed nothing. The `word_written` columns of the kind may be written; every other rule of `create` holds, and the values of those
//! columns are the module word's own computation (a module never passes a caller's parameter that names one). Create only: no update,
//! delete or `module_apply` for a seat. A ceiling per principal and kind bounds a runaway or stolen seat.
//!
//! Pattern: Capability (`ModuleKey`) over the one create path (`create_trusted`).

use std::collections::HashMap;

use fs_core_door_client::WriteGrant;

use crate::module_key::ModuleKey;
use crate::{Created, ObjectHost, Refusal, caller};

/// The window of the ceiling.
const WINDOW_MILLIS: i64 = 3_600_000;

/// How many records each (principal, kind) made in the current window: the start of the window and the count.
pub(crate) type Counts = HashMap<(String, String), (i64, usize)>;

impl ObjectHost {
    /// Creates a record of `kind`, a kind of the module that holds `key`, for the principal of the stamp of `grant`.
    ///
    /// # Errors
    /// `module-key-wrong` (first), `actor-not-a-person` (an AI, a person's own hand or any other seat), `delegated-not-served`,
    /// `module-create-ceiling`, and the refusals of `create` (a read-only column that is not `word_written` stays `field-read-only`).
    pub async fn module_create(
        &self,
        kind: &str,
        key: &ModuleKey,
        given: &[(String, String)],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<Created, Refusal> {
        // Key first: a wrong key learns nothing about the kinds, so an unknown kind answers like a wrong key.
        let spec = self.kind(kind).map_err(|_| Refusal::ModuleKeyWrong)?;
        if spec.module.as_deref() != Some(key.prefix()) {
            return Err(Refusal::ModuleKeyWrong);
        }
        let (owner, via) = caller::module_seat(grant.call())?;
        self.module_create_slots(&owner.id.canonical(), &spec.kind, now, 1, false)?;
        let extra = crate::module_service::extra_of(key, *grant, &via);
        self.create_trusted(kind, given, &owner, now, &spec.word_written, extra)
            .await
    }

    /// Gives back the places `taken` (kind, rows) of a unit that was refused (the single-create count of `principal`).
    pub(crate) fn module_refund_slots(&self, principal: &str, taken: &[(&str, usize)]) {
        let mut counts = self
            .module_creates
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (kind, rows) in taken {
            if let Some(entry) = counts.get_mut(&(principal.to_owned(), (*kind).to_owned())) {
                entry.1 = entry.1.saturating_sub(*rows);
            }
        }
    }

    /// Takes `rows` places of the hourly ceiling of `principal` for `kind`, or refuses.
    pub(crate) fn module_create_slots(
        &self,
        principal: &str,
        kind: &str,
        now: i64,
        rows: usize,
        many: bool,
    ) -> Result<(), Refusal> {
        let (ceiling, kind) = if many {
            (self.limits.max_create_many_per_hour, format!("{kind}#many"))
        } else {
            (self.limits.max_module_creates_per_hour, kind.to_owned())
        };
        let mut counts = self
            .module_creates
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        counts.retain(|_, (start, _)| now.saturating_sub(*start) < WINDOW_MILLIS);
        let entry = counts
            .entry((principal.to_owned(), kind))
            .or_insert((now, 0));
        if now.saturating_sub(entry.0) >= WINDOW_MILLIS {
            *entry = (now, 0);
        }
        if entry.1.saturating_add(rows) > ceiling {
            return Err(Refusal::ModuleCreateCeiling);
        }
        entry.1 += rows;
        Ok(())
    }
}

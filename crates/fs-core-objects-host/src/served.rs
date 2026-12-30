//! A kind with no table of its own (`store = "none"`): the sheet names the host read word that serves it, and nothing else answers.
//!
//! The host builds no table for such a kind and offers no generic records word on it (every generic word answers `word-not-offered`).
//! The one way to read it is [`ObjectHost::served_read`], which dispatches to the closed list of host read words (today `person_feed`),
//! door-verified like every read. The owner only sees the kind and no AI seat reaches it: both are checked when the sheet is registered
//! (a sheet that says otherwise is refused whole), and the read word refuses an AI seat itself.
//!
//! Pattern: Strategy over a closed list of host read words; the sheet only chooses one by its word.

use fs_door_client::Verified;
use fs_format_fsp::{AiAccess, KindSource, Sees, ServedBy, Store};

use crate::module_plan::snake_of_kind;
use crate::{FeedCursor, FeedPage, Limits, ObjectHost, Refusal};

/// One registered kind that is read through a host word.
#[derive(Clone, Debug)]
pub(crate) struct ServedKind {
    /// The module prefix that registered it.
    pub(crate) module: String,
    /// The kind key (`activity`).
    pub(crate) kind: String,
    /// The host read word that answers it.
    pub(crate) by: ServedBy,
}

/// Checks the table-less kinds of a sheet (nothing is changed): a kind name, owner-only sight, no AI access, a kind not known yet.
pub(crate) fn check(
    prefix: &str,
    all: &[KindSource],
    hosted: &[KindSource],
    host: &ObjectHost,
    limits: &Limits,
) -> Result<Vec<ServedKind>, Refusal> {
    let mut out: Vec<ServedKind> = Vec::new();
    for k in all {
        let Store::ServedBy(by) = k.store else {
            continue;
        };
        snake_of_kind(&k.kind, limits.max_name)?;
        if k.sees != Sees::Owner || k.ai_access != AiAccess::No {
            return Err(Refusal::ServedKindWrong(k.kind.clone()));
        }
        let known = host
            .served
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .any(|s| s.kind == k.kind);
        let taken = hosted.iter().any(|h| h.kind == k.kind)
            || out.iter().any(|s| s.kind == k.kind)
            || host
                .kinds
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .any(|h| h.kind == k.kind);
        if known || taken {
            return Err(Refusal::KindExists(k.kind.clone()));
        }
        out.push(ServedKind {
            module: prefix.to_owned(),
            kind: k.kind.clone(),
            by,
        });
    }
    Ok(out)
}

/// Takes the names of the kinds before anything is written. The name is checked once more under the locks (a code kind may have been
/// registered since [`check`] ran: `register_kind` takes no build guard), and a taken name is refused, never doubled.
pub(crate) fn note(host: &ObjectHost, served: Vec<ServedKind>) -> Result<(), Refusal> {
    let kinds = host
        .kinds
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut noted = host
        .served
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(s) = served
        .iter()
        .find(|s| kinds.iter().any(|k| k.kind == s.kind) || noted.iter().any(|n| n.kind == s.kind))
    {
        return Err(Refusal::KindExists(s.kind.clone()));
    }
    noted.extend(served);
    Ok(())
}

/// Registers a mixed sheet all or nothing: the names of its table-less kinds are taken first (under the locks, before anything is written;
/// from then `register_kind` refuses them), then the tables and the code kinds are registered; when that fails the names are given back.
pub(crate) async fn register_all(
    host: &ObjectHost,
    prefix: &str,
    tables: Vec<fs_core_objects_store::Table>,
    steps: Vec<fs_core_objects_store::Step>,
    data: Vec<crate::KindData>,
    served: Vec<ServedKind>,
    now: i64,
) -> Result<(), Refusal> {
    note(host, served.clone())?;
    if let Err(refused) = host.register_built(prefix, tables, steps, data, now).await {
        host.served
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|n| !served.iter().any(|s| s.kind == n.kind));
        return Err(refused);
    }
    Ok(())
}

impl ObjectHost {
    /// Whether `kind` of `module` is a table-less kind read through a host word (the serving layer answers its `list` with
    /// [`ObjectHost::served_read`]).
    #[must_use]
    pub fn is_served(&self, module: &str, kind: &str) -> bool {
        self.served
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .any(|s| s.module == module && s.kind == kind)
    }

    /// Reads the table-less kind `kind` of `module` for the asker: the page of the host word that serves it, `limit` at most (cut to the
    /// page bound; the cursor of the next page comes back), after `after`.
    ///
    /// # Errors
    /// [`Refusal::WordNotOffered`] for a kind that has a table or is unknown (the generic words are not offered, nothing is revealed),
    /// and the refusal of the serving word (an AI seat and a caller that is no person get none).
    pub async fn served_read(
        &self,
        module: &str,
        kind: &str,
        call: &Verified,
        after: Option<&FeedCursor>,
        limit: usize,
    ) -> Result<FeedPage, Refusal> {
        let by = self
            .served
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .find(|s| s.module == module && s.kind == kind)
            .map(|s| s.by)
            .ok_or_else(|| Refusal::WordNotOffered(kind.to_owned()))?;
        match by {
            ServedBy::PersonFeed => self.person_feed(call, after, limit).await,
        }
    }
}

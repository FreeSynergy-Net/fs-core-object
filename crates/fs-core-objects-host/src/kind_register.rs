//! Adding a kind to a running host.
//!
//! Pattern: Registry - the one way a kind enters the served list; its `via` entries of `sees` are resolved against the kinds already served.

use std::sync::{Arc, PoisonError};

use crate::kind_data::KindData;
use crate::{ObjectHost, Refusal};

impl ObjectHost {
    /// Adds a kind to a running host: the kind comes from a module's sheet, with no change to the host. The kind key must be new (a second
    /// description of the same kind is refused, `kind-exists`) and its columns must have a wire spelling. The tables of the kind are
    /// registered with the store by its program, as for the kinds the host started with.
    ///
    /// # Errors
    /// [`Refusal::KindExists`] or [`Refusal::ColumnName`].
    pub fn register_kind(&self, mut kind: KindData) -> Result<(), Refusal> {
        crate::kind_checks::check_kinds(std::slice::from_ref(&kind))?;
        crate::kind_checks::check_part_ceiling(std::slice::from_ref(&kind), &self.limits)?;
        let mut kinds = self.kinds.write().unwrap_or_else(PoisonError::into_inner);
        let serves: Vec<&KindData> = kinds.iter().map(AsRef::as_ref).collect();
        kind.via = crate::sight_rules::resolve(&kind, &serves)?;
        if let Some(parent) = kind
            .follows
            .as_mut()
            .and_then(|f| f.parent_spec.as_deref_mut())
        {
            parent.via = crate::sight_rules::resolve(parent, &serves)?;
        }
        if self
            .served
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|s| s.kind == kind.kind)
        {
            return Err(Refusal::KindExists(kind.kind));
        }
        if kinds.iter().any(|k| k.kind == kind.kind) {
            return Err(Refusal::KindExists(kind.kind));
        }
        crate::kind_checks::check_tables(
            kinds
                .iter()
                .map(AsRef::as_ref)
                .chain(std::iter::once(&kind)),
        )?;
        kinds.push(Arc::new(kind));
        Ok(())
    }
}

//! The live fields of the host: a field of a kind that no write sets and that `get` fills at read time from a registered native source.
//!
//! Pattern: Registry of Ports (one source per (kind, field)); the read path asks AFTER the sight check, in field-name order.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use fs_object::LiveSource;

use crate::{ObjectHost, Refusal};

/// The registered sources, by (kind, field).
#[derive(Default)]
pub(crate) struct LiveFields {
    sources: Mutex<BTreeMap<(String, String), Arc<dyn LiveSource>>>,
}

impl LiveFields {
    /// The sources of `kind` in field-name order.
    pub(crate) fn of_kind(&self, kind: &str) -> Vec<(String, Arc<dyn LiveSource>)> {
        self.sources
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|((k, _), _)| k == kind)
            .map(|((_, field), source)| (field.clone(), Arc::clone(source)))
            .collect()
    }
}

impl ObjectHost {
    /// Registers the native `source` of the live field `field` of `kind`. A live field is shown by `get` after the stored fields and is never
    /// listed, sorted or filtered; a write cannot name it (it is no column).
    ///
    /// # Errors
    /// [`Refusal::UnknownKind`] when the host serves no such kind; [`Refusal::LiveField`] when the kind already has a column or a live
    /// source of that name, or the name is empty.
    pub fn register_live(
        &self,
        kind: &str,
        field: &str,
        source: Arc<dyn LiveSource>,
    ) -> Result<(), Refusal> {
        let spec = self.kind(kind)?;
        if field.is_empty()
            || spec
                .table
                .cols
                .iter()
                .any(|c| c.name.replace('_', "-") == field)
        {
            return Err(Refusal::LiveField(field.to_owned()));
        }
        let mut sources = self
            .live
            .sources
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let key = (spec.kind.clone(), field.to_owned());
        if sources.contains_key(&key) {
            return Err(Refusal::LiveField(field.to_owned()));
        }
        sources.insert(key, source);
        Ok(())
    }
}

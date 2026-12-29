//! One create, built and checked, not written yet (`Prepared`), and the refusal a failed create write answers.
//!
//! Pattern: Prepared unit (the checks of a create and its write are apart, so one transaction can write many creates).

use fs_core_objects_store::log::Kind;
use fs_core_objects_store::{Put, RowWrite, Unit};
use fs_core_value::PersonRef;

use crate::Refusal;
use crate::kind_data::KindData;

/// One create, built and checked, not written yet.
pub(crate) struct Prepared<'a> {
    /// The id of the new object.
    pub(crate) object: fs_core_value::ObjectId,
    pub(crate) name: String,
    pub(crate) kind: &'a str,
    pub(crate) rows: Vec<RowWrite<'a>>,
    pub(crate) changes: Vec<fs_core_objects_store::log::FieldChange>,
    pub(crate) stamp: fs_core_objects_store::Stamp,
    pub(crate) requires: Vec<fs_core_objects_store::Require<'a>>,
    pub(crate) readings: Vec<fs_core_objects_store::Reading<'a>>,
}

impl<'a> Prepared<'a> {
    /// The unit that writes it.
    pub(crate) fn unit(&'a self, actor: &'a PersonRef, now: i64) -> Unit<'a> {
        Unit {
            object: self.object,
            put: Put::Create {
                kind: self.kind,
                name: &self.name,
            },
            activity: Kind::Create,
            actor,
            now,
            rows: self.rows.clone(),
            changes: self.changes.clone(),
            stamp: self.stamp.clone(),
            requires: self.requires.clone(),
            readings: self.readings.clone(),
            removes: Vec::new(),
        }
    }
}

/// The refusal a failed create write answers: a reference is checked inside the write (absent, trashed, another kind and not seen answer the
/// same); a taken one-per-owner column is `taken`.
pub(crate) fn create_refusal(e: fs_core_objects_store::Error, spec: &KindData) -> Refusal {
    match e {
        fs_core_objects_store::Error::Required { field } => Refusal::ReferenceUnseen(field),
        other => crate::unique::taken(crate::one_per_owner::taken(other.into(), spec), spec),
    }
}

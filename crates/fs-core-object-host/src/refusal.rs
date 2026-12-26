//! Why a word of the host gave no result: a stable code, never a sentence.
//!
//! Pattern: Value Object - a closed list of reasons with stable codes.

use fs_objects::{Error, Problem};

/// A refusal of a word. The code is the same for the same reason; the fields name where it failed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refusal {
    /// The host serves no kind of this name.
    UnknownKind,
    /// A field that the kind does not have.
    UnknownField(String),
    /// The stamp acts for another person: not served until the intersection of both rights exists.
    DelegatedNotServed,
    /// The actor is not a person (an AI, a machine, a run): nothing is written or read for it.
    ActorNotPerson,
    /// The record was changed by someone else since the caller saw it (its revision is not the one given).
    Changed,
    /// No such live record of the kind that the caller owns (absent, trashed, another kind and not owned answer the same).
    RecordUnseen,
    /// A column name that has no kebab spelling on the wire (it must be lower-case words of letters and digits joined by `_`).
    ColumnName(String),
    /// The module is registered already, or the host holds the most modules it may.
    ModuleExists(String),
    /// Two kinds (or a kind and one of its parts) write the same table: their rows would mix.
    TableShared(String),
    /// A kind of this name is already served: a second description of it is refused.
    KindExists(String),
    /// A field only the module's own words write.
    ReadOnly(String),
    /// A reference field points at an object that is absent, trashed or not seen by the caller (one answer for all three).
    ReferenceUnseen(String),
    /// A required field nobody said.
    MissingField(String),
    /// The field has a column type the host does not write yet.
    FieldTypeUnsupported(String),
    /// A value that does not fit its column; one problem per field.
    Invalid(Vec<Problem>),
    /// The store cannot do it now.
    Unavailable,
}

impl Refusal {
    /// The stable code.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnknownKind => "kind-unknown",
            Self::UnknownField(_) => "field-unknown",
            Self::DelegatedNotServed => "delegated-not-served",
            Self::ActorNotPerson => "actor-not-a-person",
            Self::Changed => "changed",
            Self::RecordUnseen => "record-unseen",
            Self::ColumnName(_) => "column-name-invalid",
            Self::ModuleExists(_) => "module-exists",
            Self::TableShared(_) => "table-shared",
            Self::KindExists(_) => "kind-exists",
            Self::ReadOnly(_) => "field-read-only",
            Self::ReferenceUnseen(_) => "reference-unseen",
            Self::MissingField(_) => "field-missing",
            Self::FieldTypeUnsupported(_) => "field-type-unsupported",
            Self::Invalid(_) => "value-invalid",
            Self::Unavailable => "store-unavailable",
        }
    }
}

impl From<Error> for Refusal {
    fn from(e: Error) -> Self {
        match e {
            Error::Invalid(problems) => Self::Invalid(problems),
            Error::Changed { .. } => Self::Changed,
            _ => Self::Unavailable,
        }
    }
}

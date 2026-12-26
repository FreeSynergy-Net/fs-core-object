//! The error of the v5 layer.
//!
//! Pattern: Value object (a closed list of causes). The v4 [`crate::Error`] is untouched; a program maps this one to
//! the error of its own trait (`Invalid` carries one `table.column` problem per field, as `fs-kernel-types` defines it).

use fs_core_value::{ObjectId, Revision};

/// One failed check at a field. `reason` is a code, never a sentence. (Moves to `fs-core-code` when it readings the finding type.)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The field the check failed at.
    pub field: String,
    /// The code.
    pub reason: String,
}

/// What can go wrong in the v5 layer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// There is no such object (or it is in the trash where a live one is needed).
    #[error("object not found")]
    NotFound(ObjectId),
    /// A condition of a unit did not hold when it was written (a referenced object is absent, trashed, of another kind or not the
    /// caller's: one answer for all); `field` names the field of the unit that carries it.
    #[error("a condition of the write does not hold at {field}")]
    Required {
        /// The field of the unit whose requirement failed.
        field: String,
    },
    /// A value breaks a rule; one problem per field (`field` is `table.column`, `reason` a code).
    #[error("invalid input: {}", .0.iter().map(|p| format!("{}: {}", p.field, p.reason)).collect::<Vec<_>>().join("; "))]
    Invalid(Vec<Problem>),
    /// Compare-and-set lost: someone wrote before; `current` is what the row says now.
    #[error("changed in the meantime (revision {})", .current.number())]
    Changed {
        /// The revision the row has now.
        current: Revision,
    },
    /// A value the unit relied on (a `Reading`) is not what it read: someone wrote in between; `field` is `table.column`.
    #[error("a held value changed at {field}")]
    Moved {
        /// The `table.column` of the value.
        field: String,
    },
    /// The store or the engine cannot do it now (also: a damaged row, no OS randomness).
    #[error("unavailable: {0}")]
    Unavailable(String),
    /// The steps a program reports differ from the ones the store has applied (reordered, inserted or changed: steps
    /// are only appended).
    #[error("step {step} of {domain} differs from the one applied to this store")]
    StepMismatch {
        /// The domain prefix.
        domain: String,
        /// The number of the step, from 1.
        step: usize,
    },
    /// A store file belongs to one program: a second program domain is refused (the shared `fs_` base does not count).
    #[error("{existing} is registered in this store, {new} cannot join it")]
    SecondDomain {
        /// The domain that is already there.
        existing: String,
        /// The domain that was refused.
        new: String,
    },
    /// The store was written by a newer program: it has more steps of `domain` than this program knows. Nothing was changed.
    #[error("{domain} is at schema version {found} in this store, this program knows {known}")]
    Newer {
        /// The domain prefix.
        domain: String,
        /// The version (number of steps) the store has.
        found: usize,
        /// The version (number of steps) this program knows.
        known: usize,
    },
    /// A schema step or a registration failed; the store is as it was before that step.
    #[error("schema: {0}")]
    Schema(String),
}

/// The result type of the v5 layer.
pub type Result<T> = std::result::Result<T, Error>;

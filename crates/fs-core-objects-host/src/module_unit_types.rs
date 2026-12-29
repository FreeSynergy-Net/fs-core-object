//! The words of a `module_unit`: one write of it (`ModuleWrite`) and what a write has become (`UnitDone`).
//!
//! Pattern: closed command set (the unit's writes and guards are a sum type, nothing a sheet can name).

use fs_core_value::ObjectId;

use crate::Created;

/// One write of a `module_unit`.
#[derive(Debug, Clone)]
pub enum ModuleWrite {
    /// A new record of `kind`.
    Create {
        /// The kind (a kind of the module of the key).
        kind: String,
        /// The fields, as `module_create` takes them.
        fields: Vec<(String, String)>,
    },
    /// A read-guard: the record `id` of `kind` must be live, the principal's (any person's when the kind is shared), and STILL at the revision `expect` the caller read, checked
    /// inside the transaction before anything is written; otherwise the whole unit is refused with `guard-failed`. It writes nothing and has
    /// no entry in the answer.
    Guard {
        /// The kind (a kind of the module of the key).
        kind: String,
        /// The record the caller decided on.
        id: ObjectId,
        /// The revision the caller read.
        expect: u64,
    },
    /// A membership guard: the principal must be an effective member of the group `group` of the group kind `kind` (a person edge of the
    /// group or of a live group it gains the people of through nests), checked inside the transaction: a racing removal of the edge, of a
    /// nest link on the way or a trash of a group on it refuses the whole unit with `guard-failed`. The guarded person is always the
    /// principal of the stamp (an AI seat never reaches a unit). It writes nothing.
    GuardMember {
        /// The group kind.
        kind: String,
        /// The group.
        group: ObjectId,
    },
    /// A change of the record `id` of `kind` under the revision `expect` the caller saw.
    Update {
        /// The kind (a kind of the module of the key).
        kind: String,
        /// The record.
        id: ObjectId,
        /// The revision the caller saw (no retry).
        expect: u64,
        /// The fields, as `module_update` takes them.
        fields: Vec<(String, String)>,
    },
}

impl ModuleWrite {
    pub(crate) fn kind(&self) -> &str {
        match self {
            Self::Create { kind, .. }
            | Self::Update { kind, .. }
            | Self::Guard { kind, .. }
            | Self::GuardMember { kind, .. } => kind,
        }
    }
}

/// What one write of a unit has become: the record and its new revision.
pub type UnitDone = Created;

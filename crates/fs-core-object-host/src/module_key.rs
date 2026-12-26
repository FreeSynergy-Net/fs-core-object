//! The key of a module and the word that uses it: `module_apply` writes the read-only columns a kind LISTS as written by its module's own word
//! (`word_written`), and nothing else that a generic word refuses.
//!
//! [`ModuleKey`] is returned by `ObjectHost::register_module` to the one composition root that registered the module (a second registration
//! of a prefix is `module-exists`, so a prefix has ONE key). It has no public constructor, no `Clone`, no `Default` and no serde, and its
//! `Debug` shows the prefix only. A key of another module is refused before any record is read (`module-key-wrong`).
//!
//! Pattern: Capability (an unforgeable value) over the one batch writer `apply_inner`.

use std::fmt;

use fs_core_door_client::WriteGrant;
use fs_core_value::ObjectId;

use crate::item_batch_ops::{Apply, ItemOp};
use crate::{ObjectHost, Refusal};

/// The right of one module to write the columns its kinds list as `word_written`.
pub struct ModuleKey {
    prefix: String,
}

impl ModuleKey {
    pub(crate) fn new(prefix: &str) -> Self {
        Self {
            prefix: prefix.to_owned(),
        }
    }

    /// The prefix of the module this key belongs to.
    #[must_use]
    pub fn prefix(&self) -> &str {
        &self.prefix
    }
}

impl fmt::Debug for ModuleKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ModuleKey({})", self.prefix)
    }
}

impl ObjectHost {
    /// `items_apply_with` for the word of the module that owns `kind`: besides what the generic word writes, the names the kind lists in
    /// `word_written` may be written (a record field, or a part column `<part>-*-<column>`). Every other rule of the generic word holds:
    /// the person of the grant and the owner, the type and bound checks of every value, and the caller's revision with no retry when
    /// `own` is given. The log of the unit names the module (`module-word`).
    ///
    /// # Errors
    /// `module-key-wrong` (checked before anything is read) and those of [`ObjectHost::items_apply_with`].
    #[allow(clippy::too_many_arguments)]
    pub async fn module_apply(
        &self,
        kind: &str,
        container: ObjectId,
        key: &ModuleKey,
        expect: Option<u64>,
        own: &[(String, String)],
        ops: &[ItemOp],
        grant: &WriteGrant<'_>,
        now: i64,
    ) -> Result<(), Refusal> {
        let spec = self.kind(kind)?;
        if spec.module.as_deref() != Some(key.prefix()) {
            return Err(Refusal::ModuleKeyWrong);
        }
        let how = Apply {
            expect,
            own,
            trusted: &spec.word_written,
            by: Some(key.prefix()),
            stamp: crate::caller::stamp_of(grant.call()),
        };
        self.apply_inner(kind, container, &how, ops, grant, now)
            .await
    }
}

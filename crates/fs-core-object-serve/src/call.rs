//! What the host reads of a call: the actor and the right to write, taken from the door client's `Verified` and from nowhere else.

use fs_core_contract::Acting;
use fs_core_door_client::Verified;
use fs_core_value::{PartyKind, PersonRef, Reference};

/// The proof that a write may pass now: only a [`Call`] makes one, and a write word asks for it.
pub(crate) struct Grant(pub(crate) ());

/// A verified call. The only implementation outside tests is `Verified`; nothing else can stand in for the door.
pub(crate) trait Call {
    /// The reference of the actor, as the stamp says.
    fn actor(&self) -> &Reference;
    /// In which way the actor acts.
    fn acting(&self) -> Acting;
    /// Whether the stamp acts for another person (a delegated stamp); such a stamp is not served until the intersection of both rights exists.
    fn delegated(&self) -> bool;
    /// The grant to write, while the door client is fresh enough to allow a write.
    fn write(&self) -> Option<Grant>;

    /// The person the actor is, when it acts as a person; any other way of acting is not a person (no guess: an AI stays an AI).
    fn person(&self) -> Option<PersonRef> {
        matches!(self.acting(), Acting::Person).then(|| PersonRef {
            id: self.actor().clone(),
            kind: PartyKind::Person,
            frozen_copy: None,
        })
    }
}

impl Call for Verified {
    fn actor(&self) -> &Reference {
        self.stamp().caller()
    }

    fn acting(&self) -> Acting {
        self.stamp().acting()
    }

    fn delegated(&self) -> bool {
        self.stamp().delegated().is_some()
    }

    fn write(&self) -> Option<Grant> {
        Verified::write(self).ok().map(|_grant| Grant(()))
    }
}

//! The person behind a verified call: the one thing the host takes from a door stamp, and nothing from anywhere else.
//!
//! Pattern: Adapter - a verified call becomes the one person the host acts for.

use fs_core_contract::Acting;
use fs_core_door_client::Verified;
use fs_core_value::{PartyKind, PersonRef};

use crate::Refusal;

/// The person the call acts as, for EVERY word that changes rights or destroys (delete, restore, purge, the group and member words, the
/// layer writes): a person only. A delegated stamp is refused (until the intersection of both rights exists), and so is every way of
/// acting but a person, a RUN included (no guess: an AI stays an AI, a workflow step never trashes or shares).
pub(crate) fn person(call: &Verified) -> Result<PersonRef, Refusal> {
    let stamp = call.stamp();
    if stamp.delegated().is_some() {
        return Err(Refusal::DelegatedNotServed);
    }
    if !matches!(stamp.acting(), Acting::Person) {
        return Err(Refusal::ActorNotPerson);
    }
    Ok(PersonRef {
        id: stamp.caller().clone(),
        kind: PartyKind::Person,
        frozen_copy: None,
    })
}

/// The person a DATA word acts as (create, update, the item words, the reads): a person as themselves, or a RUN as its principal person
/// when the chain started with a person (`origin_acting == Person`). A run that an AI or a machine started stays refused, the
/// principal being the one who is accountable, not the one who acted.
pub(crate) fn person_or_run(call: &Verified) -> Result<PersonRef, Refusal> {
    let stamp = call.stamp();
    if stamp.acting() == Acting::Run && stamp.delegated().is_none() {
        if stamp.origin_acting() != Acting::Person {
            return Err(Refusal::ActorNotPerson);
        }
        return Ok(PersonRef {
            id: stamp.principal().clone(),
            kind: PartyKind::Person,
            frozen_copy: None,
        });
    }
    person(call)
}

/// The stamp a data word writes with: for a RUN the log names the run (its caller as the way; the principal is the actor), for a person's
/// own hand nothing is added, so an audit tells a workflow step from the person.
pub(crate) fn stamp_of(call: &Verified) -> fs_objects::Stamp {
    let stamp = call.stamp();
    let mut out = fs_objects::Stamp::default();
    if stamp.acting() == Acting::Run {
        out.context = Some(format!("run:{}", stamp.caller().canonical()));
    }
    out
}

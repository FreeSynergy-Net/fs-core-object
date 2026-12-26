//! The person behind a verified call: the one thing the host takes from a door stamp, and nothing from anywhere else.
//!
//! Pattern: Adapter - a verified call becomes the one person the host acts for.

use fs_core_contract::Acting;
use fs_core_door_client::Verified;
use fs_core_value::{PartyKind, PersonRef};

use crate::Refusal;

/// The person the call acts as. A delegated stamp is refused (until the intersection of both rights exists), and so is every way of
/// acting but a person (no guess: an AI stays an AI).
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

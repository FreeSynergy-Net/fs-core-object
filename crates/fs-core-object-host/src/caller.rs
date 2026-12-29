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
    person_of(call.stamp())
}

/// The decision of [`person`] on a bare stamp, as [`seat_of`] is for a seat: the host does not rely on the door client alone to keep the
/// origin of a call that is not a run equal to its acting (a stamp of a person whose origin is an AI is refused here too).
pub(crate) fn person_of(stamp: &fs_core_contract::Stamp) -> Result<PersonRef, Refusal> {
    if stamp.delegated().is_some() {
        return Err(Refusal::DelegatedNotServed);
    }
    if !matches!(stamp.acting(), Acting::Person) || stamp.origin_acting() != Acting::Person {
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
    // An AI is named in the log, so an audit tells its writes from the person's and from a person's run: the seat as `ai:<seat>`, a run that an
    // AI started as `ai:<the seat that started the chain> run:<the run>` (a run's caller is the run, never the AI).
    if stamp.acting() == Acting::Ai {
        out.context = Some(format!("ai:{}", stamp.caller().canonical()));
    } else if stamp.origin_acting() == Acting::Ai {
        let seat = stamp
            .origin_seat()
            .map_or_else(|| "unknown".to_owned(), ToString::to_string);
        out.context = Some(format!("ai:{seat} run:{}", stamp.caller().canonical()));
    }
    out
}

/// The principal person a module's create writes for, and the way it came: only a machine seat whose chain started with a machine or a
/// person, or a run that a person started; an AI (as the seat or as the origin) and a delegated stamp are refused. The owner is the
/// stamp's principal (the door never mints a stamp whose principal is not a person); the seat and the origin go to the log.
pub(crate) fn module_seat(call: &Verified) -> Result<(PersonRef, String), Refusal> {
    seat_of(call.stamp())
}

/// The decision of [`module_seat`] on a stamp. The host does not rely on the door alone for the owner: the principal of a seat that is not a
/// person is never the seat itself (`principal-not-person`; a reference carries no kind, so this is the one thing the host can read).
pub(crate) fn seat_of(stamp: &fs_core_contract::Stamp) -> Result<(PersonRef, String), Refusal> {
    if stamp.delegated().is_some() {
        return Err(Refusal::DelegatedNotServed);
    }
    let (acting, origin) = (stamp.acting(), stamp.origin_acting());
    let fits = match acting {
        Acting::Machine => matches!(origin, Acting::Machine | Acting::Person),
        Acting::Run => origin == Acting::Person,
        _ => false,
    };
    if !fits {
        return Err(Refusal::ActorNotPerson);
    }
    if stamp.principal() == stamp.caller() {
        return Err(Refusal::PrincipalNotPerson);
    }
    let owner = PersonRef {
        id: stamp.principal().clone(),
        kind: PartyKind::Person,
        frozen_copy: None,
    };
    let via = format!(
        "seat:{} acting:{acting:?} origin:{origin:?}",
        stamp.caller().canonical()
    );
    Ok((owner, via))
}

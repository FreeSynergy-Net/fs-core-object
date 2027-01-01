//! The doors of the rig: a REAL door client, a signed stamp and the `Verified` it makes (a person, a bot, a run). Test and rig use only: the key is fixed.
//!
//! Pattern: Fixture (a fixed signing key and a real door client for the rows; nothing here belongs in a running host).

use std::sync::Arc;
use std::time::Duration;

use ed25519_dalek::{Signer, SigningKey};
use fs_connection_local::{ConnectionFacts, Signed};
use fs_connection_local_contract::canonical::{DOMAIN_TAG, encode};
use fs_connection_local_contract::names::HostName;
use fs_connection_local_contract::{Acting, ConnectionId, Stamp, StampParts};
use fs_core_os::{PeerFacts, ProcessStart, UserId};
use fs_core_time::{BootId, Ticks, TicksSource};
use fs_core_value::{CheckedName, Reference};
use fs_door_client::{DoorClient, EPOCH_DOMAIN_TAG, SignedEpoch, Verified, epoch_bytes};

struct Clock;

impl TicksSource for Clock {
    fn read(&self) -> Option<(BootId, Ticks)> {
        Some((BootId::parse("boot-1").ok()?, ms(200_000)))
    }
}

fn ms(millis: u64) -> Ticks {
    Ticks::since_boot(Duration::from_millis(millis))
}

fn peer() -> PeerFacts {
    PeerFacts {
        user: UserId::from_unix_uid(1000),
        pid: 42,
        started: ProcessStart::from_raw(5),
    }
}

/// As [`run_call`], with the caller given: the run's own reference (a run is the caller of its own stamp).
#[must_use]
pub fn run_call_as(caller: Reference, origin: Acting, principal: u8) -> Verified {
    let mut p = parts(caller);
    p.acting = Acting::Run;
    p.origin_acting = origin;
    p.principal = person(principal);
    verified_with(p, true)
}

/// THE TEST KEY: a fixed, published signing key `[7; 32]`. It exists for the rows of this kit ONLY. No door outside a test may ever accept it: a
/// door built from the production key set refuses a stamp that this key signed (row `tests/key_test_only.rs`).
fn key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

/// # Panics
/// For a number above 9 the text may not be a valid reference: use the numbers 1 to 9.
#[must_use]
pub fn person(n: u8) -> Reference {
    Reference::parse(&format!("urn:uuid:01927f00-0000-7000-8000-0000000000a{n}")).unwrap()
}

fn parts(caller: Reference) -> StampParts {
    StampParts {
        principal: caller.clone(),
        caller,
        acting: Acting::Person,
        origin_acting: Acting::Person,
        origin_seat: None,
        seat: None,
        delegated: None,
        audience: HostName::parse("host-x").unwrap(),
        home: None,
        peer: peer(),
        connection: ConnectionId::from_bytes([9; 16]),
        boot: BootId::parse("boot-1").unwrap(),
        issued: ms(100_000),
        expiry: ms(400_000),
        rights_epoch: 3,
        nonce: vec![1; 16],
        protected: Vec::new(),
        word: None,
        program: None,
    }
}

fn signed(p: StampParts) -> Signed {
    let bytes = encode(&Stamp::from_parts(p)).unwrap();
    let mut message = DOMAIN_TAG.as_bytes().to_vec();
    message.extend_from_slice(&bytes);
    Signed {
        bytes,
        signature: key().sign(&message).to_bytes(),
    }
}

/// The door client of the tests, with a fresh epoch event heard (so writes are open), and the stamp it verifies.
fn verified_with(p: StampParts, writes_open: bool) -> Verified {
    let door = DoorClient::new(key().verifying_key(), "host-x", Arc::new(Clock));
    if writes_open {
        let bytes = epoch_bytes(&BootId::parse("boot-1").unwrap(), 3, ms(190_000)).unwrap();
        let mut message = EPOCH_DOMAIN_TAG.as_bytes().to_vec();
        message.extend_from_slice(&bytes);
        door.hear_epoch(&SignedEpoch {
            bytes,
            signature: key().sign(&message).to_bytes(),
        })
        .unwrap();
    }
    let facts = ConnectionFacts {
        connection: ConnectionId::from_bytes([9; 16]),
        peer: peer(),
    };
    door.verify(&facts, Some(&signed(p))).unwrap()
}

/// A verified call of person `n` acting as `acting`, delegated for `for_person` when given, with writes open or stopped.
#[must_use]
pub fn call(n: u8, acting: Acting, for_person: Option<u8>, writes_open: bool) -> Verified {
    let mut p = parts(person(n));
    p.acting = acting;
    p.origin_acting = if acting == Acting::Run {
        Acting::Person
    } else {
        acting
    };
    p.delegated = for_person.map(person);
    // The door sets the principal from its own records: the caller alone, or the person the stamp acts for.
    if let Some(n) = for_person {
        p.principal = person(n);
    } else if acting != Acting::Person {
        // An AI, a machine or a run is never its own principal: a person (another one than the caller) is accountable for it.
        p.principal = person(if n == 8 { 9 } else { 8 });
    }
    verified_with(p, writes_open)
}

/// The usual call: person `n` acting as a person with writes open.
#[must_use]
pub fn me(n: u8) -> Verified {
    call(n, Acting::Person, None, true)
}

/// A verified call of exactly this caller acting as a person, writes open.
#[must_use]
pub fn call_as(caller: Reference) -> Verified {
    verified_with(parts(caller), true)
}

/// A verified call of a RUN started by `origin` (the kind of actor that started the chain), accountable to person `principal`, caller
/// person `n`; writes open.
#[must_use]
pub fn run_call(n: u8, origin: Acting, principal: u8) -> Verified {
    let mut p = parts(person(n));
    p.acting = Acting::Run;
    p.origin_acting = origin;
    p.principal = person(principal);
    verified_with(p, true)
}

/// A bot's call: the AI `n` acting for the person `for_person` (the door sets that person as the principal), writes open.
#[must_use]
pub fn bot(n: u8, for_person: u8) -> Verified {
    call(n, Acting::Ai, Some(for_person), true)
}

/// An AI seat of person `n`, writes open. The stamp holds `Acting::Ai`, caller `n`, and as principal another person (person 8, or 9 when `n` is 8; the kit sets it, no person is delegated). Needs no contract type of the caller.
#[must_use]
pub fn ai_call(n: u8) -> Verified {
    call(n, Acting::Ai, None, true)
}

/// A machine of person `n`, writes open. The stamp holds `Acting::Machine`, caller `n`, and as principal another person (person 8, or 9 when `n` is 8; the kit sets it, no person is delegated). Needs no contract type of the caller.
#[must_use]
pub fn machine_call(n: u8) -> Verified {
    call(n, Acting::Machine, None, true)
}

/// The connection facts and the stamp of person `n` signed with the TEST KEY, for a row that checks a door REFUSES it: the door of that
/// row holds another verifying key.
///
/// # Panics
/// For a person number above 9 (the reference text would not be valid).
#[must_use]
pub fn stamp_signed_with_the_test_key(n: u8) -> (ConnectionFacts, Signed) {
    let facts = ConnectionFacts {
        connection: ConnectionId::from_bytes([9; 16]),
        peer: peer(),
    };
    (facts, signed(parts(person(n))))
}

/// The verifying key of the TEST KEY (the key a door of the rows trusts, never a production door).
#[must_use]
pub fn test_verifying_key() -> ed25519_dalek::VerifyingKey {
    key().verifying_key()
}

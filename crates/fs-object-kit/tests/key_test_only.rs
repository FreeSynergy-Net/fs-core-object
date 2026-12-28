//! The signing key of this kit is a published TEST KEY: a door that holds another verifying key refuses a stamp signed with it.

use std::sync::Arc;
use std::time::Duration;

use ed25519_dalek::SigningKey;
use fs_core_door_client::DoorClient;
use fs_core_time::{BootId, Ticks, TicksSource};
use fs_object_kit::{stamp_signed_with_the_test_key, test_verifying_key};

struct Clock;

impl TicksSource for Clock {
    fn read(&self) -> Option<(BootId, Ticks)> {
        Some((
            BootId::parse("boot-1").ok()?,
            Ticks::since_boot(Duration::from_millis(200_000)),
        ))
    }
}

#[test]
fn a_door_with_another_key_refuses_a_stamp_signed_with_the_test_key() {
    let (facts, signed) = stamp_signed_with_the_test_key(1);
    // The door of the production key set: a key that is not the test key.
    let production = SigningKey::from_bytes(&[42; 32]).verifying_key();
    assert_ne!(production.to_bytes(), test_verifying_key().to_bytes());
    let door = DoorClient::new(production, "host-x", Arc::new(Clock));
    assert!(door.verify(&facts, Some(&signed)).is_err());
}

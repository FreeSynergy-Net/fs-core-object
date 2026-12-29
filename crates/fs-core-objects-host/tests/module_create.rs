//! `module_create`: a module creates records of its own kind from a machine seat; the principal person owns them.

#![allow(clippy::many_single_char_names)]

mod items_fixture;
mod support;

use fs_connection_local_contract::Acting;
use fs_core_objects_host::{KindData, ModuleKey, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{FieldData, FieldType, KindSource};
use items_fixture::{T0, document, given};
use support::{As, call, me, run_call};

fn notes() -> KindSource {
    let mut k = document(10);
    k.fields
        .push(FieldData::optional("sequence", FieldType::Int));
    k.fields.push(FieldData::optional("locked", FieldType::Int));
    k.read_only = vec!["sequence".into(), "locked".into()];
    k.word_written = vec!["sequence".into()];
    k
}

async fn setup(per_hour: usize) -> (ObjectHost, ModuleKey) {
    let mut limits = fs_core_objects_host::Limits::default();
    limits.max_module_creates_per_hour = per_hour;
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
    .with_limits(limits);
    let key = h
        .register_module("writing", &[notes()], &[], &[], 0)
        .await
        .unwrap();
    (h, key)
}

async fn count_for(h: &ObjectHost, who: u8) -> usize {
    h.list_as("Document", who, None, 50)
        .await
        .unwrap()
        .records
        .len()
}

#[tokio::test]
async fn a_machine_seat_creates_for_its_principal_and_writes_the_listed_column_only() {
    let (h, key) = setup(100).await;
    // Seat: machine 3, started by a machine; the principal (the person accountable) is person 8 (the support fixture's default).
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    let row = given(&[("title", "pushed"), ("sequence", "4")]);
    h.module_create("Document", &key, &row, &g, T0)
        .await
        .unwrap();
    assert_eq!(count_for(&h, 8).await, 1);
    assert_eq!(count_for(&h, 3).await, 0);
    // A person's own create of the same column is refused; the unlisted read-only column is refused for the module too.
    let mine = me(1);
    let refused = h
        .create("Document", &row, &mine.write().unwrap(), T0 + 1)
        .await;
    assert_eq!(refused.unwrap_err().code(), "field-read-only");
    let locked = given(&[("title", "x"), ("locked", "1")]);
    let r = h.module_create("Document", &key, &locked, &g, T0 + 2).await;
    assert_eq!(r.unwrap_err().code(), "field-read-only");
}

#[tokio::test]
async fn the_key_is_checked_first_and_only_a_machine_or_a_person_origin_run_may_create() {
    let (h, key) = setup(100).await;
    let other = h
        .register_module("other", &[one_other()], &[], &[], 0)
        .await
        .unwrap();
    let row = given(&[("title", "x")]);
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    // A wrong key is refused before the seat is looked at: even an AI seat learns only `module-key-wrong`.
    let ai = call(3, Acting::Ai, None, true);
    for g in [&g, &ai.write().unwrap()] {
        let r = h.module_create("Document", &other, &row, g, T0).await;
        assert_eq!(r.unwrap_err().code(), "module-key-wrong");
    }
    // A kind that does not exist answers like a wrong key: the key is judged before the kind is told.
    let r = h.module_create("NoSuchKind", &other, &row, &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "module-key-wrong");
    // The right key: an AI seat, a person's own hand and a delegation are refused, a run of person origin is accepted.
    for refused in [
        (&ai, "actor-not-a-person"),
        (&call(3, Acting::Ai, Some(1), true), "delegated-not-served"),
    ] {
        let r = h
            .module_create("Document", &key, &row, &refused.0.write().unwrap(), T0)
            .await;
        assert_eq!(r.unwrap_err().code(), refused.1);
    }
    let own = me(1);
    let r = h
        .module_create("Document", &key, &row, &own.write().unwrap(), T0)
        .await;
    assert_eq!(r.unwrap_err().code(), "actor-not-a-person");
    let run = run_call(3, Acting::Person, 1);
    h.module_create("Document", &key, &row, &run.write().unwrap(), T0 + 1)
        .await
        .unwrap();
    let ai_run = run_call(3, Acting::Ai, 1);
    let r = h
        .module_create("Document", &key, &row, &ai_run.write().unwrap(), T0 + 2)
        .await;
    assert_eq!(r.unwrap_err().code(), "actor-not-a-person");
    assert_eq!(count_for(&h, 1).await, 1);
}

fn one_other() -> KindSource {
    let mut k = document(3);
    k.kind = "Other".into();
    k
}

#[tokio::test]
async fn the_hourly_ceiling_per_principal_stops_a_runaway_seat_and_the_next_hour_opens_again() {
    let (h, key) = setup(2).await;
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    let row = given(&[("title", "x")]);
    for n in 0..2 {
        h.module_create("Document", &key, &row, &g, T0 + n)
            .await
            .unwrap();
    }
    let r = h.module_create("Document", &key, &row, &g, T0 + 5).await;
    assert_eq!(r.unwrap_err().code(), "module-create-ceiling");
    h.module_create("Document", &key, &row, &g, T0 + 3_600_001)
        .await
        .unwrap();
    assert_eq!(count_for(&h, 8).await, 3);
}

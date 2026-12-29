//! `module_update` and `module_create_many`: the service-side writes of a module from a machine seat or a run of a person.

#![allow(clippy::many_single_char_names)]

mod items_fixture;
mod support;

use fs_core_contract::Acting;
use fs_core_object_host::{KindData, Limits, ModuleKey, ObjectHost};
use fs_format_fsp::{FieldData, FieldType, KindSource};
use fs_objects::Store;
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

async fn setup(limits: Limits) -> (ObjectHost, ModuleKey) {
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
async fn a_seat_changes_its_principals_record_in_the_listed_column_only() {
    let (h, key) = setup(Limits::default()).await;
    // The seat (machine 3) works for person 8 (the support fixture's default principal).
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    let made = h
        .module_create("Document", &key, &given(&[("title", "run")]), &g, T0)
        .await
        .unwrap();
    let done = h
        .module_update(
            "Document",
            made.id,
            &key,
            made.revision,
            &given(&[("sequence", "7")]),
            &g,
            T0 + 1,
        )
        .await
        .unwrap();
    // A column that is read-only and not listed is refused by the same code as the generic update; a stale revision changes nothing.
    let locked = h
        .module_update(
            "Document",
            made.id,
            &key,
            done.revision,
            &given(&[("locked", "1")]),
            &g,
            T0 + 2,
        )
        .await;
    assert_eq!(locked.unwrap_err().code(), "field-read-only");
    let stale = h
        .module_update(
            "Document",
            made.id,
            &key,
            made.revision,
            &given(&[("sequence", "8")]),
            &g,
            T0 + 3,
        )
        .await;
    assert_eq!(stale.unwrap_err().code(), "changed");
}

#[tokio::test]
async fn a_record_of_another_principal_an_ai_seat_a_person_and_a_wrong_key_are_refused() {
    let (h, key) = setup(Limits::default()).await;
    let other = h
        .register_module("other", &[one_other()], &[], &[], 0)
        .await
        .unwrap();
    let mine = me(1);
    let made = h
        .create(
            "Document",
            &given(&[("title", "mine")]),
            &mine.write().unwrap(),
            T0,
        )
        .await
        .unwrap();
    let row = given(&[("sequence", "1")]);
    // The seat's principal is person 8: the record of person 1 is not found for it.
    let seat = call(3, Acting::Machine, None, true);
    let r = h
        .module_update(
            "Document",
            made.id,
            &key,
            made.revision,
            &row,
            &seat.write().unwrap(),
            T0 + 1,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
    let ai = call(3, Acting::Ai, None, true);
    let r = h
        .module_update(
            "Document",
            made.id,
            &key,
            made.revision,
            &row,
            &ai.write().unwrap(),
            T0 + 2,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "actor-not-a-person");
    let r = h
        .module_update(
            "Document",
            made.id,
            &key,
            made.revision,
            &row,
            &mine.write().unwrap(),
            T0 + 3,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "actor-not-a-person");
    let r = h
        .module_update(
            "Document",
            made.id,
            &other,
            made.revision,
            &row,
            &seat.write().unwrap(),
            T0 + 4,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "module-key-wrong");
    // A run of a person works like a seat for that person.
    let run = run_call(3, Acting::Person, 1);
    assert!(
        h.module_update(
            "Document",
            made.id,
            &key,
            made.revision,
            &row,
            &run.write().unwrap(),
            T0 + 5,
        )
        .await
        .is_ok()
    );
}

fn one_other() -> KindSource {
    let mut k = document(3);
    k.kind = "Other".into();
    k
}

fn rows(n: usize) -> Vec<Vec<(String, String)>> {
    (0..n)
        .map(|i| given(&[("title", &format!("d{i}")), ("sequence", &i.to_string())]))
        .collect()
}

#[tokio::test]
async fn many_records_are_written_in_one_unit_for_the_principal() {
    let (h, key) = setup(Limits::default()).await;
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    let made = h
        .module_create_many("Document", &key, &rows(40), &g, T0)
        .await
        .unwrap();
    assert_eq!(made.len(), 40);
    assert_eq!(count_for(&h, 8).await, 40);
    assert_eq!(count_for(&h, 3).await, 0);
}

#[tokio::test]
async fn too_many_rows_too_many_bytes_or_no_row_write_nothing() {
    let mut limits = Limits::default();
    limits.max_create_many_rows = 5;
    limits.max_create_many_bytes = 200;
    let (h, key) = setup(limits).await;
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    for bad in [rows(6), rows(0)] {
        let r = h.module_create_many("Document", &key, &bad, &g, T0).await;
        assert_eq!(r.unwrap_err().code(), "create-many-too-big");
    }
    let fat = vec![given(&[("title", &"x".repeat(300))])];
    let r = h.module_create_many("Document", &key, &fat, &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "create-many-too-big");
    assert_eq!(count_for(&h, 8).await, 0);
}

#[tokio::test]
async fn one_refused_row_writes_none_and_an_unlisted_read_only_column_is_refused() {
    let (h, key) = setup(Limits::default()).await;
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    let mut bad = rows(4);
    bad[3] = given(&[("title", "x"), ("locked", "1")]);
    let r = h.module_create_many("Document", &key, &bad, &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "field-read-only");
    assert_eq!(count_for(&h, 8).await, 0);
    let ai = call(3, Acting::Ai, None, true);
    let r = h
        .module_create_many("Document", &key, &rows(2), &ai.write().unwrap(), T0)
        .await;
    assert_eq!(r.unwrap_err().code(), "actor-not-a-person");
}

#[tokio::test]
async fn the_bulk_ceiling_counts_every_row_and_is_apart_from_the_single_create_ceiling() {
    let mut limits = Limits::default();
    limits.max_create_many_per_hour = 10;
    limits.max_module_creates_per_hour = 1;
    let (h, key) = setup(limits).await;
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    h.module_create_many("Document", &key, &rows(6), &g, T0)
        .await
        .unwrap();
    let r = h
        .module_create_many("Document", &key, &rows(6), &g, T0 + 1)
        .await;
    assert_eq!(r.unwrap_err().code(), "module-create-ceiling");
    assert_eq!(count_for(&h, 8).await, 6);
    // The single create has its own count.
    h.module_create("Document", &key, &given(&[("title", "one")]), &g, T0 + 2)
        .await
        .unwrap();
}

//! `module_update` and `module_create_many`: the service-side writes of a module from a machine seat or a run of a person.

#![allow(clippy::many_single_char_names)]

mod items_fixture;
mod run_log_fixture;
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

#[tokio::test]
async fn a_computed_column_is_refused_for_the_seat_update() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let mut k = notes();
    k.fields
        .push(FieldData::optional("creator", FieldType::Ref));
    k.refs = vec![("creator".into(), "Document".into())];
    k.computed = vec![("creator".into(), fs_format_fsp::ComputedWord::Actor)];
    k.word_written = vec!["sequence".into(), "creator".into()];
    let key = h
        .register_module("writing", &[k], &[], &[], 0)
        .await
        .unwrap();
    let mine = me(1);
    let made = h
        .create(
            "Document",
            &given(&[("title", "t")]),
            &mine.write().unwrap(),
            T0,
        )
        .await
        .unwrap();
    let seat = run_call(3, Acting::Person, 1);
    let r = h
        .module_update(
            "Document",
            made.id,
            &key,
            made.revision,
            &given(&[("creator", &made.id.to_string())]),
            &seat.write().unwrap(),
            T0 + 1,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "computed-column-set");
}

#[tokio::test]
async fn a_run_log_kind_is_not_updated_by_a_seat_even_when_its_state_is_word_written() {
    let (h, key) = run_log_fixture::setup(5).await;
    let run = run_log_fixture::begin(&h, &key).await;
    let seat = run_call(4, Acting::Person, 1);
    let r = h
        .module_update(
            "WorkflowRun",
            run,
            &key,
            1,
            &given(&[("state", "running")]),
            &seat.write().unwrap(),
            T0 + 1,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "word-not-offered");
}

/// `Target` and `Pointer`: a pointer names a target, checked INSIDE the write.
fn pointer_module() -> Vec<KindSource> {
    let mut target = document(3);
    target.kind = "Target".into();
    let mut pointer = document(3);
    pointer.kind = "Pointer".into();
    pointer
        .fields
        .push(FieldData::optional("to", FieldType::Ref));
    pointer.refs = vec![("to".into(), "Target".into())];
    vec![target, pointer]
}

#[tokio::test]
async fn a_row_refused_inside_the_transaction_leaves_no_record_of_the_batch() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let key = h
        .register_module("pointing", &pointer_module(), &[], &[], 0)
        .await
        .unwrap();
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    // A target of the principal (person 8) exists; the second row names an id that does not.
    let target = h
        .module_create("Target", &key, &given(&[("title", "t")]), &g, T0)
        .await
        .unwrap();
    let nowhere = fs_objects::new_id(T0 + 5).unwrap();
    let batch = vec![
        given(&[("title", "a"), ("to", &target.id.to_string())]),
        given(&[("title", "b"), ("to", &nowhere.to_string())]),
    ];
    let r = h
        .module_create_many("Pointer", &key, &batch, &g, T0 + 1)
        .await;
    assert_eq!(r.unwrap_err().code(), "reference-unseen");
    let left = h.list_as("Pointer", 8, None, 50).await.unwrap();
    assert!(left.records.is_empty());
    // The same batch with a good second row writes both.
    let ok = vec![
        batch[0].clone(),
        given(&[("title", "c"), ("to", &target.id.to_string())]),
    ];
    h.module_create_many("Pointer", &key, &ok, &g, T0 + 2)
        .await
        .unwrap();
    assert_eq!(
        h.list_as("Pointer", 8, None, 50)
            .await
            .unwrap()
            .records
            .len(),
        2
    );
}

#[tokio::test]
async fn a_bulk_create_of_a_run_log_kind_is_refused_and_writes_nothing() {
    let (h, key) = run_log_fixture::setup(5).await;
    let seat = run_call(4, Acting::Person, 1);
    let rows = vec![given(&[("workflow", "w"), ("state", "done")])];
    let r = h
        .module_create_many("WorkflowRun", &key, &rows, &seat.write().unwrap(), T0)
        .await;
    assert_eq!(r.unwrap_err().code(), "word-not-offered");
    assert!(
        h.list_as("WorkflowRun", 1, None, 10)
            .await
            .unwrap()
            .records
            .is_empty()
    );
}

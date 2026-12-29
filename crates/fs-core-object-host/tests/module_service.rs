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
    k.read_only.push("creator".into());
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

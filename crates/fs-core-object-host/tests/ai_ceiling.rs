//! The AI ceiling `ai_access` of a kind: an AI (the seat, or the origin of a run) reads and writes only inside it, as the person accountable
//! for it, and never reaches a word that destroys.

mod extends_fixture;
mod support;

use extends_fixture::{given, kind};
use fs_core_contract::Acting;
use fs_core_object_host::{KindData, ObjectHost};
use fs_format_fsp::{AiAccess, FieldData, FieldType, WordSet};
use fs_objects::Store;
use support::{call, me, run_call};

const T0: i64 = 1_794_823_200_000;

/// A kind that shares its records and holds a unique `email`: the unique key exists only on a shared kind.
fn finder_kind(name: &str, ceiling: AiAccess) -> fs_format_fsp::KindSource {
    let mut k = ceiling_kind(name, ceiling);
    k.fields.push(FieldData::optional("email", FieldType::Text));
    k.unique = vec!["email".into()];
    k.sees = fs_format_fsp::Sees::Shared;
    k
}

fn ceiling_kind(name: &str, ceiling: AiAccess) -> fs_format_fsp::KindSource {
    let mut k = kind(name, &[], &[]);
    k.sets = vec![WordSet::Records, WordSet::Trash, WordSet::Read];
    k.ai_access = ceiling;
    k
}

async fn host() -> ObjectHost {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let kinds = [
        ceiling_kind("Closed", AiAccess::No),
        ceiling_kind("Looking", AiAccess::Read),
        ceiling_kind("Working", AiAccess::Write),
        finder_kind("Finder", AiAccess::No),
        finder_kind("FinderRead", AiAccess::Read),
    ];
    h.register_module("ceilings", &kinds, &[], &[], T0)
        .await
        .unwrap();
    h
}

/// The AI seat of person 3; the person accountable for it is person 8 (the door's rule for a seat that is no person).
fn ai() -> fs_core_door_client::Verified {
    call(3, Acting::Ai, None, true)
}

async fn principal_record(h: &ObjectHost, kind: &str) -> fs_core_value::ObjectId {
    let owner = me(8);
    h.create(
        kind,
        &given(&[("title", "mine")]),
        &owner.write().unwrap(),
        T0 + 1,
    )
    .await
    .unwrap()
    .id
}

#[tokio::test]
async fn a_kind_without_a_ceiling_answers_an_ai_read_like_a_record_that_is_absent_and_every_write_with_one_refusal()
 {
    let h = host().await;
    let id = principal_record(&h, "Closed").await;
    let ai = ai();
    assert_eq!(
        h.get("Closed", id, &ai).await.unwrap_err().code(),
        "record-unseen"
    );
    assert_eq!(
        h.record_by_name("Closed", "mine", &ai)
            .await
            .unwrap_err()
            .code(),
        "record-unseen"
    );
    assert_eq!(
        h.list("Closed", &ai, None, 10).await.unwrap_err().code(),
        "record-unseen"
    );
    let grant = ai.write().unwrap();
    let made = h
        .create("Closed", &given(&[("title", "x")]), &grant, T0 + 2)
        .await;
    assert_eq!(made.unwrap_err().code(), "actor-not-a-person");
    let changed = h
        .update("Closed", id, 1, &given(&[("title", "y")]), &grant, T0 + 3)
        .await;
    assert_eq!(changed.unwrap_err().code(), "actor-not-a-person");
}

#[tokio::test]
async fn a_read_ceiling_lets_an_ai_read_what_its_principal_sees_and_refuses_every_write() {
    let h = host().await;
    let id = principal_record(&h, "Looking").await;
    let ai = ai();
    assert_eq!(h.get("Looking", id, &ai).await.unwrap().name, "mine");
    assert_eq!(
        h.list("Looking", &ai, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        1
    );
    // Another person's record stays unseen: the ceiling never widens the sight of the principal.
    let other = me(7);
    let foreign = h
        .create(
            "Looking",
            &given(&[("title", "theirs")]),
            &other.write().unwrap(),
            T0 + 2,
        )
        .await
        .unwrap()
        .id;
    assert_eq!(
        h.get("Looking", foreign, &ai).await.unwrap_err().code(),
        "record-unseen"
    );
    let grant = ai.write().unwrap();
    let made = h
        .create("Looking", &given(&[("title", "x")]), &grant, T0 + 3)
        .await;
    assert_eq!(made.unwrap_err().code(), "actor-not-a-person");
    let changed = h
        .update("Looking", id, 1, &given(&[("title", "y")]), &grant, T0 + 4)
        .await;
    assert_eq!(changed.unwrap_err().code(), "actor-not-a-person");
    assert_eq!(h.get("Looking", id, &me(8)).await.unwrap().revision, 1);
}

#[tokio::test]
async fn a_write_ceiling_lets_an_ai_write_as_its_principal_and_the_log_names_the_ai() {
    let h = host().await;
    let ai = ai();
    let made = h
        .create(
            "Working",
            &given(&[("title", "by the ai")]),
            &ai.write().unwrap(),
            T0 + 1,
        )
        .await
        .expect("the ceiling allows the write");
    // The record is the principal's, readable by them and by the AI, not by the AI's own account or a stranger.
    assert_eq!(
        h.get("Working", made.id, &me(8)).await.unwrap().name,
        "by the ai"
    );
    assert_eq!(h.get("Working", made.id, &ai).await.unwrap().revision, 1);
    assert_eq!(
        h.get("Working", made.id, &me(3)).await.unwrap_err().code(),
        "record-unseen"
    );
    let changed = h
        .update(
            "Working",
            made.id,
            1,
            &given(&[("title", "again")]),
            &ai.write().unwrap(),
            T0 + 2,
        )
        .await
        .unwrap();
    assert_eq!(changed.revision, 2);
}

#[tokio::test]
async fn an_ai_never_deletes_restores_or_purges_even_with_a_write_ceiling() {
    let h = host().await;
    let id = principal_record(&h, "Working").await;
    let grant_owner = call(3, Acting::Ai, None, true);
    let grant = grant_owner.write().unwrap();
    assert_eq!(
        h.delete("Working", id, 1, &grant, T0 + 2)
            .await
            .unwrap_err()
            .code(),
        "actor-not-a-person"
    );
    assert!(h.get("Working", id, &me(8)).await.is_ok());
}

#[tokio::test]
async fn a_delegated_ai_is_refused_at_every_ceiling_and_a_person_is_not_held_to_a_ceiling() {
    let h = host().await;
    let delegated = call(3, Acting::Ai, Some(8), true);
    for kind in ["Closed", "Looking", "Working"] {
        let id = principal_record(&h, kind).await;
        assert_eq!(
            h.get(kind, id, &delegated).await.unwrap_err().code(),
            "delegated-not-served",
            "{kind}"
        );
        assert!(h.get(kind, id, &me(8)).await.is_ok(), "{kind}");
    }
}

#[tokio::test]
async fn a_run_that_an_ai_started_is_held_to_the_ceiling_and_a_run_of_a_person_is_not() {
    let h = host().await;
    let (closed, looking) = (
        principal_record(&h, "Closed").await,
        principal_record(&h, "Looking").await,
    );
    let ai_run = run_call(3, Acting::Ai, 8);
    assert_eq!(
        h.get("Closed", closed, &ai_run).await.unwrap_err().code(),
        "record-unseen"
    );
    assert!(h.get("Looking", looking, &ai_run).await.is_ok());
    assert_eq!(
        h.update(
            "Looking",
            looking,
            1,
            &given(&[("title", "z")]),
            &ai_run.write().unwrap(),
            T0 + 2
        )
        .await
        .unwrap_err()
        .code(),
        "actor-not-a-person"
    );
    let person_run = run_call(3, Acting::Person, 8);
    assert!(h.get("Closed", closed, &person_run).await.is_ok());
}

#[tokio::test]
async fn find_unique_answers_a_barred_ai_like_a_value_nobody_holds_and_a_reading_ai_what_its_principal_sees()
 {
    let h = host().await;
    for kind in ["Finder", "FinderRead"] {
        let owner = me(8);
        h.create(
            kind,
            &given(&[("title", "mine"), ("email", "a@b")]),
            &owner.write().unwrap(),
            T0 + 1,
        )
        .await
        .unwrap();
    }
    let ai = ai();
    assert!(
        h.find_unique("Finder", "email", "a@b", &ai)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        h.find_unique("Finder", "email", "x@y", &ai)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        h.find_unique("FinderRead", "email", "a@b", &ai)
            .await
            .unwrap()
            .is_some()
    );
}

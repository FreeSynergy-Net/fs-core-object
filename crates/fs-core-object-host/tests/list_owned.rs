//! `list_owned`: the records the caller OWNS of one kind, whatever the kind shares; a person's own hand only.

mod extends_fixture;
mod support;

use extends_fixture::{given, kind};
use fs_core_contract::Acting;
use fs_core_object_host::{KindData, ObjectHost};
use fs_format_fsp::{AiAccess, Sees, WordSet};
use fs_objects::Store;
use support::{call, me, run_call};

const T0: i64 = 1_794_823_200_000;

async fn host() -> ObjectHost {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let mut shared = kind("Shared", &[], &[]);
    shared.sees = Sees::Shared;
    shared.ai_access = AiAccess::Write;
    let mut own = kind("Own", &[], &[]);
    own.sets = vec![WordSet::Records];
    let mut mute = kind("Mute", &[], &[]);
    mute.sets = vec![];
    h.register_module("owned", &[shared, own, mute], &[], &[], T0)
        .await
        .unwrap();
    h
}

async fn make(h: &ObjectHost, kind: &str, n: u8, title: &str, now: i64) {
    h.create(
        kind,
        &given(&[("title", title)]),
        &me(n).write().unwrap(),
        now,
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn a_shared_kind_lists_every_record_the_caller_sees_but_list_owned_only_their_own() {
    let h = host().await;
    make(&h, "Shared", 1, "a mine", T0 + 1).await;
    make(&h, "Shared", 2, "b theirs", T0 + 2).await;
    make(&h, "Shared", 1, "c mine", T0 + 3).await;
    let all = h.list("Shared", &me(1), None, 10).await.unwrap();
    assert_eq!(all.records.len(), 3);
    let own = h.list_owned("Shared", &me(1), None, 10).await.unwrap();
    let names: Vec<_> = own.records.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["a mine", "c mine"]);
    let theirs = h.list_owned("Shared", &me(2), None, 10).await.unwrap();
    assert_eq!(theirs.records.len(), 1);
}

#[tokio::test]
async fn list_owned_pages_in_name_order_and_an_empty_kind_answers_an_empty_page() {
    let h = host().await;
    for (t, now) in [("a", T0 + 1), ("b", T0 + 2), ("c", T0 + 3)] {
        make(&h, "Own", 1, t, now).await;
    }
    let first = h.list_owned("Own", &me(1), None, 2).await.unwrap();
    assert_eq!(first.records.len(), 2);
    let next = first.next.expect("one more page");
    let second = h.list_owned("Own", &me(1), Some(&next), 2).await.unwrap();
    assert_eq!(second.records.len(), 1);
    assert!(second.next.is_none());
    let nobody = h.list_owned("Own", &me(2), None, 2).await.unwrap();
    assert_eq!(nobody.records.len(), 0);
}

#[tokio::test]
async fn only_a_persons_own_hand_exports_and_a_kind_without_a_list_is_exported_all_the_same() {
    let h = host().await;
    make(&h, "Shared", 8, "mine", T0 + 1).await;
    let ai = call(3, Acting::Ai, None, true);
    let machine = call(3, Acting::Machine, None, true);
    let delegated = call(3, Acting::Ai, Some(8), true);
    let ai_run = run_call(3, Acting::Ai, 8);
    for (who, code) in [
        (&ai, "actor-not-a-person"),
        (&machine, "actor-not-a-person"),
        (&delegated, "delegated-not-served"),
        (&ai_run, "actor-not-a-person"),
    ] {
        let r = h.list_owned("Shared", who, None, 10).await;
        assert_eq!(r.unwrap_err().code(), code);
    }
    // The export is the person's own right: a kind that offers no word at all lists their own records for them.
    let mute = h.list_owned("Mute", &me(8), None, 10).await.unwrap();
    assert_eq!(mute.records.len(), 0);
    // A run that a person started reads the principal's own records (the export is a workflow).
    let person_run = run_call(3, Acting::Person, 8);
    let page = h.list_owned("Shared", &person_run, None, 10).await.unwrap();
    assert_eq!(page.records.len(), 1);
}

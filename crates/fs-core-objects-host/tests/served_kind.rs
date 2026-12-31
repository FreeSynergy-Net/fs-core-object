//! A kind with no table (`store = "none"`, served by a host read word): no table, no generic word, one door-verified read, owner-only,
//! no AI seat. A sheet that gives such a kind a wider sight or an AI ceiling is refused whole.

mod support;

use fs_connection_local_contract::Acting;
use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, ServedBy, WordSet};
use support::{As, call, me, run_call};

const T0: i64 = 1_794_823_200_000;

fn base(name: &str) -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: name.into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields: vec![FieldData::required("title", FieldType::Text)],
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        sees: Vec::new(),
        sets: vec![
            WordSet::Records,
            WordSet::Trash,
            WordSet::Versions,
            WordSet::Read,
        ],
        ai_access: AiAccess::No,
        extends: vec![],
        forms: vec![],
        member: None,
        ordered_in: None,
        word_written: vec![],
        computed: vec![],
        one_per_owner: false,
        on_gone: vec![],
        follows: None,
        unique: Vec::new(),
    }
}

fn served(name: &str) -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::ServedBy(ServedBy::PersonFeed),
        sets: vec![WordSet::Read],
        ..base(name)
    }
}

async fn host() -> ObjectHost {
    ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
}

#[tokio::test]
async fn a_served_kind_has_no_generic_word_and_one_read() {
    let h = host().await;
    h.register_plain("feedmod", &[served("activity"), base("note")], T0)
        .await
        .unwrap();
    // No generic word: the kind is not a kind of the records words.
    let listed = h.list_as("activity", 1, None, 10).await.unwrap_err();
    assert_ne!(listed.code(), "");
    // The named read answers the owner.
    let page = h
        .served_read("feedmod", "activity", &me(1), None, 10)
        .await
        .unwrap();
    assert!(page.entries.len() <= 10);
    // A kind with a table is not served this way, and an unknown one is the same answer.
    for kind in ["note", "nothing"] {
        let e = h
            .served_read("feedmod", kind, &me(1), None, 10)
            .await
            .unwrap_err();
        assert_eq!(e.code(), "word-not-offered");
    }
}

#[tokio::test]
async fn an_ai_seat_and_a_machine_get_nothing() {
    let h = host().await;
    h.register_plain("feedmod", &[served("activity")], T0)
        .await
        .unwrap();
    for who in [
        call(1, Acting::Ai, None, true),
        run_call(3, Acting::Machine, 1),
    ] {
        assert!(
            h.served_read("feedmod", "activity", &who, None, 10)
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn a_wider_sight_or_an_ai_ceiling_refuses_the_sheet() {
    for bad in [
        KindSource {
            sees: vec![Sees::Shared],
            ..served("activity")
        },
        KindSource {
            ai_access: AiAccess::Read,
            ..served("activity")
        },
    ] {
        let h = host().await;
        let e = h.register_plain("feedmod", &[bad], T0).await.unwrap_err();
        assert_eq!(e.code(), "served-kind-wrong");
    }
}

#[tokio::test]
async fn a_second_kind_of_the_same_name_is_refused() {
    let h = host().await;
    h.register_plain("feedmod", &[served("activity")], T0)
        .await
        .unwrap();
    let e = h
        .register_plain("other", &[served("activity")], T0)
        .await
        .unwrap_err();
    assert_eq!(e.code(), "kind-exists");
}

#[tokio::test]
async fn a_table_less_kind_is_never_added_to_a_registered_module() {
    let h = host().await;
    h.register_plain("feedmod", &[base("note")], T0)
        .await
        .unwrap();
    let e = h
        .add_kinds("feedmod", &[served("activity")], &[], T0)
        .await
        .unwrap_err();
    assert_eq!(e.code(), "served-kind-wrong");
}

#[tokio::test]
async fn a_served_name_cannot_be_taken_by_a_kind_with_a_table() {
    let h = host().await;
    h.register_plain("feedmod", &[served("activity")], T0)
        .await
        .unwrap();
    let e = h
        .register_plain("other", &[base("activity")], T0)
        .await
        .unwrap_err();
    assert_eq!(e.code(), "kind-exists");
    h.register_plain("third", &[base("note")], T0)
        .await
        .unwrap();
    let e = h
        .add_kinds("third", &[base("activity")], &[], T0)
        .await
        .unwrap_err();
    assert_eq!(e.code(), "kind-exists");
}

#[tokio::test]
async fn sheets_of_table_less_kinds_count_against_the_module_bound() {
    let mut limits = fs_core_objects_host::Limits::default();
    limits.max_modules = 2;
    let h = host().await.with_limits(limits);
    h.register_plain("one", &[served("one_kind")], T0)
        .await
        .unwrap();
    h.register_plain("two", &[served("two_kind")], T0)
        .await
        .unwrap();
    let e = h
        .register_plain("three", &[served("three_kind")], T0)
        .await
        .unwrap_err();
    assert_eq!(e.code(), "build-slots-used-up");
}

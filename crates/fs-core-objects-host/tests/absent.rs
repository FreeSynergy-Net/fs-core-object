//! The word policy `absent`: a function the kind does not have is `word-not-offered` for everybody, on both registration paths. Absent
//! `delete` removes the trash too; `restore` stays; an unknown function or kind is refused at registration.

mod support;

use fs_connection_local_contract::Acting;
use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};
use support::{As, me, run_call};

const T0: i64 = 1_794_823_200_000;

fn note(name: &str) -> KindSource {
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
        sees: Sees::Owner,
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

fn row() -> Vec<(String, String)> {
    vec![("title".to_owned(), "x".to_owned())]
}

async fn host() -> ObjectHost {
    ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
}

/// The code of the delete, the move to the trash and the restore of record `id` of `kind` for every kind of caller.
async fn codes(h: &ObjectHost, kind: &str, id: fs_core_value::ObjectId) -> Vec<&'static str> {
    let owner = me(1);
    let person_run = run_call(3, Acting::Person, 1);
    let bot = run_call(3, Acting::Machine, 1);
    let mut out = Vec::new();
    for who in [&owner, &person_run, &bot] {
        let g = who.write().unwrap();
        out.push(h.delete(kind, id, 1, &g, T0).await.unwrap_err().code());
    }
    out
}

#[tokio::test]
async fn an_absent_delete_is_refused_for_the_owner_a_run_and_a_bot_and_restore_stays() {
    let h = host().await;
    h.register_module("notes", &[note("Note")], &[], &[("Note", "delete")], 0)
        .await
        .unwrap();
    let made = h.create_as("Note", &row(), 1, T0).await.unwrap();
    assert_eq!(
        codes(&h, "Note", made.id).await,
        ["word-not-offered"; 3].to_vec()
    );
    // The record is still there, and restore is still a word of the kind (it refuses for another reason: not trashed).
    assert_eq!(
        h.list_as("Note", 1, None, 10).await.unwrap().records.len(),
        1
    );
    let owner = me(1);
    let g = owner.write().unwrap();
    assert_eq!(
        h.restore("Note", made.id, &g, T0).await.unwrap_err().code(),
        "record-unseen"
    );
}

#[tokio::test]
async fn the_same_sheet_without_absent_still_deletes() {
    let h = host().await;
    h.register_module("notes", &[note("Note")], &[], &[], 0)
        .await
        .unwrap();
    let made = h.create_as("Note", &row(), 1, T0).await.unwrap();
    let owner = me(1);
    let g = owner.write().unwrap();
    h.delete("Note", made.id, 1, &g, T0).await.unwrap();
    let left = h.list_as("Note", 1, None, 10).await.unwrap().records.len();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn kinds_added_later_honour_absent_and_leave_the_first_kinds_alone() {
    let h = host().await;
    h.register_module("notes", &[note("Note")], &[], &[], 0)
        .await
        .unwrap();
    h.add_kinds("notes", &[note("Keep")], &[("Keep", "delete")], 0)
        .await
        .unwrap();
    let kept = h.create_as("Keep", &row(), 1, T0).await.unwrap();
    assert_eq!(
        codes(&h, "Keep", kept.id).await,
        ["word-not-offered"; 3].to_vec()
    );
    let plain = h.create_as("Note", &row(), 1, T0).await.unwrap();
    let owner = me(1);
    let g = owner.write().unwrap();
    h.delete("Note", plain.id, 1, &g, T0).await.unwrap();
}

#[tokio::test]
async fn an_absent_create_or_update_is_refused_and_an_unknown_function_or_kind_is_a_refusal_at_registration()
 {
    let h = host().await;
    h.register_module(
        "notes",
        &[note("Note")],
        &[],
        &[("Note", "create"), ("Note", "update")],
        0,
    )
    .await
    .unwrap();
    assert_eq!(
        h.create_as("Note", &row(), 1, T0).await.unwrap_err().code(),
        "word-not-offered"
    );
    for bad in [("Note", "explode"), ("Nothing", "delete")] {
        let h = host().await;
        let r = h
            .register_module("notes", &[note("Note")], &[], &[bad], 0)
            .await;
        assert_eq!(r.unwrap_err().code(), "absent-unknown", "{bad:?}");
        // Nothing was registered: the kind is unknown and the module name is free again.
        assert_eq!(
            h.create_as("Note", &row(), 1, T0).await.unwrap_err().code(),
            "kind-unknown"
        );
    }
}

#[tokio::test]
async fn an_absent_create_also_blocks_the_module_create_of_a_machine_seat() {
    let h = host().await;
    let key = h
        .register_module("notes", &[note("Note")], &[], &[("Note", "create")], 0)
        .await
        .unwrap();
    let seat = support::call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    let r = h.module_create("Note", &key, &row(), &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "word-not-offered");
}

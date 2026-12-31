//! A field marked `unique = true`: a second record with the same value is refused, the trash keeps the value until the purge, and a lookup
//! by value finds only a record the asker sees.

mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};
use support::me;

const T0: i64 = 1_794_823_200_000;

fn kind(name: &str, fields: Vec<FieldData>) -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: name.into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields,
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        sees: Vec::new(),
        sets: vec![WordSet::Records, WordSet::Trash, WordSet::Read],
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

fn profile() -> KindSource {
    let mut k = kind(
        "Profile",
        vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional("email", FieldType::Text),
        ],
    );
    k.unique = vec!["email".into()];
    k.sees = vec![Sees::Shared];
    k
}

async fn setup() -> ObjectHost {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    h.register_module("people", &[profile()], &[], &[], 0)
        .await
        .unwrap();
    h
}

fn row(title: &str, email: &str) -> Vec<(String, String)> {
    vec![
        ("title".to_owned(), title.to_owned()),
        ("email".to_owned(), email.to_owned()),
    ]
}

#[tokio::test]
async fn a_second_record_with_the_same_value_is_refused_on_create_and_on_update() {
    let h = setup().await;
    let (first, second) = (me(1), me(2));
    let (a, b) = (first.write().unwrap(), second.write().unwrap());
    h.create("Profile", &row("a", "x@example.org"), &a, T0)
        .await
        .unwrap();
    let twin = h
        .create("Profile", &row("b", "x@example.org"), &b, T0 + 1)
        .await;
    assert_eq!(twin.unwrap_err().code(), "value-taken");
    let mine = h
        .create("Profile", &row("c", "y@example.org"), &b, T0 + 2)
        .await
        .unwrap();
    let moved = h
        .update(
            "Profile",
            mine.id,
            mine.revision,
            &row("c", "x@example.org"),
            &b,
            T0 + 3,
        )
        .await;
    assert_eq!(moved.unwrap_err().code(), "value-taken");
}

#[tokio::test]
async fn the_trash_keeps_the_value_and_the_purge_frees_it() {
    let h = setup().await;
    let (first, second) = (me(1), me(2));
    let (a, b) = (first.write().unwrap(), second.write().unwrap());
    let made = h
        .create("Profile", &row("a", "x@example.org"), &a, T0)
        .await
        .unwrap();
    let trashed = h
        .delete("Profile", made.id, made.revision, &a, T0 + 1)
        .await
        .unwrap();
    let held = h
        .create("Profile", &row("b", "x@example.org"), &b, T0 + 2)
        .await;
    assert_eq!(held.unwrap_err().code(), "value-taken");
    h.purge("Profile", made.id, trashed.revision, &a, T0 + 3)
        .await
        .unwrap();
    assert!(
        h.create("Profile", &row("b", "x@example.org"), &b, T0 + 4)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_lookup_by_value_finds_the_record_and_a_kind_that_is_not_shared_has_no_unique_field() {
    let h = setup().await;
    let (first, second) = (me(1), me(2));
    let made = h
        .create(
            "Profile",
            &row("a", "x@example.org"),
            &first.write().unwrap(),
            T0,
        )
        .await
        .unwrap();
    let found = h
        .find_unique("Profile", "email", "x@example.org", &first)
        .await
        .unwrap();
    assert_eq!(found.map(|r| r.id), Some(made.id));
    // The kind is shared (public by design): another person finds it too.
    let seen = h
        .find_unique("Profile", "email", "x@example.org", &second)
        .await
        .unwrap();
    assert_eq!(seen.map(|r| r.id), Some(made.id));
    let none = h
        .find_unique("Profile", "email", "nobody@example.org", &first)
        .await
        .unwrap();
    assert!(none.is_none());
    let bad = h.find_unique("Profile", "title", "a", &first).await;
    assert!(bad.is_err());
}

#[tokio::test]
async fn a_unique_field_on_a_kind_that_is_neither_shared_nor_owner_only_is_refused_at_registration()
{
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let mut private = profile();
    private.sees = vec![Sees::Native];
    let r = h.register_module("people", &[private], &[], &[], 0).await;
    assert_eq!(r.err().map(|e| e.code()), Some("unique-not-shared"));
}

#[tokio::test]
async fn a_unique_field_of_an_owner_kind_is_unique_per_owner_and_tells_nobody_anything() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let mut mine = profile();
    mine.sees = Vec::new();
    h.register_module("people", &[mine], &[], &[], 0)
        .await
        .unwrap();
    let (first, second) = (me(1), me(2));
    let (a, b) = (first.write().unwrap(), second.write().unwrap());
    h.create("Profile", &row("a", "x@example.org"), &a, T0)
        .await
        .unwrap();
    // Another person may hold the same value: it is no oracle.
    h.create("Profile", &row("b", "x@example.org"), &b, T0 + 1)
        .await
        .unwrap();
    let twin = h
        .create("Profile", &row("c", "x@example.org"), &a, T0 + 2)
        .await;
    assert_eq!(twin.unwrap_err().code(), "value-taken");
    let owner = h
        .create(
            "Profile",
            &[("title".into(), "d".into()), ("owner".into(), "x".into())],
            &a,
            T0 + 3,
        )
        .await;
    assert_eq!(owner.unwrap_err().code(), "computed-column-given");
}

/// A kind that declares no sight is OWNER-seen (the closed default), and its unique index runs over (owner, value): the same person's second
/// record with the value is `value-taken`, another person's record with the same value does not collide and learns nothing about the first.
#[tokio::test]
async fn a_kind_with_no_sight_declared_has_a_unique_value_per_owner_never_a_global_oracle() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let mut layout = kind(
        "Layout",
        vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional("email", FieldType::Text),
        ],
    );
    layout.unique = vec!["email".into()];
    assert!(layout.sees.is_empty(), "the default sight is the owner");
    h.register_module("settings", &[layout], &[], &[], 0)
        .await
        .unwrap();
    let (a, b) = (me(1), me(2));
    h.create("Layout", &row("a", "k"), &a.write().unwrap(), T0)
        .await
        .unwrap();
    let again = h
        .create("Layout", &row("a2", "k"), &a.write().unwrap(), T0 + 1)
        .await;
    assert_eq!(again.err().map(|e| e.code()), Some("value-taken"));
    let stranger = h
        .create("Layout", &row("b", "k"), &b.write().unwrap(), T0 + 2)
        .await;
    assert!(stranger.is_ok(), "no collision across owners, so no oracle");
}

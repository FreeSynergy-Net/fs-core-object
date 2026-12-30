//! `follows`: a record that follows its parent is absent from every read while the parent is trashed, and no word writes it meanwhile; a
//! restore of the parent shows it unchanged; its own sight still applies.

mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};
use support::{As, me};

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
        sees: Sees::Owner,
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

fn membership() -> KindSource {
    let mut k = kind(
        "Membership",
        vec![
            FieldData::required("title", FieldType::Text),
            FieldData::required("parent", FieldType::Ref),
        ],
    );
    k.refs = vec![("parent".into(), "Group".into())];
    k.read_only = vec!["parent".into()];
    k.word_written = vec!["parent".into()];
    k.follows = Some("parent".into());
    k
}

async fn setup() -> (ObjectHost, fs_core_objects_host::ModuleKey) {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let group = kind("Group", vec![FieldData::required("title", FieldType::Text)]);
    let key = h
        .register_module("groups", &[group, membership()], &[], &[], 0)
        .await
        .unwrap();
    (h, key)
}

async fn count(h: &ObjectHost) -> usize {
    h.list_as("Membership", 1, None, 10)
        .await
        .unwrap()
        .records
        .len()
}

fn row(title: &str) -> Vec<(String, String)> {
    vec![("title".to_owned(), title.to_owned())]
}

#[tokio::test]
async fn a_follower_is_absent_while_its_parent_is_gone_and_shows_unchanged_after_the_restore() {
    let (h, key) = setup().await;
    let mine = me(1);
    let g = mine.write().unwrap();
    let group = h.create("Group", &row("g"), &g, T0).await.unwrap();
    let mut given = row("m");
    given.push(("parent".to_owned(), group.id.to_string()));
    let member = h
        .module_write_create("Membership", &key, &given, &g, T0 + 1)
        .await
        .unwrap();
    assert_eq!(count(&h).await, 1);
    h.delete("Group", group.id, group.revision, &g, T0 + 2)
        .await
        .unwrap();
    // Absent everywhere: list, get, the feed, and no word writes it.
    assert_eq!(count(&h).await, 0);
    let got = h.get("Membership", member.id, &mine).await;
    assert_eq!(got.unwrap_err().code(), "record-unseen");
    let feed = h.feed(member.id, &mine, None, 10).await;
    assert_eq!(feed.unwrap_err().code(), "record-unseen");
    let upd = h
        .update(
            "Membership",
            member.id,
            member.revision,
            &row("x"),
            &g,
            T0 + 3,
        )
        .await;
    assert_eq!(upd.unwrap_err().code(), "record-unseen");
    let wr = h
        .module_write_update(
            "Membership",
            member.id,
            &key,
            member.revision,
            &row("x"),
            &g,
            T0 + 3,
        )
        .await;
    assert_eq!(wr.unwrap_err().code(), "record-unseen");
    let del = h
        .delete("Membership", member.id, member.revision, &g, T0 + 3)
        .await;
    assert_eq!(del.unwrap_err().code(), "record-unseen");
    // The restore of the parent shows the follower unchanged.
    h.restore("Group", group.id, &g, T0 + 4).await.unwrap();
    let back = h.get("Membership", member.id, &mine).await.unwrap();
    assert_eq!(back.revision, member.revision);
    assert_eq!(count(&h).await, 1);
}

#[tokio::test]
async fn the_followers_own_sight_still_applies_on_top() {
    let (h, key) = setup().await;
    let mine = me(1);
    let g = mine.write().unwrap();
    let group = h.create("Group", &row("g"), &g, T0).await.unwrap();
    let mut given = row("m");
    given.push(("parent".to_owned(), group.id.to_string()));
    h.module_write_create("Membership", &key, &given, &g, T0 + 1)
        .await
        .unwrap();
    // Another person sees neither the parent nor the follower: follows only narrows.
    assert_eq!(
        h.list_as("Membership", 2, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        0
    );
    assert_eq!(
        h.list_as("Membership", 1, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        1
    );
}

#[tokio::test]
async fn an_append_only_part_of_a_follower_is_not_written_while_its_parent_is_gone() {
    use fs_format_fsp::PartSource;
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let group = kind("Group", vec![FieldData::required("title", FieldType::Text)]);
    let mut member = membership();
    member.parts = vec![PartSource {
        unique: vec![],
        names: vec![],
        refs: vec![],
        read_only: vec![],
        one_of: None,
        native_only: true,
        name: "note".into(),
        max: 5,
        fields: vec![FieldData::required("text", FieldType::FreeText)],
    }];
    let key = h
        .register_module("groups", &[group, member], &[], &[], 0)
        .await
        .unwrap();
    let mine = me(1);
    let g = mine.write().unwrap();
    let parent = h.create("Group", &row("g"), &g, T0).await.unwrap();
    let mut given = row("m");
    given.push(("parent".to_owned(), parent.id.to_string()));
    let made = h
        .module_write_create("Membership", &key, &given, &g, T0 + 1)
        .await
        .unwrap();
    let rows = vec![vec![("text".to_owned(), "x".to_owned())]];
    // The guard is judged before the word's own checks: while the parent is gone the answer is the one of an absent record.
    h.delete("Group", parent.id, parent.revision, &g, T0 + 2)
        .await
        .unwrap();
    let r = h
        .part_append("Membership", made.id, "note", &rows, &g, T0 + 3)
        .await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
}

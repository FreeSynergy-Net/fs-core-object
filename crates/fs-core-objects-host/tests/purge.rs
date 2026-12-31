//! `purge`: a record in the trash is destroyed by its owner; a tombstone keeps the id, the kind and the time; the followers go with it.

mod support;

use fs_connection_local_contract::Acting;
use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};
use support::{me, run_call};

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
    let mut group = kind("Group", vec![FieldData::required("title", FieldType::Text)]);
    group.sees = vec![Sees::Shared];
    let key = h
        .register_module("groups", &[group, membership()], &[], &[], 0)
        .await
        .unwrap();
    (h, key)
}

fn row(title: &str) -> Vec<(String, String)> {
    vec![("title".to_owned(), title.to_owned())]
}

#[tokio::test]
async fn a_live_record_is_not_purged_and_a_trashed_one_is_destroyed_with_a_tombstone() {
    let (h, _) = setup().await;
    let mine = me(1);
    let g = mine.write().unwrap();
    let group = h.create("Group", &row("g"), &g, T0).await.unwrap();
    let live = h.purge("Group", group.id, group.revision, &g, T0 + 1).await;
    assert_eq!(live.unwrap_err().code(), "record-unseen");
    let trashed = h
        .delete("Group", group.id, group.revision, &g, T0 + 2)
        .await
        .unwrap();
    h.purge("Group", group.id, trashed.revision, &g, T0 + 3)
        .await
        .unwrap();
    let got = h.get("Group", group.id, &mine).await;
    assert_eq!(got.unwrap_err().code(), "record-unseen");
    let tomb = h.purged(group.id).await.unwrap().unwrap();
    assert_eq!((tomb.kind.as_str(), tomb.at), ("Group", T0 + 3));
    // A second purge finds nothing.
    let again = h
        .purge("Group", group.id, trashed.revision, &g, T0 + 4)
        .await;
    assert_eq!(again.unwrap_err().code(), "record-unseen");
}

#[tokio::test]
async fn a_stale_revision_a_stranger_and_a_run_do_not_purge() {
    let (h, _) = setup().await;
    let (first, second) = (me(1), me(2));
    let g = first.write().unwrap();
    let group = h.create("Group", &row("g"), &g, T0).await.unwrap();
    let trashed = h
        .delete("Group", group.id, group.revision, &g, T0 + 1)
        .await
        .unwrap();
    let stale = h.purge("Group", group.id, group.revision, &g, T0 + 2).await;
    assert_eq!(stale.unwrap_err().code(), "changed");
    let other = h
        .purge(
            "Group",
            group.id,
            trashed.revision,
            &second.write().unwrap(),
            T0 + 3,
        )
        .await;
    assert_eq!(other.unwrap_err().code(), "record-unseen");
    let run = run_call(3, Acting::Person, 1);
    let by_run = h
        .purge(
            "Group",
            group.id,
            trashed.revision,
            &run.write().unwrap(),
            T0 + 4,
        )
        .await;
    assert_eq!(by_run.unwrap_err().code(), "actor-not-a-person");
    assert!(h.purged(group.id).await.unwrap().is_none());
}

#[tokio::test]
async fn the_followers_of_a_purged_record_are_purged_with_it() {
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
    let trashed = h
        .delete("Group", group.id, group.revision, &g, T0 + 2)
        .await
        .unwrap();
    h.purge("Group", group.id, trashed.revision, &g, T0 + 3)
        .await
        .unwrap();
    let gone = h.purged(member.id).await.unwrap().unwrap();
    assert_eq!(gone.kind, "Membership");
}

#[tokio::test]
async fn a_follower_of_another_person_stays_when_the_parent_is_purged() {
    let (h, key) = setup().await;
    let (first, second) = (me(1), me(2));
    let (g1, g2) = (first.write().unwrap(), second.write().unwrap());
    let group = h.create("Group", &row("g"), &g1, T0).await.unwrap();
    let mut given = row("m");
    given.push(("parent".to_owned(), group.id.to_string()));
    let theirs = h
        .module_write_create("Membership", &key, &given, &g2, T0 + 1)
        .await
        .unwrap();
    let trashed = h
        .delete("Group", group.id, group.revision, &g1, T0 + 2)
        .await
        .unwrap();
    h.purge("Group", group.id, trashed.revision, &g1, T0 + 3)
        .await
        .unwrap();
    // The other person's record is not swept; it reads absent (its parent is gone).
    assert!(h.purged(theirs.id).await.unwrap().is_none());
    let got = h.get("Membership", theirs.id, &second).await;
    assert_eq!(got.unwrap_err().code(), "record-unseen");
}

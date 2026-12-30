//! The scope of a feed below the container: the objects it holds are in the feed, and only those the asker may see.
//!
//! Pattern: Test double by hand - the containment row is written straight into the store, as no host word places a child yet.

use crate::support::me;
use fs_core_objects_store::codec::id_value;
use fs_core_objects_store::spec::Logical::{Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};
use fs_core_value::ObjectId;

use crate::{KindData, ObjectHost};

const T0: i64 = 1_794_823_200_000;
const NOTE: Table = Table {
    name: "feedt_note",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const TAG: Table = Table {
    name: "feedt_tag",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const DOMAIN: Domain = Domain::new(
    "feedt",
    "feedt",
    &[NOTE, TAG],
    &[Step::Create(&[NOTE, TAG])],
);

async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let kinds = vec![
        KindData::new("Note", &NOTE, "title"),
        KindData::new("Tag", &TAG, "title").shared(),
    ];
    ObjectHost::new(store, kinds).unwrap()
}

async fn make_kind(h: &ObjectHost, kind: &str, who: u8, title: &str) -> ObjectId {
    let v = me(who);
    let g = v.write().unwrap();
    let given = [("title".to_owned(), title.to_owned())];
    h.create(kind, &given, &g, T0).await.unwrap().id
}

async fn place(h: &ObjectHost, parent: ObjectId, children: &[ObjectId]) {
    let c = h.store.begin().await.unwrap();
    for child in children {
        c.exec(
            "INSERT INTO object_containment (child, parent, order_key) VALUES (?, ?, ?)",
            vec![
                id_value(*child),
                id_value(parent),
                fs_core_objects_store::codec::text("80"),
            ],
        )
        .await
        .unwrap();
    }
    c.finish(Ok(())).await.unwrap();
}

async fn trash(h: &ObjectHost, kind: &str, id: ObjectId, who: u8) {
    let v = me(who);
    let g = v.write().unwrap();
    h.delete(kind, id, 1, &g, T0 + 9).await.unwrap();
}

async fn objects_of(h: &ObjectHost, top: ObjectId, who: u8) -> Vec<ObjectId> {
    let v = me(who);
    let page = h.feed(top, &v, None, 50).await.unwrap();
    let mut ids: Vec<ObjectId> = page.entries.iter().map(|e| e.object).collect();
    ids.sort();
    ids.dedup();
    ids
}

fn sorted(mut v: Vec<ObjectId>) -> Vec<ObjectId> {
    v.sort();
    v
}

#[tokio::test]
async fn a_strangers_trashed_shared_record_is_not_in_the_feed_but_a_live_one_is() {
    let h = host().await;
    let top = make_kind(&h, "Note", 1, "top").await;
    let tag = make_kind(&h, "Tag", 2, "tag").await;
    place(&h, top, &[tag]).await;
    assert_eq!(objects_of(&h, top, 1).await, sorted(vec![top, tag]));
    trash(&h, "Tag", tag, 2).await;
    assert_eq!(objects_of(&h, top, 1).await, vec![top]);
}

#[tokio::test]
async fn an_own_trashed_child_stays_for_its_owner_and_nothing_below_a_trashed_container_shows() {
    let h = host().await;
    let top = make_kind(&h, "Note", 1, "top").await;
    let folder = make_kind(&h, "Note", 1, "folder").await;
    let inner = make_kind(&h, "Note", 1, "inner").await;
    place(&h, top, &[folder]).await;
    place(&h, folder, &[inner]).await;
    trash(&h, "Note", inner, 1).await;
    trash(&h, "Note", folder, 1).await;
    assert_eq!(objects_of(&h, top, 1).await, sorted(vec![top, folder]));
}

#[tokio::test]
async fn a_redacted_entry_stays_without_its_changes() {
    let h = host().await;
    let top = make_kind(&h, "Note", 1, "top").await;
    let c = h.store.begin().await.unwrap();
    c.exec("UPDATE activity SET redacted = 1", Vec::new())
        .await
        .unwrap();
    c.exec("DELETE FROM activity_change", Vec::new())
        .await
        .unwrap();
    c.finish(Ok(())).await.unwrap();
    let v = me(1);
    let page = h.feed(top, &v, None, 10).await.unwrap();
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.entries[0].changes.len(), 0);
}

#[tokio::test]
async fn the_feed_of_a_container_holds_what_is_below_it_for_what_the_asker_sees() {
    let h = host().await;
    let top = make_kind(&h, "Note", 1, "top").await;
    let mine = make_kind(&h, "Note", 1, "mine").await;
    let theirs = make_kind(&h, "Note", 2, "theirs").await;
    place(&h, top, &[mine, theirs]).await;
    assert_eq!(
        objects_of(&h, top, 1).await,
        sorted(vec![top, mine]),
        "the other person's note is not in the feed"
    );
}

#[tokio::test]
async fn a_damaged_cycle_in_the_tree_ends_the_walk_and_repeats_no_entry() {
    let h = host().await;
    let top = make_kind(&h, "Note", 1, "top").await;
    let inner = make_kind(&h, "Note", 1, "inner").await;
    place(&h, top, &[inner]).await;
    place(&h, inner, &[top]).await;
    let v = me(1);
    let page = h.feed(top, &v, None, 50).await.unwrap();
    assert_eq!(page.entries.len(), 2, "one Create each, none twice");
}

#[tokio::test]
async fn the_actor_of_an_entry_shows_only_for_the_asker_never_for_anybody_else() {
    let h = host().await;
    let top = make_kind(&h, "Note", 1, "top").await;
    let tag = make_kind(&h, "Tag", 2, "tag").await;
    place(&h, top, &[tag]).await;
    let v = me(1);
    let page = h.feed(top, &v, None, 50).await.unwrap();
    let of = |id: ObjectId| page.entries.iter().find(|e| e.object == id).unwrap();
    assert_eq!(of(tag).actor, "", "a stranger's change shows no actor");
    assert_eq!(of(top).actor, v.stamp().caller().canonical());
}

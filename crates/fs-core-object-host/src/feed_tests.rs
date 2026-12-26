//! The scope of a feed below the container: the objects it holds are in the feed, and only those the asker may see.
//!
//! Pattern: Test double by hand - the containment row is written straight into the store, as no host word places a child yet.

use crate::support::me;
use fs_core_value::ObjectId;
use fs_objects::codec::id_value;
use fs_objects::spec::Logical::{Ref, Text};
use fs_objects::{Col, Domain, Step, Store, Table};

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
const DOMAIN: Domain = Domain::new("feedt", "feedt", &[NOTE], &[Step::Create(&[NOTE])]);

async fn make(h: &ObjectHost, who: u8, title: &str) -> ObjectId {
    let v = me(who);
    let g = v.write().unwrap();
    let given = [("title".to_owned(), title.to_owned())];
    h.create("Note", &given, &g, T0).await.unwrap().id
}

#[tokio::test]
async fn the_feed_of_a_container_holds_what_is_below_it_for_what_the_asker_sees() {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let h = ObjectHost::new(store, vec![KindData::new("Note", &NOTE, "title")]).unwrap();
    let top = make(&h, 1, "top").await;
    let mine = make(&h, 1, "mine").await;
    let theirs = make(&h, 2, "theirs").await;
    let c = h.store.begin().await.unwrap();
    for child in [mine, theirs] {
        c.exec(
            "INSERT INTO object_containment (child, parent, order_key) VALUES (?, ?, ?)",
            vec![
                id_value(child),
                id_value(top),
                fs_objects::codec::text("80"),
            ],
        )
        .await
        .unwrap();
    }
    c.finish(Ok(())).await.unwrap();
    let v = me(1);
    let page = h.feed(top, &v, None, 10).await.unwrap();
    let mut objects: Vec<ObjectId> = page.entries.iter().map(|e| e.object).collect();
    objects.sort();
    let mut want = vec![top, mine];
    want.sort();
    assert_eq!(objects, want, "the other person's note is not in the feed");
}

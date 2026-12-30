//! The timeline of a person: newest first by cursor, bounded, the sight of the record, no kind that said `in_timeline = false`, the
//! trash of a record for its owner only, and nothing for an AI seat.
//!
//! Pattern: Test double by hand - an in-memory store, two kinds (one owner-seen, one shared) and a kind that never shows.

use crate::support::{call, me};
use fs_connection_local_contract::Acting;
use fs_core_objects_store::spec::Logical::{Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};
use fs_core_value::ObjectId;

use crate::{KindData, ObjectHost, Refusal};

const T0: i64 = 1_794_823_200_000;
macro_rules! table {
    ($name:expr) => {
        Table {
            name: $name,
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
        }
    };
}
const NOTE: Table = table!("pft_note");
const TAG: Table = table!("pft_tag");
const SECRET: Table = table!("pft_secret");
const DOMAIN: Domain = Domain::new(
    "pft",
    "pft",
    &[NOTE, TAG, SECRET],
    &[Step::Create(&[NOTE, TAG, SECRET])],
);

async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let kinds = vec![
        KindData::new("Note", &NOTE, "title"),
        KindData::new("Tag", &TAG, "title").shared(),
        KindData::new("Secret", &SECRET, "title").never_in_timeline(),
    ];
    ObjectHost::new(store, kinds).unwrap()
}

async fn make(h: &ObjectHost, kind: &str, who: u8, title: &str) -> ObjectId {
    let v = me(who);
    let g = v.write().unwrap();
    let given = [("title".to_owned(), title.to_owned())];
    h.create(kind, &given, &g, T0).await.unwrap().id
}

async fn objects(h: &ObjectHost, who: u8, limit: usize) -> Vec<ObjectId> {
    let v = me(who);
    let page = h.person_feed(&v, None, limit).await.unwrap();
    page.entries.iter().map(|e| e.object).collect()
}

#[tokio::test]
async fn the_timeline_is_newest_first_and_a_cursor_continues_without_overlap() {
    let h = host().await;
    let oldest = make(&h, "Note", 1, "a").await;
    let middle = make(&h, "Note", 1, "b").await;
    let newest = make(&h, "Note", 1, "c").await;
    let v = me(1);
    let first = h.person_feed(&v, None, 2).await.unwrap();
    let ids: Vec<ObjectId> = first.entries.iter().map(|e| e.object).collect();
    assert_eq!(ids, vec![newest, middle], "the newest two");
    let second = h.person_feed(&v, first.next.as_ref(), 2).await.unwrap();
    let rest: Vec<ObjectId> = second.entries.iter().map(|e| e.object).collect();
    assert_eq!(rest, vec![oldest], "the rest, no entry twice");
    assert!(second.next.is_none(), "the end");
}

#[tokio::test]
async fn another_persons_owner_seen_entries_are_not_in_the_page() {
    let h = host().await;
    let mine = make(&h, "Note", 1, "mine").await;
    let _theirs = make(&h, "Note", 2, "theirs").await;
    assert_eq!(objects(&h, 1, 50).await, vec![mine]);
}

#[tokio::test]
async fn a_kind_that_never_shows_is_not_in_the_timeline_though_its_activity_exists() {
    let h = host().await;
    let note = make(&h, "Note", 1, "n").await;
    let _secret = make(&h, "Secret", 1, "s").await;
    let rows = h
        .store
        .read()
        .await
        .query("SELECT COUNT(*) FROM activity", Vec::new())
        .await
        .unwrap();
    assert!(
        !rows.is_empty(),
        "the activity of the secret kind was written"
    );
    assert_eq!(objects(&h, 1, 50).await, vec![note]);
}

#[tokio::test]
async fn a_strangers_trashed_shared_record_is_gone_but_my_own_trashed_one_stays() {
    let h = host().await;
    let tag = make(&h, "Tag", 2, "tag").await;
    let mine = make(&h, "Note", 1, "mine").await;
    assert_eq!(objects(&h, 1, 50).await.len(), 2, "both live ones");
    let v2 = me(2);
    let g2 = v2.write().unwrap();
    h.delete("Tag", tag, 1, &g2, T0 + 9).await.unwrap();
    let v1 = me(1);
    let g1 = v1.write().unwrap();
    h.delete("Note", mine, 1, &g1, T0 + 9).await.unwrap();
    let seen = objects(&h, 1, 50).await;
    assert!(
        !seen.contains(&tag),
        "the stranger's trashed record is hidden"
    );
    assert!(seen.contains(&mine), "my own trashed record stays for me");
}

#[tokio::test]
async fn a_page_over_the_bound_is_cut_to_it_and_returns_the_cursor_of_the_rest() {
    let h = host().await;
    for i in 0..203 {
        make(&h, "Note", 1, &format!("n{i}")).await;
    }
    let v = me(1);
    let page = h.person_feed(&v, None, 10_000).await.unwrap();
    assert_eq!(page.entries.len(), 200);
    let rest = h.person_feed(&v, page.next.as_ref(), 10_000).await.unwrap();
    assert_eq!(rest.entries.len(), 3, "nothing is lost: the cursor goes on");
    assert!(rest.next.is_none());
}

#[tokio::test]
async fn an_ai_seat_gets_no_timeline() {
    let h = host().await;
    let _ = make(&h, "Note", 1, "n").await;
    let ai = call(1, Acting::Ai, None, true);
    let refused = h.person_feed(&ai, None, 10).await;
    assert!(matches!(
        refused,
        Err(Refusal::ActorNotPerson | Refusal::DelegatedNotServed)
    ));
}

#[tokio::test]
async fn a_strangers_change_in_a_shared_record_shows_no_actor_and_my_own_shows_my_id() {
    let h = host().await;
    let tag = make(&h, "Tag", 2, "tag").await;
    let mine = make(&h, "Note", 1, "mine").await;
    let v = me(1);
    let page = h.person_feed(&v, None, 50).await.unwrap();
    let of = |id: ObjectId| page.entries.iter().find(|e| e.object == id).unwrap();
    assert_eq!(
        of(tag).actor,
        "",
        "who changed a shared record stays hidden"
    );
    assert_eq!(
        of(mine).actor,
        v.stamp().caller().canonical(),
        "my own act shows me"
    );
}

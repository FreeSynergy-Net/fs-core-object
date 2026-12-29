//! The change feed of a container: only the asker's entries, the before-image from the log, a cursor that names no container.

mod plans_fixture;
mod support;

use fs_core_objects_host::{FeedCursor, ObjectHost};
use fs_core_objects_store::log_codec::LogValue;
use fs_core_value::ObjectId;
use plans_fixture::plans;
use support::{As, me};

const T0: i64 = 1_794_823_200_000;

fn fields(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

async fn plan(h: &ObjectHost, who: u8, title: &str) -> ObjectId {
    h.create_as("Plan", &fields(&[("title", title)]), who, T0)
        .await
        .unwrap()
        .id
}

async fn rename(h: &ObjectHost, id: ObjectId, rev: u64, title: &str, who: u8) {
    let v = me(who);
    let g = v.write().unwrap();
    h.update("Plan", id, rev, &fields(&[("title", title)]), &g, T0 + 5)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_feed_shows_the_entries_of_the_container_with_the_before_image() {
    let h = plans().await;
    let id = plan(&h, 1, "Trip").await;
    rename(&h, id, 1, "Trip 2", 1).await;
    let v = me(1);
    let page = h.feed(id, &v, None, 10).await.unwrap();
    let kinds: Vec<&str> = page.entries.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, ["Create", "Update"]);
    let change = &page.entries[1].changes[0];
    assert_eq!(change.field, "title");
    assert_eq!(change.old, Some(LogValue::Text("Trip".into())));
    assert_eq!(change.new, Some(LogValue::Text("Trip 2".into())));
    assert!(page.next.is_none());
}

#[tokio::test]
async fn a_container_the_asker_cannot_see_answers_like_a_missing_one() {
    let h = plans().await;
    let id = plan(&h, 1, "Trip").await;
    let v = me(2);
    let theirs = h.feed(id, &v, None, 10).await.unwrap_err().code();
    let missing = h
        .feed(
            fs_core_objects_store::new_id(T0 + 99).unwrap(),
            &v,
            None,
            10,
        )
        .await
        .unwrap_err()
        .code();
    assert_eq!(theirs, "record-unseen");
    assert_eq!(theirs, missing);
}

#[tokio::test]
async fn a_cursor_names_a_place_in_the_order_and_no_container() {
    let h = plans().await;
    let a = plan(&h, 1, "A").await;
    rename(&h, a, 1, "A2", 1).await;
    let b = plan(&h, 2, "B").await;
    let one = me(1);
    let first = h.feed(a, &one, None, 1).await.unwrap();
    assert_eq!(first.entries.len(), 1);
    let cursor = first.next.clone().unwrap();
    let cursor = FeedCursor::from_bytes(&cursor.to_bytes()).unwrap();
    // The cursor of A's feed handed to B's feed (person 2's own container): only B's entries after that place, nothing of A.
    let two = me(2);
    let other = h.feed(b, &two, Some(&cursor), 10).await.unwrap();
    assert!(other.entries.iter().all(|e| e.object == b));
    // Person 1 asking for B's feed gets the one answer, whatever the cursor.
    let denied = h.feed(b, &one, Some(&cursor), 10).await.unwrap_err();
    assert_eq!(denied.code(), "record-unseen");
}

#[tokio::test]
async fn paging_walks_the_whole_feed_once() {
    let h = plans().await;
    let id = plan(&h, 1, "T0").await;
    for i in 1..=4u64 {
        rename(&h, id, i, &format!("T{i}"), 1).await;
    }
    let v = me(1);
    let mut seen = Vec::new();
    let mut at: Option<FeedCursor> = None;
    loop {
        let page = h.feed(id, &v, at.as_ref(), 2).await.unwrap();
        seen.extend(page.entries.iter().map(|e| e.activity.clone()));
        match page.next {
            Some(n) => at = Some(n),
            None => break,
        }
    }
    assert_eq!(seen.len(), 5);
    let mut sorted = seen.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted, seen);
}

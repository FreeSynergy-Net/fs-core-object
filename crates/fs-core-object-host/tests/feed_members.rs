//! The feed of a container reaches the members below it (rows whose parent column names the container), through every level.

mod members_fixture;
mod support;

use fs_core_format_path::PathFormat::Portable;
use members_fixture::{host, make, root};
use support::me;

#[tokio::test]
async fn the_feed_of_a_folder_holds_its_members_through_every_level() {
    let h = host().await;
    let top = root(&h, 1, "top", Portable).await;
    let sub = make(&h, 1, "Folder", top, "sub").await.unwrap().id;
    let file = make(&h, 1, "File", sub, "a.txt").await.unwrap().id;
    let v = me(1);
    let mut all: Vec<_> = h
        .feed(top, &v, None, 50)
        .await
        .unwrap()
        .entries
        .iter()
        .map(|e| e.object)
        .collect();
    all.sort();
    all.dedup();
    let mut want = vec![top, sub, file];
    want.sort();
    assert_eq!(all, want);
    let below: Vec<_> = h
        .feed(sub, &v, None, 50)
        .await
        .unwrap()
        .entries
        .iter()
        .map(|e| e.object)
        .collect();
    assert!(
        !below.contains(&top),
        "the feed of the sub folder holds nothing above it"
    );
    assert!(below.contains(&file));
    let other = me(2);
    let denied = h.feed(top, &other, None, 50).await.unwrap_err();
    assert_eq!(denied.code(), "record-unseen");
}

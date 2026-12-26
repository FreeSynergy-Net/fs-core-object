//! The folder listing follows the one sight rule: a shared kind of members is listed (and its parent read) by every person, a kind that is
//! not shared by its owner only.

mod members_fixture;
mod support;

use fs_core_format_path::PathFormat::Portable;
use members_fixture::{folder, host, root, shared_host};
use support::me;

#[tokio::test]
async fn the_folder_listing_follows_the_one_sight_rule_of_a_shared_kind() {
    let own = host().await;
    root(&own, 1, "mine", Portable).await;
    let theirs = own.members("Folder", None, &me(2), None, 10).await.unwrap();
    assert_eq!(theirs.members.len(), 0);
    let shared = shared_host().await;
    let r = root(&shared, 1, "ours", Portable).await;
    let seen = shared
        .members("Folder", None, &me(2), None, 10)
        .await
        .unwrap();
    assert_eq!(seen.members.len(), 1);
    assert_eq!(seen.members[0].id, r);
    // The parent check of a listing is a read too: a shared folder is listed below by anybody, never written by anybody.
    folder(&shared, 1, r, "sub").await;
    let below = shared
        .members("Folder", Some(r), &me(2), None, 10)
        .await
        .unwrap();
    assert_eq!(below.members.len(), 1);
}

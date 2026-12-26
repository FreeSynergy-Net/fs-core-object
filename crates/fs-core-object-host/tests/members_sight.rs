//! The folder listing follows the one sight rule: a shared kind of members is listed (and its parent read) by every person, a kind that is
//! not shared by its owner only.

mod members_fixture;
mod support;

use fs_core_format_path::PathFormat::Portable;
use members_fixture::{folder, host, make, root, shared_host};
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

#[tokio::test]
async fn a_shared_folder_is_read_by_everyone_and_written_by_its_owner_only() {
    let shared = shared_host().await;
    let r = root(&shared, 1, "ours", Portable).await;
    // The control: the owner makes a folder below it.
    assert!(make(&shared, 1, "Folder", r, "by-owner").await.is_ok());
    // Another person reads the folder but may not write below it: the write walk asks for the owner, whatever the kind shares.
    let refused = make(&shared, 2, "Folder", r, "by-stranger").await;
    assert_eq!(refused.unwrap_err().code(), "record-unseen");
    let own = folder(&shared, 2, r_of_other(&shared).await, "mine").await;
    let moved = shared
        .member_move(
            "Folder",
            own,
            1,
            r,
            &me(2).write().unwrap(),
            1_794_823_200_001,
        )
        .await;
    assert_eq!(moved.unwrap_err().code(), "record-unseen");
}

async fn r_of_other(host: &fs_core_object_host::ObjectHost) -> fs_core_value::ObjectId {
    root(host, 2, "theirs", Portable).await
}

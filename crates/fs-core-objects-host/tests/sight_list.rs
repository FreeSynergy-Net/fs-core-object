//! The `sees` list: Shared, Flag and Via are evaluated in ONE place (`Seen`); the membership kind comes from another sheet.

mod sight_fixture;
mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::Sees;
use sight_fixture::*;
use support::As;

#[tokio::test]
async fn the_owner_only_default_and_the_flag_entry() {
    let (h, _) = host(vec![Sees::Flag("open".into())]).await;
    let shut = h
        .create_as("Shelf", &row(&[("title", "s")]), 1, T0)
        .await
        .unwrap();
    assert_eq!(
        h.list_as("Shelf", 1, None, 10).await.unwrap().records.len(),
        1
    );
    assert_eq!(
        h.list_as("Shelf", 2, None, 10).await.unwrap().records.len(),
        0,
        "unflagged: owner only"
    );
    let open = h
        .create_as(
            "Shelf",
            &row(&[("title", "o"), ("open", "true")]),
            1,
            T0 + 1,
        )
        .await
        .unwrap();
    assert_eq!(
        h.list_as("Shelf", 2, None, 10).await.unwrap().records.len(),
        1,
        "flagged: every person"
    );
    assert_ne!(shut.id, open.id);
}

#[tokio::test]
async fn a_member_in_force_sees_the_shelf_and_only_then() {
    let World {
        h,
        g,
        group,
        photo,
        ann_id,
        ann,
        bob,
        ..
    } = world(vec![Sees::Flag("open".into()), via(Some("groups"))]).await;
    let w = g.write().unwrap();
    let on = group.id.to_string();
    assert_eq!(seen(&h, "Shelf", &ann).await, 0, "no membership yet");
    let row = member_row(&on, &ann_id.to_string(), T0, None);
    h.create("Membership", &row, &w, T0 + 5).await.unwrap();
    assert_eq!(seen(&h, "Shelf", &ann).await, 1, "an open stay");
    // `follows` only NARROWS: until the format has a `Parent` entry (card) a member does not see the owner's photo yet.
    assert_eq!(seen(&h, "Photo", &ann).await, 0);
    assert_eq!(
        seen(&h, "Photo", &g).await,
        1,
        "the owner sees it while the shelf is seen"
    );
    assert_eq!(
        seen(&h, "Shelf", &bob).await,
        0,
        "a person without a membership sees nothing"
    );
    let got = h.get("Photo", photo.id, &bob).await;
    assert_eq!(got.unwrap_err().code(), "record-unseen");
}

#[tokio::test]
async fn a_stay_that_ended_begins_later_or_is_trashed_gives_no_sight() {
    let World {
        h,
        g,
        group,
        ann_id,
        ann,
        ..
    } = world(vec![via(Some("groups"))]).await;
    let w = g.write().unwrap();
    let (on, who) = (group.id.to_string(), ann_id.to_string());
    let ended = member_row(&on, &who, T0, Some(NOW - 1));
    h.create("Membership", &ended, &w, T0 + 5).await.unwrap();
    assert_eq!(seen(&h, "Shelf", &ann).await, 0, "the stay ended");
    let later = member_row(&on, &who, NOW + 10, None);
    let later = h.create("Membership", &later, &w, T0 + 6).await.unwrap();
    assert_eq!(seen(&h, "Shelf", &ann).await, 0, "the stay begins later");
    h.delete("Membership", later.id, later.revision, &w, T0 + 7)
        .await
        .unwrap();
    let live = member_row(&on, &who, T0, Some(NOW + 10));
    let live = h.create("Membership", &live, &w, T0 + 8).await.unwrap();
    assert_eq!(
        seen(&h, "Shelf", &ann).await,
        1,
        "an end in the future still counts"
    );
    h.delete("Membership", live.id, live.revision, &w, T0 + 9)
        .await
        .unwrap();
    assert_eq!(
        seen(&h, "Shelf", &ann).await,
        0,
        "a membership in the trash gives no sight"
    );
}

#[tokio::test]
async fn a_via_whose_membership_kind_is_not_served_is_refused() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    // the groups sheet without its membership kind
    let mut only = groups_sheet();
    only.truncate(2);
    h.register_module("groups", &only, &[], &[], 0)
        .await
        .unwrap();
    let r = h
        .register_module(
            "vault",
            &shelf_sheet(vec![via(Some("groups"))]),
            &[],
            &[],
            0,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "sees-via-wrong");
}

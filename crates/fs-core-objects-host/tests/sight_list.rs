//! The `sees` list: Shared, Flag and Via are evaluated in ONE place (`Seen`); the membership kind comes from another sheet.

mod sight_fixture;
mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{FieldData, FieldType, Sees, WordSet};
use sight_fixture::*;
use support::As;

#[tokio::test]
async fn the_owner_only_default_and_the_flag_entry() {
    let (h, _, _) = host(vec![Sees::Flag("open".into())]).await;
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
        gkey,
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
    h.module_write_create("Membership", &gkey, &row, &w, T0 + 5)
        .await
        .unwrap();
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
        gkey,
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
    h.module_write_create("Membership", &gkey, &ended, &w, T0 + 5)
        .await
        .unwrap();
    assert_eq!(seen(&h, "Shelf", &ann).await, 0, "the stay ended");
    let later = member_row(&on, &who, NOW + 10, None);
    h.module_write_create("Membership", &gkey, &later, &w, T0 + 6)
        .await
        .unwrap();
    assert_eq!(seen(&h, "Shelf", &ann).await, 0, "the stay begins later");
    let live = member_row(&on, &who, T0, Some(NOW + 10));
    let live = h
        .module_write_create("Membership", &gkey, &live, &w, T0 + 8)
        .await
        .unwrap();
    assert_eq!(
        seen(&h, "Shelf", &ann).await,
        1,
        "an end in the future still counts"
    );
    // the module ends a stay by its end field: no sight after it (a membership kind has no trash: nobody restores it)
    let end = [("until".to_owned(), (NOW - 1).to_string())];
    h.module_write_update(
        "Membership",
        live.id,
        &gkey,
        live.revision,
        &end,
        &w,
        T0 + 9,
    )
    .await
    .unwrap();
    assert_eq!(
        seen(&h, "Shelf", &ann).await,
        0,
        "a stay the module ended gives no sight"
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

/// A host with the groups sheet (membership kind `sets` as given) and the vault sheet naming `via`.
async fn refuses(membership_sets: Vec<WordSet>, via: Sees, shelf_flag: &str) -> String {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let mut groups = groups_sheet();
    groups[2].sets = membership_sets;
    h.register_module("groups", &groups, &[], &[], 0)
        .await
        .unwrap();
    let mut vault = shelf_sheet(vec![via, Sees::Flag(shelf_flag.into())]);
    vault[0]
        .fields
        .push(FieldData::optional("note", FieldType::Text));
    let r = h.register_module("vault", &vault, &[], &[], 0).await;
    r.err().map_or_else(String::new, |e| e.code().to_owned())
}

fn lone(end: &str) -> Sees {
    let Sees::Via {
        module,
        membership,
        link,
        who,
        on,
        holder,
        ..
    } = via(Some("groups"))
    else {
        unreachable!()
    };
    let (from, until) = if end == "from" {
        (Some("since".to_owned()), None)
    } else {
        (None, Some("until".to_owned()))
    };
    Sees::Via {
        module,
        membership,
        link,
        who,
        on,
        at: None,
        from,
        until,
        unless: None,
        holder,
    }
}

#[tokio::test]
async fn a_via_with_one_end_of_the_stay_alone_is_refused() {
    let sets = vec![WordSet::Read];
    assert_eq!(
        refuses(sets.clone(), lone("until"), "open").await,
        "sees-via-wrong"
    );
    assert_eq!(refuses(sets, lone("from"), "open").await, "sees-via-wrong");
}

#[tokio::test]
async fn a_membership_kind_with_the_trash_is_refused_too() {
    // `records.trash` includes restore: a member could bring back a row the module ended by trashing it
    let sets = vec![WordSet::Read, WordSet::Trash];
    assert_eq!(
        refuses(sets, via(Some("groups")), "open").await,
        "sees-via-wrong"
    );
}

#[tokio::test]
async fn a_membership_kind_passes_only_with_the_reads_and_the_versions() {
    // the check is an allow-list: `records.read` and `records.versions` pass, anything else is refused
    let sets = vec![WordSet::Read, WordSet::Versions];
    assert_eq!(refuses(sets, via(Some("groups")), "open").await, "");
}

#[tokio::test]
async fn a_membership_kind_a_person_can_write_grants_nothing() {
    // `Records` lets any person create a row: such a kind never counts as a membership
    let sets = vec![WordSet::Records, WordSet::Read];
    assert_eq!(
        refuses(sets, via(Some("groups")), "open").await,
        "sees-via-wrong"
    );
}

#[tokio::test]
async fn a_flag_column_that_is_not_a_flag_is_refused() {
    // a sheet is planned first: its Flag field must be a bool field (the registration of a kind built in code checks the column again)
    let sets = vec![WordSet::Read];
    assert_eq!(
        refuses(sets, via(Some("groups")), "note").await,
        "sheet-entry-unknown"
    );
}

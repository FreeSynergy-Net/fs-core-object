//! The resolved reads of a layered kind (H2): own over installation over shipped, whole entries, the asker's own entry only, a trashed
//! own entry uncovers the lower one, a page boundary gives each slot once.
//!
//! Pattern: Test double by hand - shipped and installation entries are written with the host's trusted create.

#![allow(clippy::many_single_char_names)]

use crate::ObjectHost;
use crate::extra::Extra;
use crate::layer::{INSTALLATION_HOLDER, SHIPPED_HOLDER};
use crate::layer_tests::{ENTRY, host, shelf, title};
use crate::support::{As, me, person};
use fs_core_value::{BasicValue, ObjectId, PartyKind, PersonRef};

const T0: i64 = 1_794_823_200_000;

fn who(n: u8) -> PersonRef {
    PersonRef {
        id: person(n),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

/// An entry of `layer` for `slot`, written by the host the way the install path, the installation owner or a person will.
async fn put(h: &ObjectHost, n: u8, slot: &str, layer: &str, extra: &[(&str, &str)]) -> ObjectId {
    let holder = match layer {
        "shipped" => SHIPPED_HOLDER.to_owned(),
        "installation" => INSTALLATION_HOLDER.to_owned(),
        _ => person(n).canonical(),
    };
    let mut given = title(slot);
    given.push(("layer".to_owned(), layer.to_owned()));
    given.push(("holder".to_owned(), holder));
    given.extend(
        extra
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
    );
    let l = shelf(&ENTRY).layered.unwrap();
    h.create_trusted("Slot", &given, &who(n), T0, &l.trusted(), Extra::default())
        .await
        .unwrap()
        .id
}

fn layers(r: &crate::Resolved) -> Vec<&str> {
    std::iter::once(r.entry.layer.as_str())
        .chain(r.covers.iter().map(|c| c.layer.as_str()))
        .collect()
}

#[tokio::test]
async fn the_highest_layer_wins_whole_and_names_what_it_covers() {
    let h = host().await;
    put(&h, 1, "step", "shipped", &[]).await;
    let v = me(1);
    let one = h.layer_get("Slot", "step", &v).await.unwrap();
    assert_eq!(layers(&one), ["shipped"]);
    put(&h, 1, "step", "installation", &[]).await;
    let own = put(&h, 1, "step", "own", &[]).await;
    let all = h.layer_get("Slot", "step", &v).await.unwrap();
    assert_eq!(layers(&all), ["own", "installation", "shipped"]);
    assert_eq!(all.entry.id, own);
    let entries = h.layer_entries("Slot", "step", &v).await.unwrap();
    assert_eq!(entries.len(), 3);
}

#[tokio::test]
async fn another_persons_own_entry_never_shadows_and_never_shows() {
    let h = host().await;
    put(&h, 1, "step", "shipped", &[]).await;
    put(&h, 2, "step", "own", &[]).await;
    let seen = h.layer_get("Slot", "step", &me(1)).await.unwrap();
    assert_eq!(layers(&seen), ["shipped"]);
    let theirs = h.layer_get("Slot", "step", &me(2)).await.unwrap();
    assert_eq!(layers(&theirs), ["own", "shipped"]);
    let only_theirs = {
        put(&h, 2, "mine", "own", &[]).await;
        h.layer_get("Slot", "mine", &me(1))
            .await
            .unwrap_err()
            .code()
    };
    assert_eq!(only_theirs, "record-unseen");
    let missing = h.layer_get("Slot", "nothing", &me(1)).await;
    assert_eq!(missing.unwrap_err().code(), "record-unseen");
}

#[tokio::test]
async fn a_trashed_own_entry_uncovers_the_shipped_one() {
    let h = host().await;
    put(&h, 1, "step", "shipped", &[]).await;
    let own = put(&h, 1, "step", "own", &[]).await;
    let v = me(1);
    let g = v.write().unwrap();
    h.delete("Slot", own, 1, &g, T0 + 1).await.unwrap();
    let r = h.layer_get("Slot", "step", &v).await.unwrap();
    assert_eq!(layers(&r), ["shipped"]);
}

#[tokio::test]
async fn a_page_boundary_inside_many_slots_gives_each_slot_once() {
    let h = host().await;
    for slot in ["a-1", "b-2", "c-3", "d-4", "e-5"] {
        put(&h, 1, slot, "shipped", &[]).await;
        put(&h, 1, slot, "installation", &[]).await;
        put(&h, 1, slot, "own", &[]).await;
    }
    put(&h, 2, "b-2", "own", &[]).await;
    let v = me(1);
    let (mut seen, mut after) = (Vec::new(), None);
    loop {
        let page = h.layer_list("Slot", after.as_ref(), 2, &v).await.unwrap();
        seen.extend(
            page.slots
                .iter()
                .map(|s| (s.slot.clone(), s.entry.layer.clone())),
        );
        match page.next {
            Some(next) => after = Some(next),
            None => break,
        }
    }
    let names: Vec<&str> = seen.iter().map(|(s, _)| s.as_str()).collect();
    assert_eq!(names, ["a-1", "b-2", "c-3", "d-4", "e-5"]);
    assert!(seen.iter().all(|(_, layer)| layer == "own"));
}

#[tokio::test]
async fn an_own_copy_whose_original_is_gone_still_wins_and_says_so() {
    let h = host().await;
    let shipped = put(&h, 1, "step", "shipped", &[]).await;
    let base = shipped.canonical();
    put(
        &h,
        1,
        "step",
        "own",
        &[("base", base.as_str()), ("base-revision", "1")],
    )
    .await;
    let v = me(1);
    assert!(!h.layer_get("Slot", "step", &v).await.unwrap().base_gone);
    // The package is removed: the install path destroys its shipped entries.
    let c = h.store.begin().await.unwrap();
    c.exec(
        "DELETE FROM objects WHERE id = ?",
        vec![fs_core_objects_store::codec::id_value(shipped)],
    )
    .await
    .unwrap();
    c.finish(Ok(())).await.unwrap();
    let r = h.layer_get("Slot", "step", &v).await.unwrap();
    assert_eq!(r.entry.layer, "own");
    assert!(r.base_gone);
}

#[tokio::test]
async fn record_by_name_of_a_layered_kind_is_the_winning_entry_of_the_slot() {
    let h = crate::layer_tests::host().await;
    let made = h
        .create_as(
            "Slot",
            &crate::layer_tests::title("by-name"),
            1,
            1_794_823_200_000,
        )
        .await
        .unwrap();
    let row = h
        .record_by_name("Slot", "by-name", &crate::support::me(1))
        .await
        .unwrap();
    assert_eq!(row.id, made.id);
    let other = h
        .record_by_name("Slot", "by-name", &crate::support::me(2))
        .await;
    assert_eq!(other.unwrap_err().code(), "record-unseen");
}

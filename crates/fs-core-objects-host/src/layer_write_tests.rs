//! The writes of a layered kind (H3a): a shipped entry is nobody's to change, an installation entry only the installation owner's, a
//! copy keeps its base, one own entry per slot, and a trashed copy blocks the next one.
//!
//! Pattern: Test double by hand - entries of the other layers are written with the host's trusted create.

#![allow(clippy::many_single_char_names)]

use crate::extra::Extra;
use crate::layer::{INSTALLATION_HOLDER, SHIPPED_HOLDER};
use crate::layer_tests::{ENTRY, host, shelf, title};
use crate::support::{me, person};
use crate::{CopyTo, ObjectHost};
use fs_core_value::{ObjectId, PartyKind, PersonRef};

const T0: i64 = 1_794_823_200_000;

fn who(n: u8) -> PersonRef {
    PersonRef {
        id: person(n),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

async fn put(h: &ObjectHost, n: u8, slot: &str, layer: &str) -> ObjectId {
    let holder = match layer {
        "shipped" => SHIPPED_HOLDER.to_owned(),
        "installation" => INSTALLATION_HOLDER.to_owned(),
        _ => person(n).canonical(),
    };
    let mut given = title(slot);
    given.push(("layer".to_owned(), layer.to_owned()));
    given.push(("holder".to_owned(), holder));
    let l = shelf(&ENTRY).layered.unwrap();
    h.create_trusted("Slot", &given, &who(n), T0, &l.trusted(), Extra::default())
        .await
        .unwrap()
        .id
}

async fn shelf_host() -> ObjectHost {
    host().await.with_installation_owner(&who(2))
}

#[tokio::test]
async fn nobody_changes_a_shipped_entry_and_only_the_installation_owner_an_installation_entry() {
    let h = shelf_host().await;
    let shipped = put(&h, 1, "step", "shipped").await;
    let shared = put(&h, 2, "step", "installation").await;
    let new_title = [("title".to_owned(), "other".to_owned())];
    for n in [1, 2] {
        let v = me(n);
        let g = v.write().unwrap();
        let r = h.update("Slot", shipped, 1, &new_title, &g, T0 + 1).await;
        assert_eq!(r.unwrap_err().code(), "layer-read-only");
        let r = h.delete("Slot", shipped, 1, &g, T0 + 1).await;
        assert_eq!(r.unwrap_err().code(), "layer-read-only");
    }
    let v1 = me(1);
    let g1 = v1.write().unwrap();
    let r = h.update("Slot", shared, 1, &new_title, &g1, T0 + 1).await;
    assert_eq!(r.unwrap_err().code(), "layer-read-only");
    let v2 = me(2);
    let g2 = v2.write().unwrap();
    h.update("Slot", shared, 1, &new_title, &g2, T0 + 1)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_copy_keeps_its_base_and_a_person_has_one_own_entry_per_slot() {
    let h = shelf_host().await;
    let shipped = put(&h, 2, "step", "shipped").await;
    let v = me(1);
    let g = v.write().unwrap();
    let copy = h
        .layer_copy("Slot", shipped, CopyTo::Own, &g, T0 + 1)
        .await
        .unwrap();
    let got = h.layer_get("Slot", "step", &v).await.unwrap();
    assert_eq!(got.entry.id, copy.id);
    assert_eq!(got.covers.len(), 1);
    let again = h.layer_copy("Slot", shipped, CopyTo::Own, &g, T0 + 2).await;
    assert_eq!(again.unwrap_err().code(), "copy-exists");
    let theirs = put(&h, 3, "mine", "own").await;
    let r = h.layer_copy("Slot", theirs, CopyTo::Own, &g, T0 + 3).await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
}

#[tokio::test]
async fn a_trashed_copy_blocks_the_next_one_and_is_named() {
    let h = shelf_host().await;
    let shipped = put(&h, 2, "step", "shipped").await;
    let v = me(1);
    let g = v.write().unwrap();
    let copy = h
        .layer_copy("Slot", shipped, CopyTo::Own, &g, T0 + 1)
        .await
        .unwrap();
    h.delete("Slot", copy.id, copy.revision, &g, T0 + 2)
        .await
        .unwrap();
    let r = h.layer_copy("Slot", shipped, CopyTo::Own, &g, T0 + 3).await;
    let e = r.unwrap_err();
    assert_eq!(e.code(), "copy-in-trash");
    assert_eq!(e, crate::Refusal::CopyInTrash(copy.id));
    h.restore("Slot", copy.id, &g, T0 + 4).await.unwrap();
}

#[tokio::test]
async fn only_the_installation_owner_copies_into_the_installation_layer() {
    let h = shelf_host().await;
    let shipped = put(&h, 1, "step", "shipped").await;
    let v1 = me(1);
    let g1 = v1.write().unwrap();
    let r = h
        .layer_copy("Slot", shipped, CopyTo::Installation, &g1, T0 + 1)
        .await;
    assert_eq!(r.unwrap_err().code(), "layer-read-only");
    let v2 = me(2);
    let g2 = v2.write().unwrap();
    h.layer_copy("Slot", shipped, CopyTo::Installation, &g2, T0 + 2)
        .await
        .unwrap();
    let seen = h.layer_get("Slot", "step", &v1).await.unwrap();
    assert_eq!(seen.entry.layer, "installation");
}

#[tokio::test]
async fn every_writing_word_refuses_a_shipped_entry() {
    let h = shelf_host().await;
    let shipped = put(&h, 1, "step", "shipped").await;
    let v = me(1);
    let g = v.write().unwrap();
    let r = h.restore("Slot", shipped, &g, T0 + 1).await;
    assert_eq!(r.unwrap_err().code(), "layer-read-only");
    let r = h.delete("Slot", shipped, 1, &g, T0 + 2).await;
    assert_eq!(r.unwrap_err().code(), "layer-read-only");
    let r = h
        .item_put(
            "Slot",
            shipped,
            "step",
            None,
            fs_core_objects::Place::Last,
            &[("label".to_owned(), "x".to_owned())],
            &g,
            T0 + 3,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "layer-read-only");
}

#[tokio::test]
async fn a_kind_is_a_shelf_or_a_tree_never_both() {
    let k = shelf(&ENTRY).members(crate::MemberSpec::new("base", "title", "origin"));
    assert_eq!(
        crate::check_kinds(&[k]).unwrap_err().code(),
        "layered-not-member"
    );
}

#[tokio::test]
async fn a_kind_is_a_shelf_or_a_group_never_both() {
    use fs_core_objects_store::spec::Logical::{Enum, Int, Iri, Ref, Text};
    use fs_core_objects_store::{Col, Table};
    const BOTH: Table = Table {
        name: "lay_both",
        cols: &[
            Col::req("id", Ref),
            Col::req("object", Ref),
            Col::req("title", Text),
            Col::req("layer", Enum(&["shipped", "installation", "own"])),
            Col::req("holder", Iri),
            Col::opt("base", Ref),
            Col::opt("base_revision", Int),
            Col::opt("origin", Text),
            Col::opt("origin_version", Text),
            Col::req("group_origin", Enum(&["own", "mirrored"])),
            Col::opt("group_external", Text),
        ],
        constraints: &["PRIMARY KEY (id)"],
        indexes: &["CREATE UNIQUE INDEX lay_both_unique ON lay_both (title, layer, holder)"],
    };
    let mut k = crate::KindData::new("Slot", &BOTH, "title")
        .layered(crate::LayerSpec::new([
            "layer",
            "holder",
            "base",
            "base_revision",
            "origin",
            "origin_version",
        ]))
        .group(crate::GroupSpec::new("group_origin", "group_external"))
        .secure();
    k.name_columns = vec!["title".to_owned()];
    assert_eq!(
        crate::check_kinds(&[k]).unwrap_err().code(),
        "layered-not-member"
    );
}

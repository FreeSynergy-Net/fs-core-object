//! `items_apply_with`: the record's own fields and the part operations in ONE unit: both land or neither.

#![allow(clippy::many_single_char_names)]

mod items_fixture;
mod support;

use fs_core_objects::Place;
use fs_core_objects_host::ItemOp;
use items_fixture::{T0, all, doc, given, host, put, texts};
use support::{As, me};

async fn title(h: &fs_core_objects_host::ObjectHost) -> String {
    let page = h.list_as("Document", 1, None, 10).await.unwrap();
    page.records[0]
        .values
        .iter()
        .find(|(k, _)| k == "title")
        .map(|(_, v)| v.clone())
        .unwrap()
}

fn add(text: &str) -> ItemOp {
    ItemOp::Put {
        part: "paragraph".into(),
        item: None,
        place: Place::Last,
        given: given(&[("text", text)]),
    }
}

#[tokio::test]
async fn a_record_field_and_a_part_put_land_together_in_one_unit() {
    let h = host(10).await;
    let d = doc(&h, 1).await;
    let v = me(1);
    let g = v.write().unwrap();
    h.items_apply_with(
        "Document",
        d,
        Some(1),
        &given(&[("title", "renamed")]),
        &[add("one"), add("two")],
        &g,
        T0 + 3,
    )
    .await
    .unwrap();
    assert_eq!(title(&h).await, "renamed");
    assert_eq!(texts(&all(&h, d, 1).await), ["one", "two"]);
}

#[tokio::test]
async fn a_refused_part_operation_leaves_the_record_field_unwritten_and_the_other_way_round() {
    let h = host(10).await;
    let d = doc(&h, 1).await;
    put(&h, d, 1, Place::Last, "kept").await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    // A part that does not exist: the record field is not written either.
    let missing = ItemOp::Remove {
        part: "paragraph".into(),
        item: (
            fs_core_objects_store::new_id(T0 + 9).unwrap(),
            String::new(),
        ),
    };
    let refused = h
        .items_apply_with(
            "Document",
            d,
            Some(1),
            &given(&[("title", "never")]),
            &[missing],
            &g,
            T0 + 4,
        )
        .await;
    assert_eq!(refused.unwrap_err().code(), "item-unseen");
    assert_eq!(title(&h).await, "d");
    // A refused record field (unknown name, or a part field) writes none of the part operations.
    for bad in [("nonsense", "x"), ("paragraph-1-text", "x")] {
        let refused = h
            .items_apply_with(
                "Document",
                d,
                Some(2),
                &given(&[bad]),
                &[add("lost")],
                &g,
                T0 + 5,
            )
            .await;
        assert_eq!(refused.unwrap_err().code(), "field-unknown", "{bad:?}");
    }
    assert_eq!(texts(&all(&h, d, 1).await), ["kept"]);
}

#[tokio::test]
async fn a_record_only_batch_writes_the_field_and_host_columns_are_refused_in_it() {
    let h = host(10).await;
    let d = doc(&h, 1).await;
    let v = me(1);
    let g = v.write().unwrap();
    // No part operation: the word takes the record's revision itself.
    h.items_apply_with(
        "Document",
        d,
        Some(1),
        &given(&[("title", "alone")]),
        &[],
        &g,
        T0 + 3,
    )
    .await
    .unwrap();
    assert_eq!(title(&h).await, "alone");
    // Neither an empty call nor a host column (`rank`, `object`) is a field of the record.
    let empty = h
        .items_apply_with("Document", d, None, &[], &[], &g, T0 + 4)
        .await;
    assert_eq!(empty.unwrap_err().code(), "value-invalid");
    for bad in ["rank", "object", "id", "parent"] {
        let r = h
            .items_apply_with(
                "Document",
                d,
                Some(2),
                &given(&[(bad, "x")]),
                &[],
                &g,
                T0 + 5,
            )
            .await;
        assert_eq!(r.unwrap_err().code(), "field-unknown", "{bad}");
    }
}

#[tokio::test]
async fn get_reads_one_record_for_its_owner_and_a_stranger_gets_record_unseen() {
    let h = host(10).await;
    let d = doc(&h, 1).await;
    put(&h, d, 1, Place::Last, "p").await.unwrap();
    let mine = me(1);
    let row = h.get("Document", d, &mine).await.unwrap();
    assert_eq!(row.id, d);
    assert!(row.values.iter().any(|(k, v)| k == "title" && v == "d"));
    assert!(
        row.values
            .iter()
            .any(|(k, v)| k.starts_with("paragraph-") && v == "p")
    );
    let other = me(2);
    assert_eq!(
        h.get("Document", d, &other).await.unwrap_err().code(),
        "record-unseen"
    );
    let missing = fs_core_objects_store::new_id(T0 + 50).unwrap();
    assert_eq!(
        h.get("Document", missing, &mine).await.unwrap_err().code(),
        "record-unseen"
    );
}

#[tokio::test]
async fn a_stale_revision_is_changed_and_never_overwrites_newer_fields_and_a_stranger_sees_nothing()
{
    let h = host(10).await;
    let d = doc(&h, 1).await;
    let v = me(1);
    let g = v.write().unwrap();
    // Two writers read revision 1; the first lands, the second (a stale form) is `changed` and writes nothing, parts included.
    h.items_apply_with(
        "Document",
        d,
        Some(1),
        &given(&[("title", "first")]),
        &[],
        &g,
        T0 + 3,
    )
    .await
    .unwrap();
    let stale = h
        .items_apply_with(
            "Document",
            d,
            Some(1),
            &given(&[("title", "stale")]),
            &[add("lost")],
            &g,
            T0 + 4,
        )
        .await;
    assert_eq!(stale.unwrap_err().code(), "changed");
    assert_eq!(title(&h).await, "first");
    assert_eq!(all(&h, d, 1).await.len(), 0);
    // Fields without the revision the caller read are refused; a stranger's record is `record-unseen`.
    let none = h
        .items_apply_with(
            "Document",
            d,
            None,
            &given(&[("title", "x")]),
            &[],
            &g,
            T0 + 5,
        )
        .await;
    assert_eq!(none.unwrap_err().code(), "field-missing");
    let other = me(2);
    let g2 = other.write().unwrap();
    let r = h
        .items_apply_with(
            "Document",
            d,
            Some(2),
            &given(&[("title", "x")]),
            &[],
            &g2,
            T0 + 6,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
}

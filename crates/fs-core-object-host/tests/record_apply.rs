//! `items_apply_with`: the record's own fields and the part operations in ONE unit: both land or neither.

mod items_fixture;
mod support;

use fs_core_object_host::ItemOp;
use fs_object::Place;
use items_fixture::{T0, all, doc, given, host, put, texts};
use support::{As, me};

async fn title(h: &fs_core_object_host::ObjectHost) -> String {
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
        item: (fs_objects::new_id(T0 + 9).unwrap(), String::new()),
    };
    let refused = h
        .items_apply_with(
            "Document",
            d,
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
            .items_apply_with("Document", d, &given(&[bad]), &[add("lost")], &g, T0 + 5)
            .await;
        assert_eq!(refused.unwrap_err().code(), "field-unknown", "{bad:?}");
    }
    assert_eq!(texts(&all(&h, d, 1).await), ["kept"]);
}

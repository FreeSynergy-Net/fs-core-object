//! The container protocol on owned parts: who may read and write, refusals that write nothing, the size of a container and racing writers.

#![allow(clippy::many_single_char_names)]

mod items_fixture;
mod support;

use fs_core_objects::{PageLimit, Place};
use fs_core_objects_host::{Item, ObjectHost};
use items_fixture::{T0, all, doc, given, host, put, texts};
use support::me;

#[tokio::test]
async fn a_container_holds_at_most_the_declared_number_of_parts() {
    let h = host(2).await;
    let d = doc(&h, 1).await;
    put(&h, d, 1, Place::Last, "a").await.unwrap();
    put(&h, d, 1, Place::Last, "b").await.unwrap();
    assert_eq!(
        put(&h, d, 1, Place::Last, "c").await.unwrap_err(),
        "part-full"
    );
}

#[tokio::test]
async fn a_removed_paragraph_is_gone_and_needs_its_etag() {
    let h = host(10).await;
    let d = doc(&h, 1).await;
    let a = put(&h, d, 1, Place::Last, "a").await.unwrap();
    put(&h, d, 1, Place::Last, "b").await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    let bad = h
        .item_remove("Document", d, "paragraph", (a.id, "0000"), &g, T0 + 2)
        .await;
    assert_eq!(bad.unwrap_err().code(), "changed");
    h.item_remove("Document", d, "paragraph", (a.id, &a.etag), &g, T0 + 3)
        .await
        .unwrap();
    assert_eq!(texts(&all(&h, d, 1).await), ["b"]);
    let twice = h
        .item_remove("Document", d, "paragraph", (a.id, &a.etag), &g, T0 + 4)
        .await;
    assert_eq!(twice.unwrap_err().code(), "item-unseen");
}

#[tokio::test]
async fn only_the_owner_reads_or_writes_and_a_part_never_belongs_to_another_container() {
    let h = host(10).await;
    let (mine, other) = (doc(&h, 1).await, doc(&h, 2).await);
    let a = put(&h, mine, 1, Place::Last, "a").await.unwrap();
    // Another person: the container is unseen for reading and for writing.
    let limit = PageLimit::cut(10, 100).unwrap();
    let read = h
        .items("Document", mine, "paragraph", &me(2), None, limit)
        .await;
    assert_eq!(read.unwrap_err().code(), "record-unseen");
    assert_eq!(
        put(&h, mine, 2, Place::Last, "x").await.unwrap_err(),
        "record-unseen"
    );
    // The id of my paragraph addressed through another container (also mine) is not found there: a part cannot be moved across containers.
    let second = doc(&h, 1).await;
    let v = me(1);
    let g = v.write().unwrap();
    let across = h
        .item_move(
            "Document",
            second,
            "paragraph",
            (a.id, &a.etag),
            Place::First,
            &g,
            T0 + 2,
        )
        .await;
    assert_eq!(across.unwrap_err().code(), "item-unseen");
    let _ = other;
}

#[tokio::test]
async fn unknown_part_unknown_field_and_a_bad_value_are_refused_and_write_nothing() {
    let h = host(10).await;
    let d = doc(&h, 1).await;
    let v = me(1);
    let g = v.write().unwrap();
    let limit = PageLimit::cut(10, 100).unwrap();
    let nope = h.items("Document", d, "nope", &me(1), None, limit).await;
    assert_eq!(nope.unwrap_err().code(), "part-unknown");
    let unknown = h
        .item_put(
            "Document",
            d,
            "paragraph",
            None,
            Place::Last,
            &given(&[("text", "a"), ("colour", "red")]),
            &g,
            T0 + 1,
        )
        .await;
    assert_eq!(unknown.unwrap_err().code(), "field-unknown");
    let bad = h
        .item_put(
            "Document",
            d,
            "paragraph",
            None,
            Place::Last,
            &given(&[("text", "a"), ("style", "loud")]),
            &g,
            T0 + 1,
        )
        .await;
    assert_eq!(bad.unwrap_err().code(), "value-invalid");
    let missing = h
        .item_put(
            "Document",
            d,
            "paragraph",
            None,
            Place::Last,
            &given(&[("style", "plain")]),
            &g,
            T0 + 1,
        )
        .await;
    assert_eq!(missing.unwrap_err().code(), "field-missing");
    assert_eq!(all(&h, d, 1).await.len(), 0);
}

#[tokio::test]
async fn two_writers_on_two_paragraphs_of_one_container_both_succeed_and_on_one_paragraph_one_wins()
{
    let h = std::sync::Arc::new(host(10).await);
    let d = doc(&h, 1).await;
    let a = put(&h, d, 1, Place::Last, "a").await.unwrap();
    let b = put(&h, d, 1, Place::Last, "b").await.unwrap();
    let write = |h: std::sync::Arc<ObjectHost>, item: Item, text: &'static str| async move {
        let v = me(1);
        let g = v.write().unwrap();
        h.item_put(
            "Document",
            d,
            "paragraph",
            Some((item.id, &item.content_etag)),
            Place::Last,
            &given(&[("text", text)]),
            &g,
            T0 + 2,
        )
        .await
        .map(|_| ())
        .map_err(|r| r.code())
    };
    // Two different paragraphs: the racing writer's `changed` of the container is retried, not shown.
    let (x, y) = tokio::join!(
        write(h.clone(), a.clone(), "a2"),
        write(h.clone(), b.clone(), "b2")
    );
    assert_eq!((x, y), (Ok(()), Ok(())));
    assert_eq!(texts(&all(&h, d, 1).await), ["a2", "b2"]);
    // The same paragraph twice with one etag: exactly one wins.
    let now = all(&h, d, 1).await;
    let (p, q) = tokio::join!(
        write(h.clone(), now[0].clone(), "p"),
        write(h.clone(), now[0].clone(), "q")
    );
    assert_eq!(usize::from(p.is_ok()) + usize::from(q.is_ok()), 1);
    assert!(p == Err("changed") || q == Err("changed"));
}

#[tokio::test]
async fn a_replace_keeps_the_part_where_it_is_so_a_place_other_than_last_is_refused() {
    let h = host(10).await;
    let d = doc(&h, 1).await;
    let a = put(&h, d, 1, Place::Last, "a").await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    let said = h
        .item_put(
            "Document",
            d,
            "paragraph",
            Some((a.id, &a.content_etag)),
            Place::First,
            &given(&[("text", "x")]),
            &g,
            T0 + 2,
        )
        .await;
    assert_eq!(said.unwrap_err().code(), "place-invalid");
    assert_eq!(texts(&all(&h, d, 1).await), ["a"]);
}

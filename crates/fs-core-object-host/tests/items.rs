//! The container protocol on owned parts, with the paragraphs of a document as the user: order, paging by cursor, etags and fractional text keys.

#![allow(clippy::many_single_char_names)]

mod items_fixture;
mod support;

use fs_core_value::ObjectId;
use fs_object::{OrderKey, PageCursor, PageLimit, Place};
use items_fixture::{T0, all, doc, given, host, put, texts};
use support::me;

#[tokio::test]
async fn paragraphs_come_in_the_order_they_were_placed_and_page_by_cursor() {
    let h = host(10).await;
    let d = doc(&h, 1).await;
    put(&h, d, 1, Place::Last, "b").await.unwrap();
    put(&h, d, 1, Place::Last, "c").await.unwrap();
    put(&h, d, 1, Place::First, "a").await.unwrap();
    assert_eq!(texts(&all(&h, d, 1).await), ["a", "b", "c"]);
    // Pages of two: no repeat, no gap, and the cursor text is the opaque one the host made.
    let two = PageLimit::cut(2, 100).unwrap();
    let first = h
        .items("Document", d, "paragraph", &me(1), None, two)
        .await
        .unwrap();
    assert_eq!(texts(&first.items), ["a", "b"]);
    let next = PageCursor::parse(&first.next.unwrap().to_text()).unwrap();
    // A paragraph put at the front while the reader is on page two neither repeats nor skips what comes after the cursor.
    put(&h, d, 1, Place::First, "z").await.unwrap();
    let second = h
        .items("Document", d, "paragraph", &me(1), Some(&next), two)
        .await
        .unwrap();
    assert_eq!(texts(&second.items), ["c"]);
    assert!(second.next.is_none());
}

#[tokio::test]
async fn a_put_needs_the_etag_it_read_and_a_move_or_a_change_makes_it_stale() {
    let h = host(10).await;
    let d = doc(&h, 1).await;
    let a = put(&h, d, 1, Place::Last, "a").await.unwrap();
    let b = put(&h, d, 1, Place::Last, "b").await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    // A change under the right etag works and gives a new etag.
    let changed = h
        .item_put(
            "Document",
            d,
            "paragraph",
            Some((a.id, &a.content_etag)),
            Place::Last,
            &given(&[("text", "a2")]),
            &g,
            T0 + 2,
        )
        .await
        .unwrap();
    assert_ne!(changed.etag, a.etag);
    assert_eq!(texts(&all(&h, d, 1).await), ["a2", "b"]);
    // The old etag is stale now: nothing changes.
    let stale = h
        .item_put(
            "Document",
            d,
            "paragraph",
            Some((a.id, &a.content_etag)),
            Place::Last,
            &given(&[("text", "x")]),
            &g,
            T0 + 3,
        )
        .await;
    assert_eq!(stale.unwrap_err().code(), "changed");
    // A move changes the position, and the position is part of the etag: the etag read before the move is stale.
    let moved = h
        .item_move(
            "Document",
            d,
            "paragraph",
            (a.id, &changed.etag),
            Place::After(b.id),
            &g,
            T0 + 4,
        )
        .await
        .unwrap();
    assert_eq!(texts(&all(&h, d, 1).await), ["b", "a2"]);
    let again = h
        .item_move(
            "Document",
            d,
            "paragraph",
            (a.id, &changed.etag),
            Place::First,
            &g,
            T0 + 5,
        )
        .await;
    assert_eq!(again.unwrap_err().code(), "changed");
    assert_ne!(moved.etag, changed.etag);
}

#[tokio::test]
async fn a_write_to_one_paragraph_leaves_the_etag_of_another_paragraph_alone() {
    let h = host(10).await;
    let d = doc(&h, 1).await;
    let a = put(&h, d, 1, Place::Last, "a").await.unwrap();
    let b = put(&h, d, 1, Place::Last, "b").await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    // The container's own revision grew with every unit, but a part is compared by its own row only.
    h.item_put(
        "Document",
        d,
        "paragraph",
        Some((a.id, &a.content_etag)),
        Place::Last,
        &given(&[("text", "a2")]),
        &g,
        T0 + 2,
    )
    .await
    .unwrap();
    let ok = h
        .item_put(
            "Document",
            d,
            "paragraph",
            Some((b.id, &b.content_etag)),
            Place::Last,
            &given(&[("text", "b2")]),
            &g,
            T0 + 3,
        )
        .await;
    assert!(ok.is_ok(), "{:?}", ok.err());
    assert_eq!(texts(&all(&h, d, 1).await), ["a2", "b2"]);
}

#[tokio::test]
async fn a_reorder_writes_one_row_and_the_neighbours_keep_their_keys() {
    let h = host(10).await;
    let d = doc(&h, 1).await;
    let a = put(&h, d, 1, Place::Last, "a").await.unwrap();
    let b = put(&h, d, 1, Place::Last, "b").await.unwrap();
    let c = put(&h, d, 1, Place::Last, "c").await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    h.item_move(
        "Document",
        d,
        "paragraph",
        (c.id, &c.etag),
        Place::After(a.id),
        &g,
        T0 + 2,
    )
    .await
    .unwrap();
    let now = all(&h, d, 1).await;
    assert_eq!(texts(&now), ["a", "c", "b"]);
    let key = |id: ObjectId| now.iter().find(|i| i.id == id).unwrap().key.clone();
    assert_eq!((key(a.id), key(b.id)), (a.key, b.key));
}

#[tokio::test]
async fn inserts_at_the_front_never_touch_another_row_and_the_order_holds() {
    let h = host(40).await;
    let d = doc(&h, 1).await;
    let anchor = put(&h, d, 1, Place::Last, "anchor").await.unwrap();
    let mut want = vec!["anchor".to_owned()];
    for n in 0..30 {
        let t = format!("p{n}");
        put(&h, d, 1, Place::First, &t).await.unwrap();
        want.insert(0, t);
    }
    let now = all(&h, d, 1).await;
    assert_eq!(
        texts(&now),
        want.iter().map(String::as_str).collect::<Vec<_>>()
    );
    // A new key never changes a neighbour: the etag read before every insert is still the row's etag.
    let after = now.iter().find(|i| i.id == anchor.id).unwrap();
    assert_eq!(after.etag, anchor.etag);
    let keys: Vec<OrderKey> = now.iter().map(|i| i.key.clone()).collect();
    assert!(keys.windows(2).all(|w| w[0] < w[1]));
}

#[tokio::test]
async fn the_order_by_key_is_the_binary_order_the_keys_meant() {
    let h = host(80).await;
    let d = doc(&h, 1).await;
    // 70 appends walk the first digit through `9`, `A` ... `Z`, `a`: capital letters sort below small ones and digits below letters.
    let mut want = Vec::new();
    for n in 0..70 {
        let t = format!("p{n:02}");
        put(&h, d, 1, Place::Last, &t).await.unwrap();
        want.push(t);
    }
    let now = all(&h, d, 1).await;
    assert_eq!(
        texts(&now),
        want.iter().map(String::as_str).collect::<Vec<_>>()
    );
    let keys: Vec<&str> = now.iter().map(|i| i.key.as_str()).collect();
    assert!(keys.windows(2).all(|w| w[0] < w[1]), "{keys:?}");
}

#[tokio::test]
async fn a_cursor_of_another_container_or_a_forged_key_is_refused() {
    let h = host(10).await;
    let (d, e) = (doc(&h, 1).await, doc(&h, 1).await);
    for t in ["a", "b", "c"] {
        put(&h, d, 1, Place::Last, t).await.unwrap();
        put(&h, e, 1, Place::Last, t).await.unwrap();
    }
    let one = PageLimit::cut(1, 100).unwrap();
    let first = h
        .items("Document", d, "paragraph", &me(1), None, one)
        .await
        .unwrap();
    let cursor = first.next.unwrap();
    let refused = h
        .items("Document", e, "paragraph", &me(1), Some(&cursor), one)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "cursor-invalid");
    let forged = format!("c1.{d}.0.{}", cursor.id());
    assert_eq!(
        PageCursor::parse(&forged).unwrap_err().code(),
        "order-key-invalid"
    );
}

#[tokio::test]
async fn a_move_does_not_make_the_content_etag_stale_and_the_answer_is_the_row_written() {
    let h = host(10).await;
    let d = doc(&h, 1).await;
    let a = put(&h, d, 1, Place::Last, "a").await.unwrap();
    let b = put(&h, d, 1, Place::Last, "b").await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    // The paragraph moves: its full etag changes, its content etag does not, so an unrelated text edit still goes through.
    let moved = h
        .item_move(
            "Document",
            d,
            "paragraph",
            (a.id, &a.etag),
            Place::After(b.id),
            &g,
            T0 + 2,
        )
        .await
        .unwrap();
    assert_ne!(moved.etag, a.etag);
    assert_eq!(moved.content_etag, a.content_etag);
    let edited = h
        .item_put(
            "Document",
            d,
            "paragraph",
            Some((a.id, &a.content_etag)),
            Place::Last,
            &given(&[("text", "a2")]),
            &g,
            T0 + 3,
        )
        .await
        .unwrap();
    // The answer of a word is the row that unit wrote: it equals what a fresh read shows.
    let stored = all(&h, d, 1).await;
    assert_eq!(stored.iter().find(|i| i.id == a.id), Some(&edited));
}

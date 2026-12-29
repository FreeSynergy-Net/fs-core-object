//! The order keys of the container protocol on owned parts: the order is the binary order of the keys, an insert never touches a
//! neighbour, a move writes one key, two writers at one place both land, and a key over the bound is refused.

#![allow(clippy::many_single_char_names)]

mod items_fixture;
mod support;

use fs_core_objects::{OrderKey, PageCursor, PageLimit, Place};
use items_fixture::{T0, all, doc, host, put, texts};
use support::me;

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
async fn two_writers_at_one_place_both_land_in_order_and_a_move_writes_only_the_key() {
    let h = host(10).await;
    let d = doc(&h, 1).await;
    let a = put(&h, d, 1, Place::Last, "a").await.unwrap();
    put(&h, d, 1, Place::Last, "z").await.unwrap();
    // Two tasks put at the same place at once: the loser reads the neighbours again and takes the next free key.
    let (x, y) = tokio::join!(
        put(&h, d, 1, Place::After(a.id), "x"),
        put(&h, d, 1, Place::After(a.id), "y")
    );
    let (x, y) = (x.unwrap(), y.unwrap());
    assert_ne!(x.key, y.key);
    let now = all(&h, d, 1).await;
    let mut seen = texts(&now);
    assert_eq!((seen.remove(0), seen.pop()), ("a", Some("z")));
    seen.sort_unstable();
    assert_eq!(seen, ["x", "y"]);
    // A move changes the key of the moved part only: its content etag stays.
    let v = me(1);
    let g = v.write().unwrap();
    let moved = h
        .item_move(
            "Document",
            d,
            "paragraph",
            (x.id, &x.etag),
            Place::First,
            &g,
            T0 + 9,
        )
        .await
        .unwrap();
    assert_ne!(moved.key, x.key);
    assert_eq!(moved.content_etag, x.content_etag);
}

#[tokio::test]
async fn repeated_inserts_at_one_inner_spot_end_in_rank_too_long_never_in_a_stored_long_key() {
    let mut limits = fs_core_objects_host::Limits::default();
    limits.max_key_len = 2;
    let h = host(10).await.with_limits(limits);
    let d = doc(&h, 1).await;
    let a = put(&h, d, 1, Place::Last, "a").await.unwrap();
    put(&h, d, 1, Place::Last, "b").await.unwrap();
    let mut refused = None;
    for n in 0..8 {
        // Always right after `a`: the new key goes between `a` and the key put there before, one character longer each time.
        if let Err(code) = put(&h, d, 1, Place::After(a.id), &format!("n{n}")).await {
            refused = Some(code);
            break;
        }
    }
    assert_eq!(refused, Some("rank-too-long"));
    let now = all(&h, d, 1).await;
    assert!(now.iter().all(|i| i.key.as_str().len() <= 2));
    let keys: Vec<&str> = now.iter().map(|i| i.key.as_str()).collect();
    assert!(keys.windows(2).all(|w| w[0] < w[1]));
}

#[tokio::test]
async fn front_inserts_cross_the_digit_and_letter_boundaries_in_order() {
    let h = host(70).await;
    let d = doc(&h, 1).await;
    put(&h, d, 1, Place::Last, "last").await.unwrap();
    // 66 puts at the front walk the key down through `9` to `A` and `Z` to `a` of the integer part: digits < capitals < small letters.
    let mut want = vec!["last".to_owned()];
    for n in 0..66 {
        let t = format!("f{n:02}");
        put(&h, d, 1, Place::First, &t).await.unwrap();
        want.insert(0, t);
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
async fn a_batch_with_two_puts_at_one_inner_place_keeps_both_and_the_order() {
    use fs_core_objects_host::ItemOp;
    let h = host(10).await;
    let d = doc(&h, 1).await;
    let a = put(&h, d, 1, Place::Last, "a").await.unwrap();
    put(&h, d, 1, Place::Last, "z").await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    let op = |t: &str| ItemOp::Put {
        part: "paragraph".into(),
        item: None,
        place: Place::After(a.id),
        given: items_fixture::given(&[("text", t)]),
    };
    h.items_apply("Document", d, &[op("x"), op("y")], &g, T0 + 5)
        .await
        .unwrap();
    let now = all(&h, d, 1).await;
    // The second put at the same place lands right after `a`, before the first.
    assert_eq!(texts(&now), ["a", "y", "x", "z"]);
    let keys: Vec<&str> = now.iter().map(|i| i.key.as_str()).collect();
    assert!(keys.windows(2).all(|w| w[0] < w[1]), "{keys:?}");
}

//! The value types of the container protocol: fractional text order keys, the opaque cursor, the page limit, the two storage forms.

use fs_core_objects::{ContainerError, ObjectId, OrderKey, PageCursor, PageLimit, Storage};

/// A version 7 id for the rows.
fn some_id() -> ObjectId {
    let mut bytes = [1_u8; 16];
    bytes[6] = 0x70;
    ObjectId::from_bytes(bytes).unwrap()
}

#[test]
fn keys_made_one_after_the_other_and_between_keep_the_order() {
    let a = OrderKey::after(None).unwrap();
    assert_eq!(a.as_str(), "a0");
    let b = OrderKey::after(Some(&a)).unwrap();
    let c = OrderKey::between(Some(&a), Some(&b)).unwrap();
    assert!(a < c && c < b);
    let front = OrderKey::between(None, Some(&a)).unwrap();
    assert!(front < a);
    assert!(OrderKey::between(Some(&b), None).unwrap() > b);
}

#[test]
fn a_list_filled_at_the_end_or_the_front_does_not_grow_a_key_much() {
    let mut last = OrderKey::first();
    for _ in 0..200 {
        let next = OrderKey::after(Some(&last)).unwrap();
        assert!(next > last);
        last = next;
    }
    assert!(last.as_str().len() <= 3, "{}", last.as_str());
    let mut first = OrderKey::first();
    for _ in 0..200 {
        let before = OrderKey::before(&first).unwrap();
        assert!(before < first);
        first = before;
    }
    assert!(first.as_str().len() <= 3, "{}", first.as_str());
}

#[test]
fn three_hundred_inserts_at_the_front_and_at_one_inner_spot_stay_ordered_and_a_long_key_is_refused()
{
    let a = OrderKey::after(None).unwrap();
    let b = OrderKey::after(Some(&a)).unwrap();
    let mut keys = vec![a.clone(), b.clone()];
    let mut low = a;
    for _ in 0..300 {
        let k = OrderKey::between(Some(&low), Some(&b));
        match k {
            Ok(k) => {
                assert!(k > low && k < b);
                low = k.clone();
                keys.push(k);
            }
            Err(e) => {
                assert_eq!(e, ContainerError::KeyTooLong);
                break;
            }
        }
    }
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(sorted.len(), keys.len());
    assert!(sorted.iter().all(|k| k.as_str().len() <= OrderKey::MAX_LEN));
    // Inserting at one inner spot over and over ends in the named refusal, never a stored over-long key.
    let mut hi = OrderKey::from_stored("a2").unwrap();
    let lo = OrderKey::from_stored("a1").unwrap();
    let mut refused = false;
    for _ in 0..2000 {
        match OrderKey::between(Some(&lo), Some(&hi)) {
            Ok(k) => hi = k,
            Err(e) => {
                assert_eq!(e, ContainerError::KeyTooLong);
                refused = true;
                break;
            }
        }
    }
    assert!(refused);
}

#[test]
fn the_byte_order_of_a_key_is_the_order_between_meant() {
    // Digits, then upper case, then lower case: the store's BINARY order is the sort order.
    for (low, high) in [("a9", "aA"), ("aZ", "aa"), ("a1", "az"), ("a1z", "a1zz1")] {
        let (l, h) = (
            OrderKey::from_stored(low).unwrap(),
            OrderKey::from_stored(high).unwrap(),
        );
        assert!(l < h && l.as_str().as_bytes() < h.as_str().as_bytes());
        let mid = OrderKey::between(Some(&l), Some(&h)).unwrap();
        assert!(l < mid && mid < h, "{low} < {} < {high}", mid.as_str());
    }
    let (high, low) = (
        OrderKey::from_stored("a2").unwrap(),
        OrderKey::from_stored("a1").unwrap(),
    );
    assert_eq!(
        OrderKey::between(Some(&high), Some(&low)),
        Err(ContainerError::BadKey)
    );
    assert_eq!(
        OrderKey::between(Some(&low), Some(&low)),
        Err(ContainerError::BadKey)
    );
}

#[test]
fn a_stored_key_that_is_empty_has_a_foreign_character_or_ends_in_zero_is_refused() {
    for bad in ["", "a", "9", "a00", "a10", "a-b", "a b", "ä"] {
        assert_eq!(
            OrderKey::from_stored(bad),
            Err(ContainerError::BadKey),
            "{bad}"
        );
    }
    assert_eq!(
        OrderKey::from_stored(&"a".repeat(OrderKey::MAX_LEN + 1)),
        Err(ContainerError::BadKey)
    );
}

#[test]
fn a_cursor_survives_its_text_and_only_its_own_text_parses() {
    let id = some_id();
    let cursor = PageCursor::after(id, OrderKey::first(), id);
    let again = PageCursor::parse(&cursor.to_text()).unwrap();
    assert_eq!(again, cursor);
    assert_eq!(again.container(), id);
    assert_eq!(again.key(), &OrderKey::first());
    assert_eq!(again.id(), id);
    for bad in [
        "",
        "c2.1.x",
        "c1.",
        "c1.a0",
        &format!("c1.{id}.a0"),
        &format!("c1.{id}.a0.{id}.x"),
    ] {
        assert_eq!(
            PageCursor::parse(bad),
            Err(ContainerError::BadCursor),
            "{bad}"
        );
    }
    // A forged key is the named refusal of the key, never a page.
    for bad in [
        format!("c1.{id}.0.{id}"),
        format!("c1.{id}.-3.{id}"),
        format!("c1.{id}.a10.{id}"),
    ] {
        assert_eq!(
            PageCursor::parse(&bad),
            Err(ContainerError::BadKey),
            "{bad}"
        );
    }
}

#[test]
fn the_page_limit_is_cut_to_the_bound_and_never_zero() {
    assert_eq!(PageLimit::cut(10, 50).unwrap().get(), 10);
    assert_eq!(PageLimit::cut(500, 50).unwrap().get(), 50);
    assert_eq!(PageLimit::cut(0, 50), Err(ContainerError::EmptyPage));
    assert_eq!(PageLimit::cut(5, 0), Err(ContainerError::EmptyPage));
}

#[test]
fn only_a_member_may_leave_its_container() {
    assert!(Storage::Members.child_may_change_container());
    assert!(!Storage::OwnedParts { max: 3 }.child_may_change_container());
}

#[test]
fn a_hundred_thousand_appends_stay_short_and_strictly_increase_and_the_ends_of_the_range_hold() {
    let mut last = OrderKey::first();
    for _ in 0..100_000 {
        let next = OrderKey::after(Some(&last)).unwrap();
        assert!(next > last);
        last = next;
    }
    assert!(last.as_str().len() <= 6, "{}", last.as_str());
    let mut first = OrderKey::first();
    for _ in 0..100_000 {
        let before = OrderKey::before(&first).unwrap();
        assert!(before < first);
        first = before;
    }
    assert!(first.as_str().len() <= 6, "{}", first.as_str());
    // A key made at the head of the range is again a key this type reads back.
    for k in [&last, &first] {
        assert_eq!(&OrderKey::from_stored(k.as_str()).unwrap(), k);
    }
}

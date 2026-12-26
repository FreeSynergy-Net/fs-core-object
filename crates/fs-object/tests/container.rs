//! The value types of the container protocol: sparse order keys, the opaque cursor, the page limit, the two storage forms.

use fs_object::{ContainerError, ObjectId, OrderKey, PageCursor, PageLimit, Storage};

/// A version 7 id for the rows.
fn some_id() -> ObjectId {
    let mut bytes = [1_u8; 16];
    bytes[6] = 0x70;
    ObjectId::from_bytes(bytes).unwrap()
}

#[test]
fn keys_made_one_after_the_other_leave_room_and_between_uses_it() {
    let a = OrderKey::after(None).unwrap();
    let b = OrderKey::after(Some(a)).unwrap();
    let c = OrderKey::between(Some(a), Some(b)).unwrap();
    assert!(a < c && c < b);
    // Between the front and the first child, and after the last: both keep the order.
    let front = OrderKey::between(None, Some(a)).unwrap();
    assert!(front < a);
    assert!(OrderKey::between(Some(b), None).unwrap() > b);
}

#[test]
fn neighbours_with_no_room_between_them_say_so_instead_of_renumbering() {
    let a = OrderKey::from_stored(10).unwrap();
    let b = OrderKey::from_stored(11).unwrap();
    assert_eq!(
        OrderKey::between(Some(a), Some(b)),
        Err(ContainerError::NoRoom)
    );
    let one = OrderKey::from_stored(1).unwrap();
    assert_eq!(
        OrderKey::between(None, Some(one)),
        Err(ContainerError::NoRoom)
    );
    let top = OrderKey::from_stored(i64::MAX).unwrap();
    assert_eq!(OrderKey::after(Some(top)), Err(ContainerError::NoRoom));
}

#[test]
fn a_stored_key_that_is_zero_or_negative_is_refused() {
    assert_eq!(OrderKey::from_stored(0), Err(ContainerError::BadKey));
    assert_eq!(OrderKey::from_stored(-5), Err(ContainerError::BadKey));
}

#[test]
fn a_cursor_survives_its_text_and_only_its_own_text_parses() {
    let id = some_id();
    let cursor = PageCursor::after(OrderKey::first(), id);
    let again = PageCursor::parse(&cursor.to_text()).unwrap();
    assert_eq!(again, cursor);
    assert_eq!(again.key(), OrderKey::first());
    assert_eq!(again.id(), id);
    for bad in [
        "",
        "c2.1.x",
        "c1.",
        "c1.0.",
        "c1.-3.x",
        &format!("c1.007.{id}"),
        &format!("c1.5.{id}.x"),
    ] {
        assert_eq!(
            PageCursor::parse(bad),
            Err(ContainerError::BadCursor),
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

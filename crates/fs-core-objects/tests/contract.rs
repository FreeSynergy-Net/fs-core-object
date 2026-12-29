//! The contract at run time: make runs the check, the record words follow the state, serde goes through the check.
//! The compile-time twins of the sealed rows are in `tests/sealed.rs` (trybuild).

mod common;

use common::new_object_id;
use common::{Digits, NotDigits};
use fs_core_objects::{MakeError, Object, Refused, Revision, Word, WordError};

#[test]
fn make_runs_the_check_and_a_failing_text_makes_no_object() {
    let planned = Object::<Digits>::make(common::new_object_id(), "1234").unwrap();
    assert_eq!(planned.object.text(), "1234");
    assert_eq!(planned.object.revision(), Revision::first());
    assert_eq!(planned.plan.word(), Word::Create);
    assert_eq!(planned.plan.text(), Some("1234"));
    assert!(matches!(
        Object::<Digits>::make(common::new_object_id(), "12a4"),
        Err(MakeError::Problem(refusal)) if refusal.problem() == Some(&NotDigits("12a4".into()))
    ));
    assert!(Object::<Digits>::make(common::new_object_id(), "").is_err());
    assert!(Object::<Digits>::make(common::new_object_id(), "123456789").is_err());
}

#[test]
fn change_checks_the_new_text_and_raises_the_revision() {
    let object = Object::<Digits>::make(common::new_object_id(), "1")
        .unwrap()
        .object;
    let changed = object.change("22").unwrap();
    assert_eq!(changed.object.id(), object.id());
    assert_eq!(changed.object.revision().number(), 2);
    assert_eq!(changed.plan.word(), Word::Change);
    assert_eq!(changed.plan.target(), object.id());
    assert!(matches!(object.change("x"), Err(WordError::Problem(_))));
}

#[test]
fn the_words_follow_the_state() {
    let live = Object::<Digits>::make(common::new_object_id(), "7")
        .unwrap()
        .object;
    assert_eq!(live.restore().unwrap_err(), Refused::NotDeleted);
    assert_eq!(live.purge().unwrap_err(), Refused::NotDeleted);

    let deleted = live.delete().unwrap();
    assert_eq!(deleted.plan.word(), Word::Delete);
    assert_eq!(deleted.plan.text(), None);
    assert!(deleted.object.is_deleted());
    assert_eq!(deleted.object.delete().unwrap_err(), Refused::Deleted);
    assert!(matches!(
        deleted.object.change("8"),
        Err(WordError::State(Refused::Deleted))
    ));

    let back = deleted.object.restore().unwrap();
    assert!(!back.object.is_deleted());
    assert_eq!(back.plan.text(), Some("7"));
    assert_eq!(back.object.revision().number(), 3);

    let purged = deleted.object.purge().unwrap();
    assert_eq!(purged.plan.word(), Word::Purge);
    assert_eq!(purged.plan.text(), None);
}

#[test]
fn serde_goes_through_the_check() {
    let object = Object::<Digits>::make(common::new_object_id(), "42")
        .unwrap()
        .object;
    let json = serde_json::to_string(&object).unwrap();
    let back: Object<Digits> = serde_json::from_str(&json).unwrap();
    assert_eq!(back, object);

    let bad = serde_json::json!({
        "id": new_object_id(), "revision": 1, "kind": "digits", "version": 1, "text": "4x"
    });
    assert!(serde_json::from_value::<Object<Digits>>(bad).is_err());

    let other_kind = serde_json::json!({
        "id": new_object_id(), "revision": 1, "kind": "other", "version": 1, "text": "42"
    });
    assert!(serde_json::from_value::<Object<Digits>>(other_kind).is_err());

    let revision_zero = serde_json::json!({
        "id": new_object_id(), "revision": 0, "kind": "digits", "version": 1, "text": "42"
    });
    assert!(serde_json::from_value::<Object<Digits>>(revision_zero).is_err());
}

#[test]
fn restore_from_checks_the_stored_text_again() {
    let id = new_object_id();
    let revision = Revision::from_number(5).unwrap();
    assert!(Object::<Digits>::restore_from(id, revision, false, "9").is_ok());
    assert!(Object::<Digits>::restore_from(id, revision, false, "nine").is_err());
}

#[test]
fn a_text_above_the_byte_bound_is_refused_before_the_check_runs() {
    let at = "1".repeat(fs_core_objects::DEFAULT_MAX_RAW_BYTES);
    let over = "1".repeat(fs_core_objects::DEFAULT_MAX_RAW_BYTES + 1);
    // at the bound the check still runs (and refuses this text for its own reason)
    assert!(matches!(
        Object::<Digits>::make(new_object_id(), &at),
        Err(MakeError::Problem(_))
    ));
    assert!(matches!(
        Object::<Digits>::make(new_object_id(), &over),
        Err(MakeError::TooLarge)
    ));
    assert!(matches!(
        Object::<Digits>::restore_from(new_object_id(), Revision::first(), false, &over),
        Err(MakeError::TooLarge)
    ));
    let object = Object::<Digits>::make(new_object_id(), "1").unwrap().object;
    assert!(matches!(object.change(&over), Err(WordError::TooLarge)));
}

/// A kind that declares a larger bound (a document kind).
struct Big;
impl fs_core_objects::Declared for Big {
    const NAME: &'static str = "big-text";
    const VERSION: u32 = 1;
    const MAX_RAW_BYTES: usize = 200 * 1024;
}
impl fs_core_objects::Kind for Big {
    type Value = String;
    type Problem = NotDigits;
    fn check(_: &fs_core_objects::CheckToken, raw: &str) -> Result<String, NotDigits> {
        Ok(raw.to_owned())
    }
    fn text(value: &String) -> String {
        value.clone()
    }
}

/// A kind that declares more than the ceiling.
struct Huge;
impl fs_core_objects::Declared for Huge {
    const NAME: &'static str = "huge-text";
    const VERSION: u32 = 1;
    const MAX_RAW_BYTES: usize = usize::MAX;
}
impl fs_core_objects::Kind for Huge {
    type Value = String;
    type Problem = NotDigits;
    fn check(_: &fs_core_objects::CheckToken, raw: &str) -> Result<String, NotDigits> {
        Ok(raw.to_owned())
    }
    fn text(value: &String) -> String {
        value.clone()
    }
}

#[test]
fn a_kind_may_declare_a_larger_bound_but_never_above_the_ceiling() {
    let big = "a".repeat(100 * 1024);
    // the default kind refuses it, the document kind takes it
    assert!(matches!(
        Object::<Digits>::make(new_object_id(), &big),
        Err(MakeError::TooLarge)
    ));
    assert!(Object::<Big>::make(new_object_id(), &big).is_ok());
    assert!(matches!(
        Object::<Big>::make(new_object_id(), &"a".repeat(200 * 1024 + 1)),
        Err(MakeError::TooLarge)
    ));
    // a kind that declares more than the ceiling is cut to the ceiling (counted in bytes of UTF-8: "é" is two bytes)
    let ceiling = fs_core_objects::RAW_BYTES_CEILING;
    assert!(Object::<Huge>::make(new_object_id(), &"a".repeat(ceiling)).is_ok());
    assert!(matches!(
        Object::<Huge>::make(new_object_id(), &"é".repeat(ceiling / 2 + 1)),
        Err(MakeError::TooLarge)
    ));
}

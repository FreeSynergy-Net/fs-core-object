//! A composite inside a composite: the slot holds a reference to the other composite, never a copy; its rule may not be wider than the
//! target's declaration; a stored row is checked again.

mod common;

use common::composite_kit::{NAME_SLOT, Name, leaf};
use common::new_object_id;
use fs_core_objects::{
    AiCeiling, CheckToken, Composite, CompositeError, CompositeKind, Declared, Marking,
    ReferenceSpec, RowError, Share, Sight, SlotError, SlotRow, SlotRule, SlotSpec, SlotValue,
    Slots, Widens,
};

struct Address;
impl Declared for Address {
    const NAME: &'static str = "address";
    const VERSION: u32 = 3;
    const MARKING: Marking = Marking::Sensitive;
    const SIGHT: Sight = Sight::Owner;
}
impl CompositeKind for Address {
    const SLOTS: &'static [SlotSpec] = &[SlotSpec {
        name: "street",
        kind: "name",
        multiple: false,
        required: true,
        rule: NAME_SLOT,
    }];
    type Value = String;
    type Problem = String;
    fn check_slots(_t: &CheckToken, _s: &Slots<Self>) -> Result<String, String> {
        Ok(String::new())
    }
    fn text(v: &String) -> String {
        v.clone()
    }
}

const HOME_RULE: SlotRule = SlotRule {
    marking: Marking::Sensitive,
    sight: Sight::Owner,
    ai_ceiling: AiCeiling::None,
    share: Share::Never,
};

struct Person;
impl Declared for Person {
    const NAME: &'static str = "person";
    const VERSION: u32 = 1;
    const MARKING: Marking = Marking::Sensitive;
    const SIGHT: Sight = Sight::Owner;
}
impl CompositeKind for Person {
    const SLOTS: &'static [SlotSpec] = &[SlotSpec {
        name: "name",
        kind: "name",
        multiple: false,
        required: true,
        rule: NAME_SLOT,
    }];
    const REFERENCES: &'static [ReferenceSpec] = &[
        ReferenceSpec {
            name: "home",
            target: "address",
            multiple: false,
            required: false,
            rule: HOME_RULE,
        },
        ReferenceSpec {
            name: "other",
            target: "address",
            multiple: true,
            required: false,
            rule: HOME_RULE,
        },
        ReferenceSpec {
            name: "wide",
            target: "address",
            multiple: false,
            required: false,
            rule: SlotRule {
                sight: Sight::Everyone,
                ..HOME_RULE
            },
        },
    ];
    type Value = String;
    type Problem = String;
    fn check_slots(_t: &CheckToken, _s: &Slots<Self>) -> Result<String, String> {
        Ok(String::new())
    }
    fn text(v: &String) -> String {
        v.clone()
    }
}

fn ada() -> Slots<Person> {
    let mut slots = Slots::new();
    slots.put("name", &leaf::<Name>("Ada")).unwrap();
    slots
}

#[test]
fn a_reference_is_kept_as_an_id_with_the_kind_and_its_version_and_read_back_equal() {
    let target = new_object_id();
    let mut slots = ada();
    slots.put_ref::<Address>("home", target).unwrap();
    assert_eq!(slots.refs("home"), [target]);
    let rows = slots.rows();
    let home = rows.iter().find(|r| r.slot == "home").unwrap();
    assert_eq!((home.kind.as_str(), home.kind_version), ("address", 3));
    assert!(
        matches!(&home.value, SlotValue::Ref { id, kind } if *id == target && kind == "address")
    );
    let back = Slots::<Person>::from_rows(&rows, |_| true).unwrap();
    assert_eq!(back.rows(), rows);
    assert!(format!("{back:?}").contains("home"));
    assert!(!format!("{back:?}").contains(&target.to_string()));
}

#[test]
fn a_slot_rule_wider_than_the_target_and_a_second_value_in_a_single_slot_are_refused() {
    let mut slots = ada();
    assert_eq!(
        slots.put_ref::<Address>("wide", new_object_id()).err(),
        Some(SlotError::Wider("wide", Widens::Sight))
    );
    slots.put_ref::<Address>("home", new_object_id()).unwrap();
    assert_eq!(
        slots.put_ref::<Address>("home", new_object_id()).err(),
        Some(SlotError::NotMultiple("home"))
    );
    slots.put_ref::<Address>("other", new_object_id()).unwrap();
    slots.put_ref::<Address>("other", new_object_id()).unwrap();
    assert_eq!(slots.refs("other").len(), 2);
    assert_eq!(
        slots.put_ref::<Person>("other", new_object_id()).err(),
        Some(SlotError::WrongKind {
            slot: "other",
            expected: "address"
        })
    );
    assert!(matches!(
        slots.put_ref::<Address>("nobody", new_object_id()),
        Err(SlotError::Unknown("nobody"))
    ));
}

#[test]
fn a_stored_row_that_breaks_the_shape_of_a_reference_slot_is_refused() {
    let row = |kind: &str, value: SlotValue| SlotRow {
        slot: "home".to_owned(),
        kind: kind.to_owned(),
        kind_version: 3,
        value,
    };
    let id = new_object_id();
    let refuses = |r: SlotRow| Slots::<Person>::from_rows(&[r], |_| true).err();
    assert!(matches!(
        refuses(row("address", SlotValue::Text("x".to_owned()))),
        Some(RowError::Slot(SlotError::WrongStoredKind { .. }))
    ));
    assert!(matches!(
        refuses(row(
            "person",
            SlotValue::Ref {
                id,
                kind: "person".to_owned()
            }
        )),
        Some(RowError::Slot(SlotError::WrongStoredKind { .. }))
    ));
    assert!(matches!(
        refuses(row(
            "address",
            SlotValue::Ref {
                id,
                kind: "person".to_owned()
            }
        )),
        Some(RowError::Slot(SlotError::WrongStoredKind { .. }))
    ));
    assert!(
        refuses(row(
            "address",
            SlotValue::Ref {
                id,
                kind: "address".to_owned()
            }
        ))
        .is_none()
    );
}

#[test]
fn a_composite_with_a_reference_makes_and_a_required_reference_is_checked() {
    let mut slots = ada();
    slots.put_ref::<Address>("home", new_object_id()).unwrap();
    let made = Composite::<Person>::make_from_slots(common::new_object_id(), &slots).unwrap();
    assert_eq!(made.plan.rows().len(), 2);
    assert!(matches!(
        Composite::<Person>::make_from_slots(common::new_object_id(), &Slots::new()),
        Err(CompositeError::Missing("name"))
    ));
}

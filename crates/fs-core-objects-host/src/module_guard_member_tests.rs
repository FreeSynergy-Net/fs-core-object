//! `GuardMember` of a module unit: the principal is an effective member (a direct edge or through a nest), a non-member is refused with
//! nothing stored, and the sequences the guard read hold up to the commit (a removal or a released nest between the read and the write
//! refuses the unit).
//!
//! Pattern: Test double by hand - the consents are stored with the row builders of the group tests, the race is the readings of the
//! guard relied on after a change.

#![allow(clippy::many_single_char_names)]

use crate::group_nest_tests::{circle, host, nest};
use crate::group_tests::consent;
use crate::module_unit_types::ModuleWrite;
use crate::support::{call, me, person};
use crate::{ModuleKey, ObjectHost};
use fs_connection_local_contract::Acting;
use fs_core_objects_store::log::Kind;
use fs_core_objects_store::{Put, Stamp, Unit, put_and_log};
use fs_core_value::ObjectId;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};

const T0: i64 = 1_794_823_200_000;

fn memo() -> KindSource {
    KindSource {
        kind: "Memo".into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields: vec![FieldData::required("title", FieldType::Text)],
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        sees: Sees::Owner,
        sets: vec![WordSet::Records, WordSet::Trash, WordSet::Read],
        ai_access: AiAccess::No,
        extends: vec![],
        forms: vec![],
        member: None,
        ordered_in: None,
        word_written: vec![],
        computed: vec![],
        one_per_owner: false,
        on_gone: vec![],
        follows: None,
        in_timeline: true,
        store: fs_format_fsp::Store::Host,
        unique: Vec::new(),
    }
}

async fn setup() -> (ObjectHost, ModuleKey, ObjectId) {
    let h = host(8).await;
    let key = h
        .register_module("talking", &[memo()], &[], &[], 0)
        .await
        .unwrap();
    let group = circle(&h, 1).await;
    (h, key, group)
}

/// Person 8 (the principal of the machine seat of the tests) is taken into `group` by its owner, person 1.
async fn take_in(h: &ObjectHost, group: ObjectId) {
    consent(h, group, &person(8)).await;
    let owner = me(1);
    h.group_member_add("Circle", group, &person(8), &owner.write().unwrap(), T0 + 1)
        .await
        .unwrap();
}

fn send(group: ObjectId) -> Vec<ModuleWrite> {
    vec![
        ModuleWrite::GuardMember {
            kind: "Circle".into(),
            group,
        },
        ModuleWrite::Create {
            kind: "Memo".into(),
            fields: vec![("title".into(), "hello".into())],
        },
    ]
}

async fn memos(h: &ObjectHost) -> usize {
    use crate::support::As;
    h.list_as("Memo", 8, None, 20).await.unwrap().records.len()
}

#[tokio::test]
async fn a_member_sends_and_a_stranger_stores_nothing() {
    let (h, key, group) = setup().await;
    let seat = call(3, Acting::Machine, None, true);
    let r = h
        .module_unit(&key, &send(group), &seat.write().unwrap(), T0)
        .await;
    assert_eq!(r.unwrap_err().code(), "guard-failed");
    assert_eq!(memos(&h).await, 0);
    take_in(&h, group).await;
    h.module_unit(&key, &send(group), &seat.write().unwrap(), T0 + 1)
        .await
        .unwrap();
    assert_eq!(memos(&h).await, 1);
    // A person who left sends no more.
    let leaver = me(8);
    h.group_leave("Circle", group, &leaver.write().unwrap(), T0 + 2)
        .await
        .unwrap();
    let r = h
        .module_unit(&key, &send(group), &seat.write().unwrap(), T0 + 3)
        .await;
    assert_eq!(r.unwrap_err().code(), "guard-failed");
    assert_eq!(memos(&h).await, 1);
    // An AI seat never sends through a unit, whoever vouches for it (the guarded person is the principal of a person's stamp).
    let ai = call(3, Acting::Ai, None, true);
    let r = h
        .module_unit(&key, &send(group), &ai.write().unwrap(), T0 + 4)
        .await;
    assert_eq!(r.unwrap_err().code(), "actor-not-a-person");
}

#[tokio::test]
async fn a_member_through_a_nest_sends_and_a_trashed_group_on_the_way_does_not_convey() {
    let (h, key, holder) = setup().await;
    let held = circle(&h, 1).await;
    take_in(&h, held).await;
    assert!(nest(&h, 1, holder, held).await.is_ok());
    let seat = call(3, Acting::Machine, None, true);
    h.module_unit(&key, &send(holder), &seat.write().unwrap(), T0 + 5)
        .await
        .unwrap();
    let owner = me(1);
    let made = h.get("Circle", held, &owner).await.unwrap();
    h.delete(
        "Circle",
        held,
        made.revision,
        &owner.write().unwrap(),
        T0 + 6,
    )
    .await
    .unwrap();
    let r = h
        .module_unit(&key, &send(holder), &seat.write().unwrap(), T0 + 7)
        .await;
    assert_eq!(r.unwrap_err().code(), "guard-failed");
}

/// Writes an empty unit with the readings a guard took: it is accepted only while the sequences are what the guard read.
async fn relied_on(h: &ObjectHost, group: ObjectId) -> Result<(), String> {
    let spec = h.kind("Circle").unwrap();
    let who = crate::group_nest_tests::who(8);
    let readings = h
        .member_guard(&spec, group, &who, T0)
        .await
        .map_err(|e| e.code().to_owned())?;
    write_with(h, readings).await
}

async fn write_with(
    h: &ObjectHost,
    readings: Vec<fs_core_objects_store::Reading<'_>>,
) -> Result<(), String> {
    let by = crate::group_nest_tests::who(1);
    let unit = Unit {
        object: fs_core_objects_store::new_id(T0 + 50).unwrap(),
        put: Put::Create {
            kind: "Circle",
            name: "x",
        },
        activity: Kind::Create,
        actor: &by,
        now: T0 + 50,
        rows: Vec::new(),
        changes: Vec::new(),
        stamp: Stamp::default(),
        requires: Vec::new(),
        readings,
        removes: Vec::new(),
    };
    put_and_log(&h.store, &unit)
        .await
        .map(|_| ())
        .map_err(|e| format!("{e:?}"))
}

#[tokio::test]
async fn a_release_of_a_nest_between_the_read_and_the_write_refuses_the_unit() {
    let (h, _key, holder) = setup().await;
    let held = circle(&h, 1).await;
    take_in(&h, held).await;
    assert!(nest(&h, 1, holder, held).await.is_ok());
    let spec = h.kind("Circle").unwrap();
    let who = crate::group_nest_tests::who(8);
    let readings = h.member_guard(&spec, holder, &who, T0).await.unwrap();
    let owner = me(1);
    h.group_release(
        "Circle",
        holder,
        "Circle",
        held,
        &owner.write().unwrap(),
        T0 + 9,
    )
    .await
    .unwrap();
    let r = write_with(&h, readings).await;
    assert!(r.unwrap_err().contains("Moved"));
    assert!(relied_on(&h, holder).await.is_err());
}

//! The fixture of the managers rows: a host with three kinds of groups (two of one name space, one of another), and the helpers that make
//! groups, put people in them, set managers and ask the rule.
//!
//! Pattern: Test double by hand - a consent is stored with the row builder, as the flow that makes it is another head.

#![allow(clippy::many_single_char_names)]

use crate::support::{me, person};
use crate::{GroupAt, GroupSpec, KindData, ObjectHost, Refusal};
use fs_core_objects_store::log::Kind;
use fs_core_objects_store::spec::Logical::{Enum, Ref, Text};
use fs_core_objects_store::{
    Col, Domain, Need, Put, Require, Stamp, Step, Store, Table, Unit, put_and_log,
};
use fs_core_value::{ObjectId, PartyKind, PersonRef, Reference, Revision};

pub(crate) const T0: i64 = 1_794_823_200_000;

macro_rules! table {
    ($name:literal) => {
        Table {
            name: $name,
            cols: &[
                Col::req("id", Ref),
                Col::req("object", Ref),
                Col::req("title", Text),
                Col::req("origin", Enum(&["own", "mirrored"])),
                Col::opt("external", Text),
            ],
            constraints: &[
                "PRIMARY KEY (id)",
                "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
            ],
            indexes: &[],
        }
    };
}
const CIRCLE: Table = table!("gmg_circle");
const CLUB: Table = table!("gmg_club");
const OTHER: Table = table!("gmg_other");
const DOMAIN: Domain = Domain::new(
    "gmg",
    "gmg",
    &[CIRCLE, CLUB, OTHER],
    &[Step::Create(&[CIRCLE, CLUB, OTHER])],
);

fn kind(name: &str, table: &'static Table, space: &str) -> KindData {
    KindData::new(name, table, "title")
        .group(GroupSpec::new("origin", "external").with_space(space))
}

/// A host with `Circle` and `Club` (space `s`) and `Other` (space `t`).
pub(crate) async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let kinds = vec![
        kind("Circle", &CIRCLE, "s"),
        kind("Club", &CLUB, "s"),
        kind("Other", &OTHER, "t"),
    ];
    ObjectHost::new(store, kinds).unwrap()
}

pub(crate) fn who(n: u8) -> Reference {
    person(n)
}

fn by(n: u8) -> PersonRef {
    PersonRef {
        id: person(n),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

/// A group of `kind` owned by person `n`.
pub(crate) async fn make(h: &ObjectHost, kind: &str, n: u8) -> ObjectId {
    let v = me(n);
    let g = v.write().unwrap();
    let given = [("title".to_owned(), "g".to_owned())];
    h.group_create(kind, &given, &g, T0).await.unwrap().id
}

/// Person `p` asks to join `group` and its owner `owner` takes them in.
pub(crate) async fn join(h: &ObjectHost, kind: &str, group: ObjectId, owner: u8, p: u8) {
    join_by(h, kind, group, owner, p).await.unwrap();
}

/// Person `p` consents to join `group` and person `adder` tries to take them in; the answer is the result of the word.
pub(crate) async fn join_by(
    h: &ObjectHost,
    kind: &str,
    group: ObjectId,
    adder: u8,
    p: u8,
) -> Result<crate::host::Created, Refusal> {
    let (spec, g) = h.group_of_kind(kind).unwrap();
    h.group_tables(T0).await.unwrap();
    let rev = h.group_state(&spec, &g, group).await.unwrap().0;
    let unit = Unit {
        object: group,
        put: Put::Update {
            expect: Revision::from_number(rev).unwrap(),
            name: None,
        },
        activity: Kind::Update,
        actor: &by(p),
        now: T0,
        rows: vec![crate::group_tables::consent_row(
            fs_core_objects_store::new_id(T0).unwrap(),
            group,
            &by(p),
            "join-request",
            &by(p),
            T0,
        )],
        changes: Vec::new(),
        stamp: Stamp::default(),
        requires: vec![Require {
            field: "record".to_owned(),
            object: group,
            kind,
            need: Need::Live,
            owner: None,
            any_of: Vec::new(),
            revision: None,
        }],
        readings: Vec::new(),
        removes: Vec::new(),
    };
    put_and_log(&h.store, &unit).await.unwrap();
    let v = me(adder);
    let w = v.write().unwrap();
    h.group_member_add(kind, group, &person(p), &w, T0 + 1)
        .await
}

/// Person `n` sets `managers` (of `mkind`) as the managers group of `group` of `kind`; the answer is the revision or the refusal code.
pub(crate) async fn set(
    h: &ObjectHost,
    n: u8,
    (kind, group): (&str, ObjectId),
    (mkind, managers): (&str, ObjectId),
    allow_self: bool,
) -> Result<u64, String> {
    let v = me(n);
    let w = v.write().unwrap();
    let m = GroupAt {
        kind: mkind,
        id: managers,
    };
    h.group_managers_set(kind, group, m, allow_self, &w, T0 + 2)
        .await
        .map(|c| c.revision)
        .map_err(|e| e.code().to_owned())
}

/// Whether person `p` may manage `group` of `kind` (the rule over the rights of one read).
pub(crate) async fn may(h: &ObjectHost, kind: &str, group: ObjectId, p: u8) -> bool {
    h.group_may_manage(kind, group, &person(p))
        .await
        .unwrap()
        .may
}

/// Puts `group` of `kind` in the trash, as its owner `n`.
pub(crate) async fn trash(h: &ObjectHost, kind: &str, group: ObjectId, n: u8) {
    let (spec, g) = h.group_of_kind(kind).unwrap();
    let rev = h.group_state(&spec, &g, group).await.unwrap().0;
    let v = me(n);
    let w = v.write().unwrap();
    h.delete(kind, group, rev, &w, T0 + 3).await.unwrap();
}

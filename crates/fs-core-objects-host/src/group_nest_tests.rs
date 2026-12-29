//! Nests and lists of groups (H2): the cycle guard, the depth, one relation per pair, the approval, the release by either end, and the
//! two races the guard exists for (crossing nests; two chains that together are too deep), planned and written by hand.
//!
//! Pattern: Test double by hand - the approval rows are written with the row builder, as the flow that stores them is another head.

#![allow(clippy::many_single_char_names)]

use crate::support::{me, person};
use crate::{GroupSpec, KindData, ObjectHost};
use fs_core_objects_store::log::Kind;
use fs_core_objects_store::spec::Logical::{Enum, Ref, Text};
use fs_core_objects_store::{
    Col, Domain, Need, Put, Require, Stamp, Store, Table, Unit, put_and_log,
};
use fs_core_value::{ObjectId, PartyKind, PersonRef, Revision};

const T0: i64 = 1_794_823_200_000;
const GROUP: Table = Table {
    name: "grn_group",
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
};
const DOMAIN: Domain = Domain::new(
    "grn",
    "grn",
    &[GROUP],
    &[fs_core_objects_store::Step::Create(&[GROUP])],
);

pub(crate) fn kind(depth: u8) -> KindData {
    KindData::new("Circle", &GROUP, "title")
        .group(GroupSpec::new("origin", "external").with_max_depth(depth))
}

pub(crate) async fn host(depth: u8) -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    ObjectHost::new(store, vec![kind(depth)]).unwrap()
}

pub(crate) async fn circle(h: &ObjectHost, who: u8) -> ObjectId {
    let v = me(who);
    let g = v.write().unwrap();
    let given = [("title".to_owned(), "c".to_owned())];
    h.group_create("Circle", &given, &g, T0).await.unwrap().id
}

pub(crate) fn who(n: u8) -> PersonRef {
    PersonRef {
        id: person(n),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

/// The approval of the holder's side, as the nesting flow will leave it.
pub(crate) async fn approve(h: &ObjectHost, holder: ObjectId, held: ObjectId, by: u8) {
    let asked = h.kind("Circle").unwrap();
    let maker = h
        .group_state(&asked, &kind(8).group.unwrap(), held)
        .await
        .map_or_else(
            |_| who(by),
            |s| PersonRef {
                id: fs_core_value::Reference::parse(&s.1).unwrap(),
                ..who(by)
            },
        );
    approve_as(h, holder, held, &who(by), &maker).await;
}

/// The approval row of `approver`, as the side that asked (`maker`) left it.
pub(crate) async fn approve_as(
    h: &ObjectHost,
    holder: ObjectId,
    held: ObjectId,
    approver: &PersonRef,
    maker: &PersonRef,
) {
    h.group_tables(T0).await.unwrap();
    let c = h.store.begin().await.unwrap();
    c.exec(
        "DELETE FROM fs_group_approval WHERE object = ? AND held = ?",
        vec![
            fs_core_objects_store::codec::id_value(holder),
            fs_core_objects_store::codec::id_value(held),
        ],
    )
    .await
    .unwrap();
    c.finish(Ok(())).await.unwrap();
    let owner = who(1);
    let rev = h
        .group_state(&h.kind("Circle").unwrap(), &kind(8).group.unwrap(), holder)
        .await
        .unwrap()
        .0;
    let unit = Unit {
        object: holder,
        put: Put::Update {
            expect: Revision::from_number(rev).unwrap(),
            name: None,
        },
        activity: Kind::Update,
        actor: &owner,
        now: T0,
        rows: vec![crate::group_tables::approval_row(
            fs_core_objects_store::new_id(T0).unwrap(),
            holder,
            held,
            "bottom-up",
            approver,
            maker,
            T0,
        )],
        changes: Vec::new(),
        stamp: Stamp::default(),
        requires: vec![Require {
            field: "record".to_owned(),
            object: holder,
            kind: "Circle",
            need: Need::Live,
            owner: None,
            any_of: Vec::new(),
            revision: None,
        }],
        readings: Vec::new(),
        removes: Vec::new(),
    };
    put_and_log(&h.store, &unit).await.unwrap();
}

pub(crate) async fn nest(
    h: &ObjectHost,
    n: u8,
    holder: ObjectId,
    held: ObjectId,
) -> Result<u64, String> {
    approve(h, holder, held, n).await;
    let v = me(n);
    let g = v.write().unwrap();
    h.group_nest("Circle", holder, "Circle", held, &g, T0 + 1)
        .await
        .map(|c| c.revision)
        .map_err(|e| e.code().to_owned())
}

pub(crate) fn err(code: &str) -> Result<u64, String> {
    Err(code.to_owned())
}

#[tokio::test]
async fn a_nest_needs_the_stored_approval_and_the_owner_of_the_holder() {
    let h = host(8).await;
    let (a, b) = (circle(&h, 1).await, circle(&h, 2).await);
    let v = me(1);
    let g = v.write().unwrap();
    let r = h.group_nest("Circle", a, "Circle", b, &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "approval-missing");
    assert_eq!(nest(&h, 1, a, b).await, Ok(3));
    approve(&h, a, b, 1).await;
    let v2 = me(2);
    let g2 = v2.write().unwrap();
    let r = h.group_nest("Circle", a, "Circle", b, &g2, T0).await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
}

#[tokio::test]
async fn a_group_cannot_be_nested_below_itself() {
    let h = host(8).await;
    let (a, b, c) = (
        circle(&h, 1).await,
        circle(&h, 1).await,
        circle(&h, 1).await,
    );
    assert_eq!(nest(&h, 1, a, a).await, err("nest-cycle"));
    nest(&h, 1, a, b).await.unwrap();
    nest(&h, 1, b, c).await.unwrap();
    assert_eq!(nest(&h, 1, c, a).await, err("nest-cycle"));
    assert_eq!(nest(&h, 1, b, a).await, err("nest-cycle"));
    assert_eq!(nest(&h, 1, a, b).await, err("group-held-twice"));
}

#[tokio::test]
async fn a_nest_deeper_than_the_depth_is_refused_and_the_reason_is_told_only_to_the_owner_of_the_path()
 {
    let h = host(2).await;
    let (a, b, c, d) = (
        circle(&h, 1).await,
        circle(&h, 1).await,
        circle(&h, 1).await,
        circle(&h, 1).await,
    );
    nest(&h, 1, a, b).await.unwrap();
    nest(&h, 1, b, c).await.unwrap();
    assert_eq!(nest(&h, 1, c, d).await, err("nest-too-deep"));
    let other = circle(&h, 2).await;
    let v = me(1);
    let g = v.write().unwrap();
    approve(&h, c, other, 1).await;
    let r = h.group_nest("Circle", c, "Circle", other, &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "nest-refused");
}

#[tokio::test]
async fn a_walk_that_meets_too_many_groups_is_too_wide() {
    let limits = crate::Limits {
        max_nest_nodes: 3,
        ..crate::Limits::default()
    };
    let h = host(8).await.with_limits(limits);
    let ids = [
        circle(&h, 1).await,
        circle(&h, 1).await,
        circle(&h, 1).await,
        circle(&h, 1).await,
        circle(&h, 1).await,
    ];
    for pair in ids[..4].windows(2) {
        nest(&h, 1, pair[0], pair[1]).await.unwrap();
    }
    assert_eq!(nest(&h, 1, ids[4], ids[0]).await, err("nest-too-wide"));
}

#[tokio::test]
async fn a_pair_has_one_relation_and_lists_may_form_a_cycle() {
    let h = host(8).await;
    let (a, b, c) = (
        circle(&h, 1).await,
        circle(&h, 1).await,
        circle(&h, 1).await,
    );
    let v = me(1);
    let g = v.write().unwrap();
    let list = |x, y| h.group_list("Circle", x, "Circle", y, &g, T0 + 2);
    list(a, b).await.unwrap();
    list(b, c).await.unwrap();
    list(c, a).await.unwrap();
    assert_eq!(list(b, a).await.unwrap_err().code(), "group-held-twice");
    assert_eq!(nest(&h, 1, a, b).await, err("group-held-twice"));
    h.group_unlist("Circle", a, "Circle", b, &g, T0 + 3)
        .await
        .unwrap();
    assert!(nest(&h, 1, a, b).await.is_ok());
}

#[tokio::test]
async fn either_owner_releases_a_nest_and_nobody_else() {
    let h = host(8).await;
    let (a, b) = (circle(&h, 1).await, circle(&h, 2).await);
    nest(&h, 1, a, b).await.unwrap();
    let release = |n: u8| {
        let (h, v) = (&h, me(n));
        async move {
            let g = v.write().unwrap();
            h.group_release("Circle", a, "Circle", b, &g, T0 + 5)
                .await
                .map_err(|e| e.code().to_owned())
        }
    };
    assert_eq!(release(3).await.unwrap_err(), "record-unseen");
    release(2).await.unwrap();
    assert_eq!(release(1).await.unwrap_err(), "not-nested");
    assert_eq!(nest(&h, 2, b, a).await, Ok(3));
}

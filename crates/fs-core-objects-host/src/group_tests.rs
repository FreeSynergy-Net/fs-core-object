//! The people of a group: the rows of the group words (H1). The consent rows are written with the row builder, as the flow that makes
//! them (an invitation, a request to join) is another head.
//!
//! Pattern: Test double by hand - a consent row is written by a unit built here.

#![allow(clippy::many_single_char_names)]

use crate::support::{call, me, person};
use crate::{GroupSpec, KindData, ObjectHost};
use fs_connection_local_contract::Acting;
use fs_core_objects_store::codec::id_value;
use fs_core_objects_store::spec::Logical::{Enum, Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};
use fs_core_value::{ObjectId, Reference};

const T0: i64 = 1_794_823_200_000;
const GROUP: Table = Table {
    name: "grp_group",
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
const DOMAIN: Domain = Domain::new("grp", "grp", &[GROUP], &[Step::Create(&[GROUP])]);

fn kind() -> KindData {
    KindData::new("Circle", &GROUP, "title").group(GroupSpec::new("origin", "external"))
}

async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    ObjectHost::new(store, vec![kind()]).unwrap()
}

fn title(t: &str) -> Vec<(String, String)> {
    vec![("title".to_owned(), t.to_owned())]
}

async fn circle(h: &ObjectHost, who: u8) -> ObjectId {
    let v = me(who);
    let g = v.write().unwrap();
    h.group_create("Circle", &title("Friends"), &g, T0)
        .await
        .unwrap()
        .id
}

/// A pending consent of `p`, as the invitation flow will leave it: one unit on the group with the consent row (the row builder is the
/// contract of that flow).
pub(crate) async fn consent(h: &ObjectHost, group: ObjectId, p: &Reference) {
    consent_by(h, group, p, p, "join-request").await;
}

/// A pending consent of `p` that `maker` stored, with the word `via`.
async fn consent_by(h: &ObjectHost, group: ObjectId, p: &Reference, maker: &Reference, via: &str) {
    use fs_core_objects_store::log::Kind;
    use fs_core_objects_store::{Need, Put, Require, Stamp, Unit, put_and_log};
    use fs_core_value::{PartyKind, PersonRef, Revision};
    h.group_tables(T0).await.unwrap();
    let by = PersonRef {
        id: maker.clone(),
        kind: PartyKind::Person,
        frozen_copy: None,
    };
    let who = PersonRef {
        id: p.clone(),
        ..by.clone()
    };
    let rev = h
        .group_state(&h.kind("Circle").unwrap(), &kind().group.unwrap(), group)
        .await
        .unwrap()
        .0;
    let unit = Unit {
        object: group,
        put: Put::Update {
            expect: Revision::from_number(rev).unwrap(),
            name: None,
        },
        activity: Kind::Update,
        actor: &by,
        now: T0,
        rows: vec![crate::group_tables::consent_row(
            fs_core_objects_store::new_id(T0).unwrap(),
            group,
            &who,
            via,
            &by,
            T0,
        )],
        changes: Vec::new(),
        stamp: Stamp::default(),
        requires: vec![Require {
            field: "record".to_owned(),
            object: group,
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

async fn add(h: &ObjectHost, who: u8, group: ObjectId, p: &Reference) -> Result<u64, String> {
    let v = me(who);
    let g = v.write().unwrap();
    h.group_member_add("Circle", group, p, &g, T0 + 1)
        .await
        .map(|c| c.revision)
        .map_err(|e| {
            if let crate::Refusal::Invalid(p) = &e {
                format!("{p:?}")
            } else {
                e.code().to_owned()
            }
        })
}

async fn people(h: &ObjectHost, group: ObjectId) -> Vec<Reference> {
    let page = h
        .group_members("Circle", group, None, 50, &me(1))
        .await
        .unwrap();
    page.persons.into_iter().map(|p| p.person).collect()
}

#[tokio::test]
async fn a_person_enters_only_with_a_consent_and_the_consent_is_used_up() {
    let h = host().await;
    let g = circle(&h, 1).await;
    let p = person(2);
    assert_eq!(add(&h, 1, g, &p).await, Err("consent-missing".to_owned()));
    consent(&h, g, &p).await;
    assert_eq!(add(&h, 1, g, &p).await, Ok(3));
    assert_eq!(people(&h, g).await, vec![p.clone()]);
    assert_eq!(add(&h, 1, g, &p).await, Err("already-member".to_owned()));
    let v = me(1);
    let w = v.write().unwrap();
    h.group_member_remove("Circle", g, &p, &w, T0 + 2)
        .await
        .unwrap();
    assert_eq!(add(&h, 1, g, &p).await, Err("consent-missing".to_owned()));
}

#[tokio::test]
async fn only_the_owner_writes_the_people_and_another_person_sees_no_group() {
    let h = host().await;
    let g = circle(&h, 1).await;
    let p = person(3);
    consent(&h, g, &p).await;
    assert_eq!(add(&h, 2, g, &p).await, Err("record-unseen".to_owned()));
    let v = me(2);
    let w = v.write().unwrap();
    let code = |r: Result<crate::Created, crate::Refusal>| r.unwrap_err().code();
    assert_eq!(
        code(h.group_member_remove("Circle", g, &p, &w, T0).await),
        "record-unseen"
    );
    let r = h.group_members("Circle", g, None, 10, &v).await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
}

#[tokio::test]
async fn a_person_leaves_by_their_own_act_and_nobody_leaves_for_another() {
    let h = host().await;
    let g = circle(&h, 1).await;
    let p = person(2);
    consent(&h, g, &p).await;
    add(&h, 1, g, &p).await.unwrap();
    let v3 = me(3);
    let w3 = v3.write().unwrap();
    let r = h.group_leave("Circle", g, &w3, T0 + 2).await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
    let v2 = me(2);
    let w2 = v2.write().unwrap();
    h.group_leave("Circle", g, &w2, T0 + 3).await.unwrap();
    assert_eq!(people(&h, g).await, Vec::<Reference>::new());
}

#[tokio::test]
async fn an_edge_is_an_update_of_the_group_in_the_log_with_the_person_as_row_key() {
    let h = host().await;
    let g = circle(&h, 1).await;
    let p = person(2);
    consent(&h, g, &p).await;
    add(&h, 1, g, &p).await.unwrap();
    let page = h.feed(g, &me(1), None, 10).await.unwrap();
    let last = page.entries.last().unwrap();
    assert_eq!(last.kind, "Update");
    assert_eq!(last.changes[0].field, "person");
    assert_eq!(
        last.changes[0].row_key.as_deref(),
        Some(p.canonical().as_str())
    );
    assert!(last.changes[0].old.is_none() && last.changes[0].new.is_some());
}

#[tokio::test]
async fn the_host_columns_are_read_only_and_a_mirrored_group_takes_no_person_word() {
    let h = host().await;
    let v = me(1);
    let w = v.write().unwrap();
    let mut given = title("x");
    given.push(("origin".to_owned(), "mirrored".to_owned()));
    let r = h.group_create("Circle", &given, &w, T0).await;
    assert_eq!(r.unwrap_err().code(), "field-read-only");
    let r = h.create("Circle", &title("x"), &w, T0).await;
    assert!(r.is_err());
    let g = circle(&h, 1).await;
    let c = h.store.begin().await.unwrap();
    c.exec("UPDATE grp_group SET origin = 'mirrored'", Vec::new())
        .await
        .unwrap();
    c.finish(Ok(())).await.unwrap();
    let p = person(2);
    consent(&h, g, &p).await;
    assert_eq!(add(&h, 1, g, &p).await, Err("group-mirrored".to_owned()));
}

#[tokio::test]
async fn a_purged_group_takes_its_people_and_an_ai_writes_nothing() {
    let h = host().await;
    let g = circle(&h, 1).await;
    let p = person(2);
    consent(&h, g, &p).await;
    add(&h, 1, g, &p).await.unwrap();
    let ai = call(1, Acting::Ai, None, true);
    let w = ai.write().unwrap();
    let r = h.group_member_add("Circle", g, &p, &w, T0).await;
    assert_eq!(r.unwrap_err().code(), "actor-not-a-person");
    let c = h.store.begin().await.unwrap();
    c.exec("DELETE FROM objects WHERE id = ?", vec![id_value(g)])
        .await
        .unwrap();
    c.finish(Ok(())).await.unwrap();
    let c = h.store.read().await;
    let rows = c
        .query("SELECT 1 FROM fs_group_person", Vec::new())
        .await
        .unwrap();
    assert_eq!(rows.len(), 0);
}

#[tokio::test]
async fn a_kind_of_groups_names_its_columns_and_a_depth_in_range() {
    let wrong = KindData::new("Circle", &GROUP, "title").group(GroupSpec::new("title", "external"));
    assert_eq!(
        crate::check_kinds(&[wrong]).unwrap_err().code(),
        "not-a-group"
    );
    for depth in [0, 65] {
        let k = KindData::new("Circle", &GROUP, "title")
            .group(GroupSpec::new("origin", "external").with_max_depth(depth));
        assert_eq!(
            crate::check_kinds(&[k]).unwrap_err().code(),
            "group-depth-invalid"
        );
    }
    let ok = KindData::new("Circle", &GROUP, "title")
        .group(GroupSpec::new("origin", "external").with_max_depth(64));
    crate::check_kinds(&[ok]).unwrap();
}

#[tokio::test]
async fn an_invitation_the_owner_stored_does_not_take_the_person_in() {
    let h = host().await;
    let g = circle(&h, 1).await;
    let p = person(2);
    consent_by(&h, g, &p, &person(1), "invitation").await;
    assert_eq!(add(&h, 1, g, &p).await, Err("consent-missing".to_owned()));
}

#[tokio::test]
async fn a_stranger_learns_nothing_of_a_mirrored_group_by_leaving_it() {
    let h = host().await;
    let g = circle(&h, 1).await;
    let c = h.store.begin().await.unwrap();
    c.exec("UPDATE grp_group SET origin = 'mirrored'", Vec::new())
        .await
        .unwrap();
    c.finish(Ok(())).await.unwrap();
    let v = me(3);
    let w = v.write().unwrap();
    let r = h.group_leave("Circle", g, &w, T0).await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
}

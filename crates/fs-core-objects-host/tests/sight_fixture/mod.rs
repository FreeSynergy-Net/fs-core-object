//! The fixture of the rows of the `sees` list: a groups sheet (person, group, membership) and a vault sheet (shelf, photo).

#![allow(dead_code, unused_imports)]

use crate::support::{As, call_as};
use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_core_value::Reference;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};

pub const T0: i64 = 1_794_823_200_000;
pub const NOW: i64 = T0 + 1_000_000;

pub fn kind(name: &str, fields: Vec<FieldData>) -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: name.into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields,
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        sees: Vec::new(),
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
        unique: Vec::new(),
    }
}

pub fn title() -> FieldData {
    FieldData::required("title", FieldType::Text)
}

pub fn groups_sheet() -> Vec<KindSource> {
    let group = kind("Group", vec![title()]);
    let mut person = kind("Person", vec![title()]);
    person.sees = vec![Sees::Shared];
    let mut membership = kind(
        "Membership",
        vec![
            title(),
            FieldData::required("in-group", FieldType::Ref),
            FieldData::required("member", FieldType::Ref),
            FieldData::required("since", FieldType::Utc),
            FieldData::optional("until", FieldType::Utc),
        ],
    );
    // the rows come only from the words of the groups module: no generic create
    membership.sets = vec![WordSet::Read, WordSet::Trash];
    membership.refs = vec![
        ("in-group".into(), "Group".into()),
        ("member".into(), "Person".into()),
    ];
    vec![group, person, membership]
}

pub fn via(module: Option<&str>) -> Sees {
    Sees::Via {
        module: module.map(str::to_owned),
        membership: "Membership".into(),
        link: "in-group".into(),
        who: "member".into(),
        on: Some("circle".into()),
        at: None,
        from: Some("since".into()),
        until: Some("until".into()),
        unless: None,
        holder: Some(fs_format_fsp::Holder::Human),
    }
}

pub fn shelf_sheet(sees: Vec<Sees>) -> Vec<KindSource> {
    let mut shelf = kind(
        "Shelf",
        vec![
            title(),
            FieldData::optional("open", FieldType::Bool),
            FieldData::optional("circle", FieldType::Ref),
        ],
    );
    shelf.refs = vec![("circle".into(), "Group".into())];
    shelf.sees = sees;
    let mut photo = kind(
        "Photo",
        vec![title(), FieldData::required("shelf", FieldType::Ref)],
    );
    photo.refs = vec![("shelf".into(), "Shelf".into())];
    photo.read_only = vec!["shelf".into()];
    photo.word_written = vec!["shelf".into()];
    photo.follows = Some("shelf".into());
    vec![shelf, photo]
}

pub fn row(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

/// A host with the groups sheet registered and the clock at `NOW`.
pub async fn host(
    sees: Vec<Sees>,
) -> (
    ObjectHost,
    fs_core_objects_host::ModuleKey,
    fs_core_objects_host::ModuleKey,
) {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
    .with_clock(|| NOW);
    let gkey = h
        .register_module("groups", &groups_sheet(), &[], &[], 0)
        .await
        .unwrap();
    let key = h
        .register_module("vault", &shelf_sheet(sees), &[], &[], 0)
        .await
        .unwrap();
    (h, key, gkey)
}

/// A caller whose person id is the id of a `Person` object that person 9 made.
pub async fn person(
    h: &ObjectHost,
    name: &str,
    at: i64,
) -> (fs_core_value::ObjectId, fs_door_client::Verified) {
    let made = h
        .create_as("Person", &row(&[("title", name)]), 9, at)
        .await
        .unwrap();
    let who = Reference::parse(&format!("urn:uuid:{}", made.id)).unwrap();
    (made.id, call_as(who))
}

pub async fn seen(h: &ObjectHost, kind: &str, by: &fs_door_client::Verified) -> usize {
    h.list(kind, by, None, 20).await.unwrap().records.len()
}

/// A host with the groups and the vault sheet, the owner's group, shelf (named by the group) and photo, and two persons without a membership.
pub struct World {
    pub h: ObjectHost,
    pub gkey: fs_core_objects_host::ModuleKey,
    pub g: fs_door_client::Verified,
    pub group: fs_core_objects_host::Created,
    pub shelf: fs_core_objects_host::Created,
    pub photo: fs_core_objects_host::Created,
    pub ann_id: fs_core_value::ObjectId,
    pub ann: fs_door_client::Verified,
    pub bob: fs_door_client::Verified,
}

pub async fn world(sees: Vec<Sees>) -> World {
    let (h, key, gkey) = host(sees).await;
    let g = crate::support::me(1);
    let w = g.write().unwrap();
    let group = h
        .create("Group", &row(&[("title", "g")]), &w, T0)
        .await
        .unwrap();
    let on = group.id.to_string();
    let shelf = h
        .create(
            "Shelf",
            &row(&[("title", "s"), ("circle", &on)]),
            &w,
            T0 + 1,
        )
        .await
        .unwrap();
    let given = row(&[("title", "p"), ("shelf", &shelf.id.to_string())]);
    let photo = h
        .module_write_create("Photo", &key, &given, &w, T0 + 2)
        .await
        .unwrap();
    let (ann_id, ann) = person(&h, "ann", T0 + 3).await;
    let (_bob_id, bob) = person(&h, "bob", T0 + 4).await;
    World {
        h,
        gkey,
        g,
        group,
        shelf,
        photo,
        ann_id,
        ann,
        bob,
    }
}

/// The row of a membership of `who` in the group `group` from `from` (milliseconds) to `until`, if there is an end.
pub fn member_row(group: &str, who: &str, from: i64, until: Option<i64>) -> Vec<(String, String)> {
    let mut r = row(&[
        ("title", "m"),
        ("in-group", group),
        ("member", who),
        ("since", &from.to_string()),
    ]);
    if let Some(u) = until {
        r.push(("until".into(), u.to_string()));
    }
    r
}

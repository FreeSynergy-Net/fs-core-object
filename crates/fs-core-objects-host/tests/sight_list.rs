//! The `sees` list: Shared, Flag and Via are evaluated in ONE place (`Seen`), and a record that follows a storage-like parent is seen
//! exactly when the parent is. The membership kind comes from another sheet (the groups module), registered first.

mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_core_value::Reference;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};
use support::{As, call_as, me};

const T0: i64 = 1_794_823_200_000;
const NOW: i64 = T0 + 1_000_000;

fn kind(name: &str, fields: Vec<FieldData>) -> KindSource {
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

fn title() -> FieldData {
    FieldData::required("title", FieldType::Text)
}

fn groups_sheet() -> Vec<KindSource> {
    let group = kind("Group", vec![title()]);
    let mut person = kind("Person", vec![title()]);
    person.sees = vec![Sees::Shared];
    let mut membership = kind(
        "Membership",
        vec![
            title(),
            FieldData::required("circle", FieldType::Ref),
            FieldData::required("member", FieldType::Ref),
            FieldData::required("joined", FieldType::Utc),
            FieldData::optional("until", FieldType::Utc),
        ],
    );
    membership.refs = vec![
        ("circle".into(), "Group".into()),
        ("member".into(), "Person".into()),
    ];
    vec![group, person, membership]
}

fn via(module: Option<&str>) -> Sees {
    Sees::Via {
        module: module.map(str::to_owned),
        membership: "Membership".into(),
        link: "circle".into(),
        who: "member".into(),
        on: Some("circle".into()),
        at: None,
        from: Some("joined".into()),
        until: Some("until".into()),
        unless: None,
        holder: Some(fs_format_fsp::Holder::Human),
    }
}

fn shelf_sheet(sees: Vec<Sees>) -> Vec<KindSource> {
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

fn row(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

/// A host with the groups sheet registered and the clock at `NOW`.
async fn host(sees: Vec<Sees>) -> (ObjectHost, fs_core_objects_host::ModuleKey) {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
    .with_clock(|| NOW);
    h.register_module("groups", &groups_sheet(), &[], &[], 0)
        .await
        .unwrap();
    let key = h
        .register_module("vault", &shelf_sheet(sees), &[], &[], 0)
        .await
        .unwrap();
    (h, key)
}

/// A caller whose person id is the id of a `Person` object that person 9 made.
async fn person(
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

async fn seen(h: &ObjectHost, kind: &str, by: &fs_door_client::Verified) -> usize {
    h.list(kind, by, None, 20).await.unwrap().records.len()
}

#[tokio::test]
async fn the_owner_only_default_and_the_flag_entry() {
    let (h, _) = host(vec![Sees::Flag("open".into())]).await;
    let shut = h
        .create_as("Shelf", &row(&[("title", "s")]), 1, T0)
        .await
        .unwrap();
    assert_eq!(
        h.list_as("Shelf", 1, None, 10).await.unwrap().records.len(),
        1
    );
    assert_eq!(
        h.list_as("Shelf", 2, None, 10).await.unwrap().records.len(),
        0,
        "unflagged: owner only"
    );
    let open = h
        .create_as(
            "Shelf",
            &row(&[("title", "o"), ("open", "true")]),
            1,
            T0 + 1,
        )
        .await
        .unwrap();
    assert_eq!(
        h.list_as("Shelf", 2, None, 10).await.unwrap().records.len(),
        1,
        "flagged: every person"
    );
    assert_ne!(shut.id, open.id);
}

#[tokio::test]
async fn a_member_in_force_sees_the_shelf_and_what_follows_it() {
    let (h, key) = host(vec![Sees::Flag("open".into()), via(Some("groups"))]).await;
    let g = me(1);
    let w = g.write().unwrap();
    let group = h
        .create("Group", &row(&[("title", "g")]), &w, T0)
        .await
        .unwrap();
    let shelf = h
        .create(
            "Shelf",
            &row(&[("title", "s"), ("circle", &group.id.to_string())]),
            &w,
            T0 + 1,
        )
        .await
        .unwrap();
    let photo = h
        .module_write_create(
            "Photo",
            &key,
            &row(&[("title", "p"), ("shelf", &shelf.id.to_string())]),
            &w,
            T0 + 2,
        )
        .await
        .unwrap();
    let (ann_id, ann) = person(&h, "ann", T0 + 3).await;
    let (_bob_id, bob) = person(&h, "bob", T0 + 4).await;
    assert_eq!(seen(&h, "Shelf", &ann).await, 0, "no membership yet");
    let member = |who: &str, from: i64, until: Option<i64>| {
        let mut r = row(&[
            ("title", "m"),
            ("circle", &group.id.to_string()),
            ("member", who),
            ("joined", &from.to_string()),
        ]);
        if let Some(u) = until {
            r.push(("until".into(), u.to_string()));
        }
        r
    };
    let m = h
        .create(
            "Membership",
            &member(&ann_id.to_string(), T0, None),
            &w,
            T0 + 5,
        )
        .await
        .unwrap();
    assert_eq!(seen(&h, "Shelf", &ann).await, 1, "an open stay");
    // `follows` only NARROWS: until the format has a `Parent` entry (card) a member does not see the owner's photo yet.
    assert_eq!(seen(&h, "Photo", &ann).await, 0);
    assert_eq!(
        seen(&h, "Photo", &g).await,
        1,
        "the owner sees it while the shelf is seen"
    );
    assert_eq!(
        seen(&h, "Shelf", &bob).await,
        0,
        "a person without a membership sees nothing"
    );
    assert_eq!(
        h.get("Photo", photo.id, &bob).await.unwrap_err().code(),
        "record-unseen"
    );
    // the stay ended, begins later, or the membership is in the trash: no sight
    h.update(
        "Membership",
        m.id,
        m.revision,
        &row(&[("until", &(NOW - 1).to_string())]),
        &w,
        T0 + 6,
    )
    .await
    .unwrap();
    assert_eq!(seen(&h, "Shelf", &ann).await, 0, "the stay ended");
    let later = h
        .create(
            "Membership",
            &member(&ann_id.to_string(), NOW + 10, None),
            &w,
            T0 + 7,
        )
        .await
        .unwrap();
    assert_eq!(seen(&h, "Shelf", &ann).await, 0, "the stay begins later");
    h.delete("Membership", later.id, later.revision, &w, T0 + 8)
        .await
        .unwrap();
    let live = h
        .create(
            "Membership",
            &member(&ann_id.to_string(), T0, Some(NOW + 10)),
            &w,
            T0 + 9,
        )
        .await
        .unwrap();
    assert_eq!(
        seen(&h, "Shelf", &ann).await,
        1,
        "an end in the future still counts"
    );
    h.delete("Membership", live.id, live.revision, &w, T0 + 10)
        .await
        .unwrap();
    assert_eq!(
        seen(&h, "Shelf", &ann).await,
        0,
        "a membership in the trash gives no sight"
    );
}

#[tokio::test]
async fn a_trashed_shelf_hides_what_follows_it_from_a_member() {
    let (h, key) = host(vec![via(Some("groups"))]).await;
    let g = me(1);
    let w = g.write().unwrap();
    let group = h
        .create("Group", &row(&[("title", "g")]), &w, T0)
        .await
        .unwrap();
    let shelf = h
        .create(
            "Shelf",
            &row(&[("title", "s"), ("circle", &group.id.to_string())]),
            &w,
            T0 + 1,
        )
        .await
        .unwrap();
    h.module_write_create(
        "Photo",
        &key,
        &row(&[("title", "p"), ("shelf", &shelf.id.to_string())]),
        &w,
        T0 + 2,
    )
    .await
    .unwrap();
    let (ann_id, ann) = person(&h, "ann", T0 + 3).await;
    h.create(
        "Membership",
        &row(&[
            ("title", "m"),
            ("circle", &group.id.to_string()),
            ("member", &ann_id.to_string()),
            ("joined", &T0.to_string()),
        ]),
        &w,
        T0 + 4,
    )
    .await
    .unwrap();
    assert_eq!(seen(&h, "Photo", &g).await, 1);
    h.delete("Shelf", shelf.id, shelf.revision, &w, T0 + 5)
        .await
        .unwrap();
    assert_eq!(seen(&h, "Shelf", &ann).await, 0);
    assert_eq!(
        seen(&h, "Photo", &g).await,
        0,
        "a trashed shelf hides its photos, also from the owner"
    );
}

#[tokio::test]
async fn a_via_whose_membership_kind_is_not_served_is_refused() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    // the groups sheet without its membership kind
    let mut only = groups_sheet();
    only.truncate(2);
    h.register_module("groups", &only, &[], &[], 0)
        .await
        .unwrap();
    let r = h
        .register_module(
            "vault",
            &shelf_sheet(vec![via(Some("groups"))]),
            &[],
            &[],
            0,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "sees-via-wrong");
}

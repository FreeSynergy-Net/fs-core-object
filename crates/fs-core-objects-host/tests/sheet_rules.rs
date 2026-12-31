//! What a module's sheet says about its kinds, carried by the host: the word sets it offers and who sees a record beyond the owner.
//! A shape the host does not evaluate yet (`Native`, `Flag`) fails closed: the generic words serve the owner only, never wider.

mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};
use support::{As, me};

const T0: i64 = 1_794_823_200_000;

fn fields(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

async fn empty_host() -> ObjectHost {
    ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
}

/// A kind with a title and an optional reference, offering `sets`, seen as `sees`.
fn kind(name: &str, offered: &[WordSet], shape: Vec<Sees>, refers_to: Option<&str>) -> KindSource {
    let mut fields = vec![
        FieldData::required("title", FieldType::Text),
        FieldData::optional("published", FieldType::Bool),
    ];
    let mut refs = vec![];
    if let Some(target) = refers_to {
        fields.push(FieldData::optional("other", FieldType::Ref));
        refs.push(("other".to_owned(), target.to_owned()));
    }
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: name.into(),
        key: name.to_lowercase(),
        version: 1,
        title: "title".into(),
        label: None,
        fields,
        parts: vec![],
        refs,
        read_only: vec![],
        sees: shape,
        sets: offered.to_vec(),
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

fn all() -> Vec<WordSet> {
    vec![
        WordSet::Records,
        WordSet::Trash,
        WordSet::Versions,
        WordSet::Read,
    ]
}

#[tokio::test]
async fn a_word_the_sheet_does_not_offer_is_refused_and_the_offered_ones_work() {
    let h = empty_host().await;
    h.register_module(
        "reading",
        &[kind("Reading", &[WordSet::Read], Vec::new(), None)],
        &[],
        &[],
        0,
    )
    .await
    .unwrap();
    h.register_module(
        "writing",
        &[kind("Writing", &[WordSet::Records], Vec::new(), None)],
        &[],
        &[],
        0,
    )
    .await
    .unwrap();
    // reads only: create is not offered, list is
    let made = h
        .create_as("Reading", &fields(&[("title", "x")]), 1, T0)
        .await;
    assert_eq!(made.unwrap_err().code(), "word-not-offered");
    assert_eq!(
        h.list_as("Reading", 1, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        0
    );
    // records without the trash set: create and list work, delete and restore are not offered
    let w = h
        .create_as("Writing", &fields(&[("title", "x")]), 1, T0)
        .await
        .unwrap();
    let owner = me(1);
    let grant = owner.write().unwrap();
    let gone = h.delete("Writing", w.id, 1, &grant, T0).await;
    assert_eq!(gone.unwrap_err().code(), "word-not-offered");
    let back = h.restore("Writing", w.id, &grant, T0).await;
    assert_eq!(back.unwrap_err().code(), "word-not-offered");
    assert_eq!(
        h.list_as("Writing", 1, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        1
    );
}

#[tokio::test]
async fn a_shape_the_host_does_not_evaluate_serves_the_owner_only() {
    for (name, sees) in [
        ("Native", vec![Sees::Native]),
        ("Flagged", vec![Sees::Flag("published".into())]),
        (
            "Via",
            vec![Sees::Via {
                module: None,
                membership: "Membership".into(),
                link: "conversation".into(),
                who: "person".into(),
                on: Some("context".into()),
                at: None,
                from: None,
                until: None,
                unless: None,
                holder: None,
            }],
        ),
    ] {
        let h = empty_host().await;
        h.register_module("seen", &[kind(name, &all(), sees, None)], &[], &[], 0)
            .await
            .unwrap();
        // the record is even marked published by its owner: the generic list still shows it to the owner only
        let made = h
            .create_as(
                name,
                &fields(&[("title", "mine"), ("published", "true")]),
                1,
                T0,
            )
            .await
            .unwrap();
        assert_eq!(h.list_as(name, 1, None, 10).await.unwrap().records.len(), 1);
        assert!(
            h.list_as(name, 2, None, 10)
                .await
                .unwrap()
                .records
                .is_empty(),
            "{name}: another person sees nothing through the generic list"
        );
        // and another person cannot refer to it
        h.register_module(
            "pointing",
            &[kind("Pointing", &all(), Vec::new(), Some(name))],
            &[],
            &[],
            0,
        )
        .await
        .unwrap();
        let by_other = h
            .create_as(
                "Pointing",
                &fields(&[("title", "p"), ("other", &made.id.to_string())]),
                2,
                T0,
            )
            .await;
        assert_eq!(by_other.unwrap_err().code(), "reference-unseen", "{name}");
    }
}

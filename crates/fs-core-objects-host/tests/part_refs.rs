//! A reference column in a part: registration takes it only when the part names its target kind, and every write that sets it (create,
//! update, the item words) checks the target inside the unit like a reference of the record itself.

#![allow(clippy::many_single_char_names)]

mod support;

use fs_core_objects::Place;
use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, PartSource, Sees, WordSet};
use support::{As, me};

const T0: i64 = 1_794_823_200_000;

fn kind(name: &str, parts: Vec<PartSource>) -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: name.into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields: vec![FieldData::required("title", FieldType::Text)],
        parts,
        refs: vec![],
        read_only: vec![],
        sees: Sees::Owner,
        sets: vec![
            WordSet::Records,
            WordSet::Trash,
            WordSet::Versions,
            WordSet::Read,
        ],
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

fn cards(target: &str) -> PartSource {
    PartSource {
        name: "card".into(),
        max: 5,
        fields: vec![FieldData::optional("target", FieldType::Ref)],
        unique: vec![],
        names: vec![],
        refs: vec![("target".into(), target.into())],
        read_only: vec![],
        one_of: None,
        native_only: false,
    }
}

fn given(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

async fn host() -> ObjectHost {
    ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
}

#[tokio::test]
async fn a_part_reference_to_a_kind_nobody_serves_builds_nothing() {
    let h = host().await;
    let refused = h
        .register_module(
            "boards",
            &[kind("Board", vec![cards("Nowhere")])],
            &[],
            &[],
            0,
        )
        .await;
    assert_eq!(refused.unwrap_err().code(), "reference-target-unknown");
    assert_eq!(h.kind_version("Board"), None);
}

#[tokio::test]
async fn a_part_reference_is_checked_inside_every_write_that_sets_it() {
    let h = host().await;
    h.register_module("notes", &[kind("Note", vec![])], &[], &[], 0)
        .await
        .unwrap();
    h.register_module("boards", &[kind("Board", vec![cards("Note")])], &[], &[], 0)
        .await
        .unwrap();
    let mine = h
        .create_as("Note", &given(&[("title", "n")]), 1, T0)
        .await
        .unwrap()
        .id;
    let theirs = h
        .create_as("Note", &given(&[("title", "n")]), 2, T0)
        .await
        .unwrap()
        .id;
    let board = h
        .create_as("Board", &given(&[("title", "b")]), 1, T0)
        .await
        .unwrap()
        .id;
    // The item word: another person's note is unseen, my own is fine, a text that is no id is `value-invalid`.
    let v = me(1);
    let g = v.write().unwrap();
    let put = |target: String| {
        let g = &g;
        let h = &h;
        async move {
            h.item_put(
                "Board",
                board,
                "card",
                None,
                Place::Last,
                &given(&[("target", &target)]),
                g,
                T0 + 1,
            )
            .await
            .map(|_| ())
            .map_err(|e| e.code())
        }
    };
    assert_eq!(put(theirs.to_string()).await, Err("reference-unseen"));
    assert_eq!(put("not an id".into()).await, Err("value-invalid"));
    assert_eq!(put(mine.to_string()).await, Ok(()));
    // Create checks the same way.
    let made = h
        .create_as(
            "Board",
            &given(&[("title", "c"), ("card-1-target", &theirs.to_string())]),
            1,
            T0,
        )
        .await;
    assert_eq!(made.unwrap_err().code(), "reference-unseen");
}

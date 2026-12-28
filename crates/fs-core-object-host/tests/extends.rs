//! `extends`: a kind takes the fields of its ONE parent (a kind of its sheet or a base kind of the host), parent first; rights never inherit.

mod support;

use fs_core_contract::Acting;
use fs_core_object_host::{KindData, ObjectHost};
use fs_core_object_kit::{HeadFinder, Memory, MemoryStore};
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};
use fs_objects::Store;
use std::io::Cursor;
use std::sync::Arc;
use support::{As, call, me, run_call};

const T0: i64 = 1_794_823_200_000;

async fn host() -> ObjectHost {
    ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
}

/// A kind offering the generic records words, owner-only, extending `parents`. A kind without a parent declares the title field itself;
/// a kind with a parent takes it from there.
fn kind(name: &str, parents: &[&str], own: &[&str]) -> KindSource {
    let mut fields = if parents.is_empty() {
        vec![FieldData::required("title", FieldType::Text)]
    } else {
        vec![]
    };
    fields.extend(own.iter().map(|n| FieldData::optional(n, FieldType::Text)));
    KindSource {
        kind: name.into(),
        key: name.to_lowercase(),
        version: 1,
        ordered_in: None,
        title: "title".into(),
        label: None,
        fields,
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        word_written: vec![],
        sees: Sees::Owner,
        sets: vec![WordSet::Records],
        ai_access: AiAccess::No,
        extends: parents.iter().map(|p| (*p).to_owned()).collect(),
        forms: vec![],
        member: None,
    }
}

fn given(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[tokio::test]
async fn a_kind_takes_the_fields_of_its_parent_in_the_same_sheet_and_stays_owner_only() {
    let h = host().await;
    // `Variant` extends `Question`: the field `prompt` of the parent is a column of the child.
    let kinds = [
        kind("Question", &[], &["prompt"]),
        kind("Variant", &["Question"], &["note"]),
    ];
    h.register_module("poll", &kinds, T0).await.unwrap();
    let made = h
        .create_as(
            "Variant",
            &given(&[("title", "t"), ("prompt", "p"), ("note", "n")]),
            1,
            T0 + 1,
        )
        .await
        .expect("a field of the parent is a field of the child");
    // Rights never inherit: the kind stays owner-only, a stranger does not see it.
    let seen = h.get("Variant", made.id, &me(2)).await.unwrap_err();
    assert_eq!(seen.code(), "record-unseen");
}

#[tokio::test]
async fn two_parents_an_unknown_parent_a_cycle_and_a_redeclared_field_are_refused() {
    let h = host().await;
    let two = [
        kind("A", &[], &[]),
        kind("B", &[], &[]),
        kind("C", &["A", "B"], &[]),
    ];
    assert_eq!(
        h.register_module("m-two", &two, T0)
            .await
            .unwrap_err()
            .code(),
        "parent-many"
    );
    let unknown = [kind("C", &["Nowhere"], &[])];
    assert_eq!(
        h.register_module("m-unknown", &unknown, T0)
            .await
            .unwrap_err()
            .code(),
        "parent-unknown"
    );
    let cycle = [kind("A", &["B"], &[]), kind("B", &["A"], &[])];
    assert_eq!(
        h.register_module("m-cycle", &cycle, T0)
            .await
            .unwrap_err()
            .code(),
        "parent-cycle"
    );
    let again = [kind("A", &[], &["x"]), kind("B", &["A"], &["x"])];
    assert_eq!(
        h.register_module("m-again", &again, T0)
            .await
            .unwrap_err()
            .code(),
        "field-redeclared"
    );
}

#[tokio::test]
async fn a_kind_that_extends_the_media_base_takes_its_fields_and_the_base_reads() {
    let h = host().await;
    // The title of a picture is the `name` it takes from `CreativeWork`.
    let mut picture = kind("Picture", &["ImageObject"], &["creator"]);
    picture.title = "name".into();
    let pictures = [picture];
    h.register_module("pictures", &pictures, T0)
        .await
        .expect("the base sheet reads and Picture extends ImageObject");
}

#[tokio::test]
async fn the_title_may_come_only_from_the_parent_and_a_title_no_ancestor_has_is_refused() {
    let h = host().await;
    // (a) the child declares no title of its own: it registers, and a record takes the title of the parent.
    let from_parent = [
        kind("Question", &[], &[]),
        kind("Variant", &["Question"], &[]),
    ];
    h.register_module("poll", &from_parent, T0).await.unwrap();
    assert!(
        h.create_as("Variant", &given(&[("title", "t")]), 1, T0 + 1)
            .await
            .is_ok()
    );
    // (b) no ancestor has the title field either: refused, naming the field.
    let mut bare = kind("Bare", &[], &["note"]);
    bare.fields.retain(|f| f.name != "title");
    let none = [bare, kind("Child", &["Bare"], &[])];
    let refused = h.register_module("m-bare", &none, T0).await.unwrap_err();
    assert_eq!(refused.code(), "field-missing");
}

#[tokio::test]
async fn the_measured_fields_of_the_media_base_are_read_only_through_a_child_kind() {
    let h = host().await;
    let mut picture = kind("Picture", &["ImageObject"], &[]);
    picture.title = "name".into();
    h.register_module("pictures", &[picture], T0).await.unwrap();
    let made = h
        .create_as("Picture", &given(&[("name", "a")]), 1, T0 + 1)
        .await
        .expect("a picture with only its name is made");
    for measured in ["size", "digest", "media-type"] {
        // A person: create and update refuse the measured field.
        let created = h
            .create_as(
                "Picture",
                &given(&[("name", "b"), (measured, "1")]),
                1,
                T0 + 2,
            )
            .await
            .unwrap_err();
        assert_eq!(created.code(), "field-read-only", "create {measured}");
        let person = me(1);
        let grant = person.write().unwrap();
        let updated = h
            .update(
                "Picture",
                made.id,
                made.revision,
                &given(&[(measured, "1")]),
                &grant,
                T0 + 3,
            )
            .await
            .unwrap_err();
        assert_eq!(updated.code(), "field-read-only", "update {measured}");
        // A run of the person: the same refusal.
        let run = run_call(3, Acting::Person, 1);
        let grant = run.write().unwrap();
        let by_run = h
            .create(
                "Picture",
                &given(&[("name", "c"), (measured, "1")]),
                &grant,
                T0 + 4,
            )
            .await
            .unwrap_err();
        assert_eq!(by_run.code(), "field-read-only", "run {measured}");
        // A bot (an AI): refused too, whatever the reason.
        let bot = call(3, Acting::Ai, Some(1), true);
        let grant = bot.write().unwrap();
        assert!(
            h.create(
                "Picture",
                &given(&[("name", "d"), (measured, "1")]),
                &grant,
                T0 + 5
            )
            .await
            .is_err(),
            "bot {measured}"
        );
    }
}

#[tokio::test]
async fn a_kind_added_later_to_a_module_resolves_its_extends_too() {
    let h = host().await;
    h.register_module("poll", &[kind("Question", &[], &["prompt"])], T0)
        .await
        .unwrap();
    // A kind added to the registered module extends a base kind: its inherited fields count.
    let mut picture = kind("Picture", &["ImageObject"], &[]);
    picture.title = "name".into();
    h.add_kinds("poll", &[picture], T0 + 1)
        .await
        .expect("the added kind resolves its parent");
    // An unknown parent is refused here too.
    let none = h
        .add_kinds("poll", &[kind("Lost", &["Nowhere"], &[])], T0 + 2)
        .await;
    assert_eq!(none.unwrap_err().code(), "parent-unknown");
}

#[tokio::test]
async fn a_picture_that_extends_image_object_takes_its_bytes_and_the_host_measures_them() {
    let memory = Arc::new(Memory::default());
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
    .with_content(
        Arc::new(MemoryStore(Arc::clone(&memory))),
        Arc::new(HeadFinder),
        1_000_000,
    );
    let mut picture = kind("Picture", &["ImageObject"], &[]);
    picture.title = "name".into();
    h.register_module("pictures", &[picture], T0).await.unwrap();
    let owner = me(1);
    let grant = owner.write().unwrap();
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&[7_u8; 100]);
    let measured = h
        .store_content(&grant, Cursor::new(bytes))
        .await
        .expect("the bytes are stored and measured");
    let made = h
        .create_with_content(
            "Picture",
            &given(&[("name", "a")]),
            &measured,
            &grant,
            T0 + 1,
        )
        .await
        .expect("a picture is made with its bytes");
    let row = h.get("Picture", made.id, &owner).await.unwrap();
    let shown: Vec<String> = row.values.iter().map(|(n, v)| format!("{n}={v}")).collect();
    assert!(
        shown.contains(&"media-type=image/png".to_owned()),
        "{shown:?}"
    );
    assert!(shown.contains(&"size=108".to_owned()), "{shown:?}");
}

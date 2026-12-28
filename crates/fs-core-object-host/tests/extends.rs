//! `extends`: a kind takes the fields of its ONE parent (a kind of its sheet or a base kind of the host), parent first; rights never inherit.

mod support;

use fs_core_object_host::{KindData, ObjectHost};
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};
use fs_objects::Store;
use support::{As, me};

const T0: i64 = 1_794_823_200_000;

async fn host() -> ObjectHost {
    ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
}

/// A kind with a title, offering the generic records words, owner-only, extending `parents`.
fn kind(name: &str, parents: &[&str], own: &[&str]) -> KindSource {
    let mut fields = vec![FieldData::required("title", FieldType::Text)];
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
    let pictures = [kind("Picture", &["ImageObject"], &["creator"])];
    h.register_module("pictures", &pictures, T0)
        .await
        .expect("the base sheet reads and Picture extends ImageObject");
}

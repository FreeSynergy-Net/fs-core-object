//! `module_apply`: the read-only columns a kind lists as written by its module's own word, behind the module's key. A generic word still
//! refuses them; another module's key, a near name and an unlisted read-only column stay refused.

#![allow(clippy::many_single_char_names)]

mod items_fixture;
mod plans_fixture;
mod support;

use fs_core_objects::Place;
use fs_core_objects_host::{ItemOp, KindData, ModuleKey, ObjectHost};
use fs_core_objects_store::Store;
use fs_core_value::ObjectId;
use fs_format_fsp::{FieldData, FieldType, KindSource};
use items_fixture::{T0, document, given};
use support::{As, me};

fn notes() -> KindSource {
    let mut k = document(10);
    k.fields
        .push(FieldData::optional("sequence", FieldType::Int));
    k.fields.push(FieldData::optional("locked", FieldType::Int));
    k.read_only = vec![
        "sequence".into(),
        "locked".into(),
        "paragraph-*-style".into(),
    ];
    k.word_written = vec!["sequence".into(), "paragraph-*-style".into()];
    k
}

async fn setup() -> (ObjectHost, ModuleKey, ObjectId) {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let key = h
        .register_module("writing", &[notes()], &[], &[], 0)
        .await
        .unwrap();
    let d = h
        .create_as("Document", &given(&[("title", "d")]), 1, T0)
        .await
        .unwrap()
        .id;
    (h, key, d)
}

fn put_style(style: &str) -> ItemOp {
    ItemOp::Put {
        part: "paragraph".into(),
        item: None,
        place: Place::Last,
        given: given(&[("text", "t"), ("style", style)]),
    }
}

#[tokio::test]
async fn the_module_word_writes_its_listed_columns_and_a_generic_word_still_refuses_them() {
    let (h, key, d) = setup().await;
    let v = me(1);
    let g = v.write().unwrap();
    // A person's word: the record column and the part column are read-only.
    let own = given(&[("sequence", "7")]);
    let generic = h
        .items_apply_with("Document", d, Some(1), &own, &[], &g, T0 + 1)
        .await;
    assert_eq!(generic.unwrap_err().code(), "field-read-only");
    let part = h
        .items_apply_with("Document", d, None, &[], &[put_style("quote")], &g, T0 + 1)
        .await;
    assert_eq!(part.unwrap_err().code(), "field-read-only");
    // The module's word writes both, under the caller's revision.
    h.module_apply(
        "Document",
        d,
        &key,
        Some(1),
        &own,
        &[put_style("quote")],
        &g,
        T0 + 2,
    )
    .await
    .unwrap();
    let row = h.get("Document", d, &v).await.unwrap();
    assert!(row.values.iter().any(|(k, v)| k == "sequence" && v == "7"));
    assert!(
        row.values
            .iter()
            .any(|(k, v)| k.ends_with("-style") && v == "quote")
    );
}

#[tokio::test]
async fn another_modules_key_a_near_name_and_an_unlisted_column_stay_refused() {
    let (h, key, d) = setup().await;
    let v = me(1);
    let g = v.write().unwrap();
    let other = h
        .register_module("other", &[one_other()], &[], &[], 0)
        .await
        .unwrap();
    // A wrong key is refused before any record is read: a record that does not exist answers the same.
    let missing = fs_core_objects_store::new_id(T0 + 99).unwrap();
    for id in [d, missing] {
        let r = h
            .module_apply(
                "Document",
                id,
                &other,
                Some(1),
                &given(&[("sequence", "1")]),
                &[],
                &g,
                T0 + 3,
            )
            .await;
        assert_eq!(r.unwrap_err().code(), "module-key-wrong");
    }
    // The key of the right module opens only the listed names: `locked` is read-only and not listed, `sequence2` is no field.
    for (name, code) in [
        ("locked", "field-read-only"),
        ("sequence2", "field-unknown"),
    ] {
        let r = h
            .module_apply(
                "Document",
                d,
                &key,
                Some(1),
                &given(&[(name, "1")]),
                &[],
                &g,
                T0 + 4,
            )
            .await;
        assert_eq!(r.unwrap_err().code(), code, "{name}");
    }
    // A stale revision is `changed` for the module word too, never retried.
    h.module_apply(
        "Document",
        d,
        &key,
        Some(1),
        &given(&[("sequence", "1")]),
        &[],
        &g,
        T0 + 5,
    )
    .await
    .unwrap();
    let stale = h
        .module_apply(
            "Document",
            d,
            &key,
            Some(1),
            &given(&[("sequence", "2")]),
            &[],
            &g,
            T0 + 6,
        )
        .await;
    assert_eq!(stale.unwrap_err().code(), "changed");
    assert_eq!(format!("{key:?}"), "ModuleKey(writing)");
}

fn one_other() -> KindSource {
    let mut k = document(3);
    k.kind = "Other".into();
    k
}

#[tokio::test]
async fn a_prefix_has_one_key_and_a_listed_name_must_be_read_only_and_a_field() {
    let (h, _key, _d) = setup().await;
    // A second registration of the prefix is refused: no second key for the same columns.
    let again = h.register_module("writing", &[notes()], &[], &[], 0).await;
    assert_eq!(again.unwrap_err().code(), "module-exists");
    // A kind described in code: a name that is not read-only, or no field, is refused at registration.
    let mut not_read_only = plans_fixture::plan_spec().word_written(&["title"]);
    not_read_only.kind = "Plan2".into();
    assert_eq!(
        h.register_kind(not_read_only).unwrap_err().code(),
        "word-written-invalid"
    );
}

#[tokio::test]
async fn a_kind_described_in_code_has_no_module_and_the_log_name_is_reserved() {
    use fs_format_fsp::FieldData;
    let (h, key, _d) = setup().await;
    // A code kind cannot claim a module: its `module` is not settable from outside, so the key of `writing` writes nothing of it.
    let mut other = plans_fixture::plan_spec().word_written(&[]);
    other.kind = "Plan3".into();
    assert_eq!(other.word_written.len(), 0);
    let v = me(1);
    let g = v.write().unwrap();
    let r = h
        .module_apply(
            "Plan",
            fs_core_objects_store::new_id(T0).unwrap(),
            &key,
            None,
            &[],
            &[],
            &g,
            T0,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "kind-unknown");
    // The log line of a module write is named `module-word`: a column of that name is refused in a sheet.
    let mut k = notes();
    k.fields
        .push(FieldData::optional("module-word", FieldType::Text));
    let r = h.register_module("second", &[k], &[], &[], 0).await;
    assert!(r.is_err());
}

#[tokio::test]
async fn module_apply_is_a_persons_own_hand_a_run_is_refused_even_with_the_right_key() {
    let (h, key, d) = setup().await;
    let run = support::run_call(3, fs_connection_local_contract::Acting::Person, 1);
    let r = h
        .module_apply(
            "Document",
            d,
            &key,
            Some(1),
            &given(&[("sequence", "1")]),
            &[],
            &run.write().unwrap(),
            T0 + 1,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "actor-not-a-person");
}

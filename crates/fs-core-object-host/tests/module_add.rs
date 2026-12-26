//! Card 22: a kind added to a module that is registered already: one appended step, nothing built when refused, the same steps at the next start.

mod support;

use fs_core_format_sheet::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};
use fs_core_object_host::{KindData, ObjectHost};
use fs_objects::Store;
use support::As;

const T0: i64 = 1_794_823_200_000;

fn kind(name: &str, fields: Vec<FieldData>, refs: Vec<(String, String)>) -> KindSource {
    KindSource {
        kind: name.into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields,
        parts: vec![],
        refs,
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
    }
}

fn note() -> KindSource {
    kind(
        "Note",
        vec![FieldData::required("title", FieldType::Text)],
        vec![],
    )
}

fn task() -> KindSource {
    kind(
        "Task",
        vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional("note", FieldType::Ref),
        ],
        vec![("note".into(), "Note".into())],
    )
}

fn given(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

async fn host(path: &str) -> ObjectHost {
    ObjectHost::new(Store::open(path, 0).await.unwrap(), Vec::<KindData>::new()).unwrap()
}

#[tokio::test]
async fn a_kind_added_to_a_registered_module_is_served_and_refers_to_the_first() {
    let h = host(":memory:").await;
    h.register_module("notes", &[note()], 0).await.unwrap();
    let first = h
        .create_as("Note", &given(&[("title", "first")]), 1, T0)
        .await
        .unwrap();
    h.add_kinds("notes", &[task()], 0).await.unwrap();
    let id = first.id.to_string();
    let made = h
        .create_as("Task", &given(&[("title", "do it"), ("note", &id)]), 1, T0)
        .await;
    assert!(made.is_ok(), "{:?}", made.err());
    // The first kind and its record are unchanged.
    assert_eq!(
        h.list_as("Note", 1, None, 10).await.unwrap().records.len(),
        1
    );
    assert_eq!(
        h.list_as("Task", 1, None, 10).await.unwrap().records.len(),
        1
    );
}

#[tokio::test]
async fn adding_refuses_an_unknown_module_a_kind_that_exists_and_a_bad_name_and_builds_nothing() {
    let h = host(":memory:").await;
    assert_eq!(
        h.add_kinds("notes", &[task()], 0).await.unwrap_err().code(),
        "module-unknown"
    );
    h.register_module("notes", &[note()], 0).await.unwrap();
    assert_eq!(
        h.add_kinds("notes", &[note()], 0).await.unwrap_err().code(),
        "kind-exists"
    );
    // A reference to a kind nobody serves, and a hostile field name.
    let lost = kind(
        "Lost",
        vec![FieldData::required("title", FieldType::Text)],
        vec![("title".into(), "Nobody".into())],
    );
    assert!(h.add_kinds("notes", &[lost], 0).await.is_err());
    let mut bad = task();
    bad.fields[1].name = "no\"te".into();
    assert!(h.add_kinds("notes", &[bad], 0).await.is_err());
    assert_eq!(h.kind_version("Task"), None);
    // Nothing of the refused tries is left: the good kind still joins.
    h.add_kinds("notes", &[task()], 0).await.unwrap();
    assert_eq!(h.kind_version("Task"), Some(1));
}

#[tokio::test]
async fn the_whole_sheet_read_again_at_the_next_start_gives_the_same_steps() {
    let path = std::env::temp_dir().join(format!("fs-add-kind-{}.db", std::process::id()));
    let path = path.to_str().unwrap().to_owned();
    {
        let h = host(&path).await;
        h.register_module("notes", &[note()], 0).await.unwrap();
        h.add_kinds("notes", &[task()], 0).await.unwrap();
        h.create_as("Note", &given(&[("title", "kept")]), 1, T0)
            .await
            .unwrap();
    }
    // The next start knows the module with both kinds in one call: the same steps in the same order, so the store accepts it.
    let h = host(&path).await;
    h.register_module("notes", &[note(), task()], 0)
        .await
        .unwrap();
    assert_eq!(
        h.list_as("Note", 1, None, 10).await.unwrap().records.len(),
        1
    );
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{path}{suffix}"));
    }
}

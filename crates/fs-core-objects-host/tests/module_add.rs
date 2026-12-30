//! Card 22: a kind added to a module that is registered already: one appended step, nothing built when refused, the same steps at the next start.

mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};
use support::As;

const T0: i64 = 1_794_823_200_000;

fn kind(name: &str, fields: Vec<FieldData>, refs: Vec<(String, String)>) -> KindSource {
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

/// A scratch file below the build directory of the run (never `/tmp`).
fn scratch_file(name: &str) -> String {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(format!("add-{name}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path.to_string_lossy().into_owned()
}

async fn host(path: &str) -> ObjectHost {
    ObjectHost::new(Store::open(path, 0).await.unwrap(), Vec::<KindData>::new()).unwrap()
}

#[tokio::test]
async fn a_kind_added_to_a_registered_module_is_served_and_refers_to_the_first() {
    let h = host(":memory:").await;
    h.register_module("notes", &[note()], &[], &[], 0)
        .await
        .unwrap();
    let first = h
        .create_as("Note", &given(&[("title", "first")]), 1, T0)
        .await
        .unwrap();
    h.add_kinds("notes", &[task()], &[], 0).await.unwrap();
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
        h.add_kinds("notes", &[task()], &[], 0)
            .await
            .unwrap_err()
            .code(),
        "module-unknown"
    );
    h.register_module("notes", &[note()], &[], &[], 0)
        .await
        .unwrap();
    assert_eq!(
        h.add_kinds("notes", &[note()], &[], 0)
            .await
            .unwrap_err()
            .code(),
        "kind-exists"
    );
    // A reference to a kind nobody serves, and a hostile field name.
    let lost = kind(
        "Lost",
        vec![FieldData::required("title", FieldType::Text)],
        vec![("title".into(), "Nobody".into())],
    );
    assert!(h.add_kinds("notes", &[lost], &[], 0).await.is_err());
    let mut bad = task();
    bad.fields[1].name = "no\"te".into();
    assert!(h.add_kinds("notes", &[bad], &[], 0).await.is_err());
    assert_eq!(h.kind_version("Task"), None);
    // Nothing of the refused tries is left: the good kind still joins.
    h.add_kinds("notes", &[task()], &[], 0).await.unwrap();
    assert_eq!(h.kind_version("Task"), Some(1));
}

#[tokio::test]
async fn the_whole_sheet_read_again_at_the_next_start_gives_the_same_steps() {
    let path = scratch_file("restart");
    {
        let h = host(&path).await;
        h.register_module("notes", &[note()], &[], &[], 0)
            .await
            .unwrap();
        h.add_kinds("notes", &[task()], &[], 0).await.unwrap();
        h.create_as("Note", &given(&[("title", "kept")]), 1, T0)
            .await
            .unwrap();
    }
    // The next start knows the module with both kinds in one call: the same steps in the same order, so the store accepts it.
    let h = host(&path).await;
    h.register_module("notes", &[note(), task()], &[], &[], 0)
        .await
        .unwrap();
    assert_eq!(
        h.list_as("Note", 1, None, 10).await.unwrap().records.len(),
        1
    );
}

#[tokio::test]
async fn a_sheet_read_again_with_the_added_kind_before_an_earlier_one_is_refused_at_start() {
    let path = scratch_file("order");
    {
        let h = host(&path).await;
        h.register_module("notes", &[note()], &[], &[], 0)
            .await
            .unwrap();
        h.add_kinds("notes", &[task()], &[], 0).await.unwrap();
    }
    // The later kind first: the steps no longer match the stored history, the store refuses and the host serves nothing of the module.
    let h = host(&path).await;
    let refused = h
        .register_module("notes", &[task(), note()], &[], &[], 0)
        .await;
    assert!(refused.is_err());
    assert_eq!(h.kind_version("Note"), None);
    assert_eq!(h.kind_version("Task"), None);
    // The right order still registers.
    let h = host(&path).await;
    h.register_module("notes", &[note(), task()], &[], &[], 0)
        .await
        .unwrap();
}

#[tokio::test]
async fn an_added_kind_the_store_refuses_uses_up_a_build_slot() {
    // Two hosts over one file: the first appends step 2 (`Task`); the second, which still holds step 1 only, appends another kind as step 2,
    // which the stored history of step 2 refuses.
    let path = scratch_file("slots");
    let plain = |k: &str| {
        kind(
            k,
            vec![FieldData::required("title", FieldType::Text)],
            vec![],
        )
    };
    let first = host(&path).await;
    first
        .register_module("notes", &[note()], &[], &[], 0)
        .await
        .unwrap();
    let mut limits = fs_core_objects_host::Limits::default();
    limits.max_modules = 4;
    let second = host(&path).await.with_limits(limits);
    second
        .register_module("notes", &[note()], &[], &[], 0)
        .await
        .unwrap();
    first.add_kinds("notes", &[task()], &[], 0).await.unwrap();
    for n in 0..2 {
        let refused = second
            .add_kinds("notes", &[plain(&format!("Other{n}"))], &[], 0)
            .await;
        assert_ne!(refused.unwrap_err().code(), "build-slots-used-up");
    }
    // Three slots are used (the module and two refused adds); the fourth is the last, then none are left.
    let used = second.add_kinds("notes", &[plain("Third")], &[], 0).await;
    assert_ne!(used.unwrap_err().code(), "build-slots-used-up");
    let more = second.add_kinds("notes", &[plain("Last")], &[], 0).await;
    assert_eq!(more.unwrap_err().code(), "build-slots-used-up");
}

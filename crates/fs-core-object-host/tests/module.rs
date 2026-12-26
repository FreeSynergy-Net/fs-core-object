//! Card 22b: a module's kinds from its SHEET alone: tables built from the field lists at run time, no constant, no change of the core.

mod support;

use fs_core_format_sheet::{AiAccess, FieldData, FieldType, KindSource, PartSource, Sees, WordSet};
use fs_core_object_host::{KindData, ObjectHost};
use fs_objects::Store;
use support::As;

const T0: i64 = 1_794_823_200_000;

/// The parts of a sheet kind that most rows do not care about: the owner sees it, every generic set is offered, no AI act.
fn base() -> KindSource {
    KindSource {
        kind: String::new(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields: vec![],
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        sees: Sees::Owner,
        sets: vec![WordSet::Records, WordSet::Trash, WordSet::Versions, WordSet::Read],
        ai_access: AiAccess::No,
        extends: vec![],
        forms: vec![],
    }
}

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

/// The sheet of a notes module: a kind with fields of several types, an enum, a part and a reference.
fn notes() -> KindSource {
    KindSource {
        kind: "Note".into(),
        version: 1,
        title: "title".into(),
        fields: vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional("body", FieldType::FreeText),
            FieldData::optional("due-date", FieldType::Utc),
            FieldData::optional(
                "priority",
                FieldType::Enum(vec!["low".into(), "high".into()]),
            ),
            FieldData::optional("related", FieldType::Ref),
        ],
        parts: vec![PartSource {
            name: "step".into(),
            max: 3,
            fields: vec![FieldData::required("label", FieldType::Text)],
        }],
        refs: vec![("related".into(), "Note".into())],
        read_only: vec![],
        ..base()
    }
}

fn tasks() -> KindSource {
    KindSource {
        kind: "Task".into(),
        version: 1,
        title: "title".into(),
        fields: vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional("note", FieldType::Ref),
        ],
        parts: vec![],
        refs: vec![("note".into(), "Note".into())],
        read_only: vec![],
        ..base()
    }
}

#[tokio::test]
async fn a_module_from_its_sheet_is_served_and_a_second_module_refers_to_the_first() {
    let h = empty_host().await;
    h.register_module("notes", &[notes()], 0).await.unwrap();
    let note = h
        .create_as(
            "Note",
            &fields(&[
                ("title", "first"),
                ("due-date", "1000"),
                ("priority", "high"),
                ("step-1-label", "write"),
            ]),
            1,
            T0,
        )
        .await
        .unwrap();
    let shown = h.list_as("Note", 1, None, 10).await.unwrap().records;
    assert_eq!(shown.len(), 1);
    assert!(
        shown[0]
            .values
            .contains(&("due-date".into(), "1000".into()))
    );
    assert!(
        shown[0]
            .values
            .contains(&("step-1-label".into(), "write".into()))
    );
    // The enum words are checked by the table, the type by the host.
    let bad = h
        .create_as(
            "Note",
            &fields(&[("title", "x"), ("priority", "urgent")]),
            1,
            T0,
        )
        .await;
    assert_eq!(bad.unwrap_err().code(), "value-invalid");
    // One more module, with no change of the core: its record refers to the first module's record through the shared objects table.
    h.register_module("tasks", &[tasks()], 0).await.unwrap();
    let id = note.id.to_string();
    let task = h
        .create_as("Task", &fields(&[("title", "do it"), ("note", &id)]), 1, T0)
        .await;
    assert!(task.is_ok(), "{:?}", task.err());
    let foreign = h
        .create_as("Task", &fields(&[("title", "steal"), ("note", &id)]), 2, T0)
        .await;
    assert_eq!(foreign.unwrap_err().code(), "reference-unseen");
}

#[tokio::test]
async fn a_name_that_is_not_lower_snake_case_or_a_reserved_prefix_builds_nothing() {
    let h = empty_host().await;
    let with = |f: &dyn Fn(&mut KindSource)| {
        let mut k = notes();
        f(&mut k);
        k
    };
    let cases: Vec<(&str, KindSource)> = vec![
        ("notes", with(&|k| k.fields[1].name = "Body".into())),
        ("notes", with(&|k| k.fields[1].name = "bo dy".into())),
        ("notes", with(&|k| k.fields[1].name = "body\"; DROP".into())),
        ("notes", with(&|k| k.fields[1].name = "id".into())),
        ("notes", with(&|k| k.fields[1].name = "title".into())),
        ("notes", with(&|k| k.parts[0].name = "St ep".into())),
        ("notes", with(&|k| k.kind = "No'te".into())),
        ("notes", with(&|k| k.title = "body2".into())),
        (
            "notes",
            with(&|k| k.fields[3].field_type = FieldType::Enum(vec!["a'b".into()])),
        ),
        ("objects", notes()),
        ("fs", notes()),
        ("Bad Module", notes()),
    ];
    for (module, sheet) in cases {
        let r = h.register_module(module, &[sheet], 0).await;
        assert!(r.is_err(), "{module}");
    }
    // Nothing of the refused tries is served or registered: the same module can still be registered with a good sheet.
    assert_eq!(h.kind_version("Note"), None);
    h.register_module("notes", &[notes()], 0).await.unwrap();
}

#[tokio::test]
async fn a_module_kind_or_table_that_exists_is_refused() {
    let h = empty_host().await;
    h.register_module("notes", &[notes()], 0).await.unwrap();
    let twice = h.register_module("notes", &[notes()], 0).await;
    assert_eq!(twice.unwrap_err().code(), "module-exists");
    // Another module may not bring a kind of the same name.
    let again = h.register_module("other", &[notes()], 0).await;
    assert_eq!(again.unwrap_err().code(), "kind-exists");
    assert_eq!(h.kind_version("Note"), Some(1));
}

#[tokio::test]
async fn a_host_registers_only_so_many_modules_and_a_refused_try_leaves_no_trace() {
    let h = empty_host().await;
    let max = fs_core_object_host::Limits::default().max_modules;
    let tiny = |n: usize| KindSource {
        kind: format!("Kind{n}"),
        version: 1,
        title: "title".into(),
        fields: vec![FieldData::required("title", FieldType::Text)],
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        ..base()
    };
    for n in 0..max {
        h.register_module(&format!("mod{n}"), &[tiny(n)], 0)
            .await
            .unwrap();
    }
    let over = h.register_module("modover", &[tiny(max)], 0).await;
    assert_eq!(over.unwrap_err().code(), "build-slots-used-up");
    assert_eq!(h.kind_version(&format!("Kind{max}")), None);
}

fn one_kind(kind: &str) -> KindSource {
    KindSource {
        kind: kind.into(),
        version: 1,
        title: "title".into(),
        fields: vec![FieldData::required("title", FieldType::Text)],
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        ..base()
    }
}

fn limited(max_modules: usize) -> fs_core_object_host::Limits {
    fs_core_object_host::Limits {
        max_modules,
        ..fs_core_object_host::Limits::default()
    }
}

async fn host_over(path: &str) -> ObjectHost {
    ObjectHost::new(Store::open(path, 0).await.unwrap(), Vec::<KindData>::new()).unwrap()
}

/// A scratch file below the build directory of the run (never `/tmp`).
fn scratch_file(name: &str) -> String {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(format!("{name}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path.to_string_lossy().into_owned()
}

#[tokio::test]
async fn the_limits_are_a_host_setting_and_never_above_the_compiled_numbers() {
    let h = empty_host().await.with_limits(limited(1_000_000));
    assert_eq!(h.register_module("a", &[one_kind("K")], 0).await, Ok(()));
    let h = empty_host().await.with_limits(limited(1));
    h.register_module("a", &[one_kind("K")], 0).await.unwrap();
    let over = h.register_module("b", &[one_kind("L")], 0).await;
    assert_eq!(over.unwrap_err().code(), "build-slots-used-up");
}

#[tokio::test]
async fn a_sheet_the_store_refuses_uses_up_a_build_slot_so_retries_cannot_grow_the_memory() {
    // After a restart the store holds module `a` with kind `BC` (table a_b_c); module `a_b` with kind `C` names the same table.
    let path = scratch_file("slots");
    host_over(&path)
        .await
        .register_module("a", &[one_kind("BC")], 0)
        .await
        .unwrap();
    let h = host_over(&path).await.with_limits(limited(3));
    for _ in 0..3 {
        let refused = h.register_module("a_b", &[one_kind("C")], 0).await;
        assert_ne!(refused.unwrap_err().code(), "build-slots-used-up");
    }
    // The slots are used up: nothing more is built, not even a good sheet.
    let more = h.register_module("fine", &[one_kind("Fine")], 0).await;
    assert_eq!(more.unwrap_err().code(), "build-slots-used-up");
}

#[tokio::test]
async fn module_prefixes_that_overlap_are_refused_in_both_orders_and_the_first_keeps_its_rows() {
    for first_is_short in [true, false] {
        let path = scratch_file(if first_is_short { "short" } else { "long" });
        let (short, long) = (("a", "BC"), ("a_b", "C"));
        let (first, second) = if first_is_short {
            (short, long)
        } else {
            (long, short)
        };
        host_over(&path)
            .await
            .register_module(first.0, &[one_kind(first.1)], 0)
            .await
            .unwrap();
        // a restart: the second module arrives at a host that knows nothing of the first
        let h = host_over(&path).await;
        let refused = h.register_module(second.0, &[one_kind(second.1)], 0).await;
        assert!(refused.is_err(), "overlap accepted, first = {}", first.0);
        // the first one registers again, idempotently, and still owns its table
        let h = host_over(&path).await;
        h.register_module(first.0, &[one_kind(first.1)], 0)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn one_registration_at_a_time_two_calls_for_one_prefix_do_not_both_pass() {
    let h = std::sync::Arc::new(empty_host().await);
    let (first, second) = (h.clone(), h.clone());
    let (one, two) = tokio::join!(
        async move { first.register_module("same", &[one_kind("K")], 0).await },
        async move { second.register_module("same", &[one_kind("K")], 0).await },
    );
    assert_eq!(usize::from(one.is_ok()) + usize::from(two.is_ok()), 1);
}

fn code(r: Result<(), fs_core_object_host::Refusal>) -> &'static str {
    r.unwrap_err().code()
}

#[tokio::test]
async fn a_read_only_or_refs_entry_that_names_no_field_is_refused_and_nothing_is_built() {
    let h = empty_host().await;
    let mut misspelled = notes();
    misspelled.read_only = vec!["tilte".into()];
    assert_eq!(
        code(h.register_module("notes", &[misspelled], 0).await),
        "sheet-entry-unknown"
    );
    let mut ref_on_text = notes();
    ref_on_text.refs.push(("body".into(), "Note".into()));
    assert_eq!(
        code(h.register_module("notes", &[ref_on_text], 0).await),
        "sheet-entry-unknown"
    );
    let mut ref_without_entry = notes();
    ref_without_entry.refs.clear();
    assert_eq!(
        code(h.register_module("notes", &[ref_without_entry], 0).await),
        "sheet-entry-unknown"
    );
    // a row of a part may be named by number or for every row
    let mut ok = notes();
    ok.read_only = vec!["step-*-label".into(), "step-2-label".into()];
    assert_eq!(h.register_module("notes", &[ok], 0).await, Ok(()));
}

#[tokio::test]
async fn a_flag_that_is_no_bool_field_of_the_kind_is_refused() {
    let h = empty_host().await;
    let mut kind = notes();
    kind.sees = Sees::Flag("body".into());
    assert_eq!(
        code(h.register_module("notes", &[kind], 0).await),
        "sheet-entry-unknown"
    );
    let mut kind = notes();
    kind.fields
        .push(FieldData::optional("published", FieldType::Bool));
    kind.sees = Sees::Flag("published".into());
    assert_eq!(h.register_module("notes", &[kind], 0).await, Ok(()));
}

#[tokio::test]
async fn a_reference_to_a_kind_that_is_neither_in_the_sheet_nor_registered_is_refused_at_registration() {
    let h = empty_host().await;
    assert_eq!(
        code(h.register_module("tasks", &[tasks()], 0).await),
        "reference-target-unknown"
    );
    assert_eq!(h.kind_version("Task"), None);
    h.register_module("notes", &[notes()], 0).await.unwrap();
    assert_eq!(h.register_module("tasks", &[tasks()], 0).await, Ok(()));
}

#[tokio::test]
async fn a_module_with_too_many_tables_or_a_table_name_too_long_is_refused_with_its_own_code() {
    let h = empty_host().await;
    let many: Vec<KindSource> = (0..65)
        .map(|n| KindSource {
            kind: format!("K{n}"),
            ..one_kind("K")
        })
        .collect();
    assert_eq!(
        code(h.register_module("big", &many, 0).await),
        "module-too-large"
    );
    // module, kind and part names at their longest (48 bytes each) make a part table name past the bound
    let longest = |c: char| std::iter::repeat_n(c, 48).collect::<String>();
    let mut kind = one_kind(&longest('k'));
    kind.parts = vec![PartSource {
        name: longest('p'),
        max: 2,
        fields: vec![FieldData::required("label", FieldType::Text)],
    }];
    assert_eq!(
        code(h.register_module(&longest('m'), &[kind], 0).await),
        "table-name-invalid"
    );
}

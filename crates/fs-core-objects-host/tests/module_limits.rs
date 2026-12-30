//! The limits of module registration: the host setting, the build slots, overlapping prefixes and one registration at a time.
//!
//! Pattern: Specification - each row states one rule of `register_module` and proves it on a real store.

mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, PartSource, Sees, WordSet};

/// The parts of a sheet kind that most rows do not care about: the owner sees it, every generic set is offered, no AI act.
fn base() -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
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

async fn empty_host() -> ObjectHost {
    ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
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

fn limited(max_modules: usize) -> fs_core_objects_host::Limits {
    let mut limits = fs_core_objects_host::Limits::default();
    limits.max_modules = max_modules;
    limits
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

fn code<T: std::fmt::Debug>(r: Result<T, fs_core_objects_host::Refusal>) -> &'static str {
    r.unwrap_err().code()
}

#[tokio::test]
async fn the_limits_are_a_host_setting_and_never_above_the_compiled_numbers() {
    let h = empty_host().await.with_limits(limited(1_000_000));
    assert!(
        h.register_module("a", &[one_kind("K")], &[], &[], 0)
            .await
            .is_ok()
    );
    let h = empty_host().await.with_limits(limited(1));
    h.register_module("a", &[one_kind("K")], &[], &[], 0)
        .await
        .unwrap();
    let over = h.register_module("b", &[one_kind("L")], &[], &[], 0).await;
    assert_eq!(over.unwrap_err().code(), "build-slots-used-up");
}

#[tokio::test]
async fn a_sheet_the_store_refuses_uses_up_a_build_slot_so_retries_cannot_grow_the_memory() {
    // After a restart the store holds module `a` with kind `BC` (table a_b_c); module `a_b` with kind `C` names the same table.
    let path = scratch_file("slots");
    host_over(&path)
        .await
        .register_module("a", &[one_kind("BC")], &[], &[], 0)
        .await
        .unwrap();
    let h = host_over(&path).await.with_limits(limited(3));
    for _ in 0..3 {
        let refused = h
            .register_module("a_b", &[one_kind("C")], &[], &[], 0)
            .await;
        assert_ne!(refused.unwrap_err().code(), "build-slots-used-up");
    }
    // The slots are used up: nothing more is built, not even a good sheet.
    let more = h
        .register_module("fine", &[one_kind("Fine")], &[], &[], 0)
        .await;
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
            .register_module(first.0, &[one_kind(first.1)], &[], &[], 0)
            .await
            .unwrap();
        // a restart: the second module arrives at a host that knows nothing of the first
        let h = host_over(&path).await;
        let refused = h
            .register_module(second.0, &[one_kind(second.1)], &[], &[], 0)
            .await;
        assert!(refused.is_err(), "overlap accepted, first = {}", first.0);
        // the first one registers again, idempotently, and still owns its table
        let h = host_over(&path).await;
        h.register_module(first.0, &[one_kind(first.1)], &[], &[], 0)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn one_registration_at_a_time_two_calls_for_one_prefix_do_not_both_pass() {
    let h = std::sync::Arc::new(empty_host().await);
    let (first, second) = (h.clone(), h.clone());
    let (one, two) = tokio::join!(
        async move {
            first
                .register_module("same", &[one_kind("K")], &[], &[], 0)
                .await
        },
        async move {
            second
                .register_module("same", &[one_kind("K")], &[], &[], 0)
                .await
        },
    );
    assert_eq!(usize::from(one.is_ok()) + usize::from(two.is_ok()), 1);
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
        code(h.register_module("big", &many, &[], &[], 0).await),
        "module-too-large"
    );
    // module, kind and part names at their longest (48 bytes each) make a part table name past the bound
    let longest = |c: char| std::iter::repeat_n(c, 48).collect::<String>();
    let mut kind = one_kind(&longest('k'));
    kind.parts = vec![PartSource {
        unique: vec![],
        names: vec![],
        refs: vec![],
        read_only: vec![],
        one_of: None,
        native_only: false,
        name: longest('p'),
        max: 2,
        fields: vec![FieldData::required("label", FieldType::Text)],
    }];
    assert_eq!(
        code(h.register_module(&longest('m'), &[kind], &[], &[], 0).await),
        "table-name-invalid"
    );
}

#[tokio::test]
async fn a_module_prefix_in_the_system_namespace_is_refused_and_nothing_is_built() {
    let h = empty_host().await;
    for module in ["fs", "fs-x", "fs_x", "fs_x_y", "objects"] {
        let refused = h
            .register_module(module, &[one_kind("K")], &[], &[], 0)
            .await;
        assert_eq!(code(refused), "column-name-invalid", "{module}");
    }
    assert_eq!(h.kind_version("K"), None);
    // A name that only starts with the letters is a module like any other.
    assert!(
        h.register_module("fsx", &[one_kind("K")], &[], &[], 0)
            .await
            .is_ok()
    );
}

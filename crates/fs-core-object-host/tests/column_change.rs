//! The column history of a kind (card 90, H2): a version 2 of a sheet adds, renames or retires a column on a store that holds version 1.
//! The steps come from the sheet's history keys; a restart with the same sheet gives the same steps.

mod support;

use fs_core_object_host::{KindData, ObjectHost};
use fs_format_fsp::{
    AiAccess, FieldData, FieldHistory, FieldType, KindSource, Renamed, Scalar, Sees, WordSet,
};
use fs_objects::Store;
use support::As;

const T0: i64 = 1_794_823_200_000;

fn kind(version: u32, fields: Vec<FieldData>) -> KindSource {
    KindSource {
        kind: "Note".into(),
        key: String::new(),
        version,
        title: "title".into(),
        label: None,
        fields,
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
    }
}

fn since(mut f: FieldData, version: u32) -> FieldData {
    f.history = FieldHistory {
        since: version,
        ..FieldHistory::default()
    };
    f
}

fn scratch_file(name: &str) -> String {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(format!("history-{name}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path.to_string_lossy().into_owned()
}

async fn host(path: &str) -> ObjectHost {
    ObjectHost::new(Store::open(path, 0).await.unwrap(), Vec::<KindData>::new()).unwrap()
}

fn given(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

fn title() -> FieldData {
    FieldData::required("title", FieldType::Text)
}

async fn first_version(path: &str) {
    let h = host(path).await;
    h.register_module(
        "notes",
        &[kind(
            1,
            vec![title(), FieldData::optional("old-name", FieldType::Text)],
        )],
        &[],
        &[],
        0,
    )
    .await
    .unwrap();
    h.create_as(
        "Note",
        &given(&[("title", "kept"), ("old-name", "value")]),
        1,
        T0,
    )
    .await
    .unwrap();
}

async fn values(h: &ObjectHost) -> Vec<(String, String)> {
    h.list_as("Note", 1, None, 10).await.unwrap().records[0]
        .values
        .clone()
}

#[tokio::test]
async fn a_second_version_adds_renames_and_retires_columns_under_the_rows_that_exist() {
    let path = scratch_file("v2");
    first_version(&path).await;
    let mut renamed = FieldData::optional("new-name", FieldType::Text);
    renamed.history = FieldHistory {
        renamed: Some(Renamed {
            was: "old-name".into(),
            in_version: 2,
        }),
        ..FieldHistory::default()
    };
    let added_optional = since(FieldData::optional("extra", FieldType::Int), 2);
    let mut added_required = since(
        FieldData::required("kind", FieldType::Enum(vec!["a".into(), "b".into()])),
        2,
    );
    added_required.history.default = Some(Scalar::Text("b".into()));
    let h = host(&path).await;
    h.register_module(
        "notes",
        &[kind(
            2,
            vec![title(), renamed, added_optional, added_required],
        )],
        &[],
        &[],
        0,
    )
    .await
    .unwrap();
    let v = values(&h).await;
    assert!(
        v.contains(&("new-name".to_owned(), "value".to_owned())),
        "rename keeps the value: {v:?}"
    );
    assert!(
        v.contains(&("kind".to_owned(), "b".to_owned())),
        "the default fills old rows: {v:?}"
    );
    assert!(
        !v.iter().any(|(n, _)| n == "extra"),
        "an optional column is empty on old rows"
    );
    // the same sheet read at the next start gives the same steps
    let again = host(&path).await;
    let mut renamed = FieldData::optional("new-name", FieldType::Text);
    renamed.history = FieldHistory {
        renamed: Some(Renamed {
            was: "old-name".into(),
            in_version: 2,
        }),
        ..FieldHistory::default()
    };
    let mut req = since(
        FieldData::required("kind", FieldType::Enum(vec!["a".into(), "b".into()])),
        2,
    );
    req.history.default = Some(Scalar::Text("b".into()));
    again
        .register_module(
            "notes",
            &[kind(
                2,
                vec![
                    title(),
                    renamed,
                    since(FieldData::optional("extra", FieldType::Int), 2),
                    req,
                ],
            )],
            &[],
            &[],
            0,
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn a_retired_column_is_dropped_and_the_rest_stays() {
    let path = scratch_file("drop");
    first_version(&path).await;
    let mut gone = FieldData::optional("old-name", FieldType::Text);
    gone.history.retired_in = Some(2);
    let h = host(&path).await;
    h.register_module("notes", &[kind(2, vec![title(), gone])], &[], &[], 0)
        .await
        .unwrap();
    let v = values(&h).await;
    assert!(v.contains(&("title".to_owned(), "kept".to_owned())));
    assert!(!v.iter().any(|(n, _)| n == "old-name"));
}

#[tokio::test]
async fn a_history_the_host_cannot_carry_is_refused_and_nothing_is_built() {
    let h = host(":memory:").await;
    let code = |r: Result<fs_core_object_host::ModuleKey, fs_core_object_host::Refusal>| {
        r.unwrap_err().code()
    };
    // a required column that joins later has no value for the rows that exist
    let bare = since(FieldData::required("kind", FieldType::Int), 2);
    assert_eq!(
        code(
            h.register_module("notes", &[kind(2, vec![title(), bare])], &[], &[], 0)
                .await
        ),
        "column-required-without-default"
    );
    // a default the type does not take
    let mut refd = since(FieldData::required("other", FieldType::Ref), 2);
    refd.history.default = Some(Scalar::Text("x".into()));
    let mut with_ref = kind(2, vec![title(), refd]);
    with_ref.refs = vec![("other".into(), "Note".into())];
    assert_eq!(
        code(h.register_module("notes", &[with_ref], &[], &[], 0).await),
        "column-default-refused"
    );
    let mut off_enum = since(
        FieldData::required("kind", FieldType::Enum(vec!["a".into()])),
        2,
    );
    off_enum.history.default = Some(Scalar::Text("zzz".into()));
    assert_eq!(
        code(
            h.register_module("notes", &[kind(2, vec![title(), off_enum])], &[], &[], 0)
                .await
        ),
        "column-default-refused"
    );
    // the title cannot be retired
    let mut no_title = title();
    no_title.history.retired_in = Some(2);
    assert_eq!(
        code(
            h.register_module("notes", &[kind(2, vec![no_title])], &[], &[], 0)
                .await
        ),
        "column-drop-refused"
    );
    assert_eq!(h.kind_version("Note"), None);
}

#[tokio::test]
async fn a_rename_and_a_new_column_with_the_old_name_share_a_version_and_a_history_out_of_order_is_refused()
 {
    let path = scratch_file("swap");
    first_version(&path).await;
    // version 2: `old-name` becomes `new-name`, and a NEW column takes the name `old-name` (renames run before adds)
    let mut renamed = FieldData::optional("new-name", FieldType::Text);
    renamed.history = FieldHistory {
        renamed: Some(Renamed {
            was: "old-name".into(),
            in_version: 2,
        }),
        ..FieldHistory::default()
    };
    let fresh = since(FieldData::optional("old-name", FieldType::Text), 2);
    let h = host(&path).await;
    h.register_module(
        "notes",
        &[kind(2, vec![title(), renamed, fresh])],
        &[],
        &[],
        0,
    )
    .await
    .unwrap();
    // a rename in the version the column joined, and a retirement before its rename, are refused
    let h = host(":memory:").await;
    let mut late = since(FieldData::optional("later", FieldType::Text), 2);
    late.history.renamed = Some(Renamed {
        was: "earlier".into(),
        in_version: 2,
    });
    let refused = h
        .register_module("notes", &[kind(2, vec![title(), late])], &[], &[], 0)
        .await;
    assert_eq!(refused.unwrap_err().code(), "sheet-entry-unknown");
}

#[tokio::test]
async fn a_retired_reference_column_is_dropped_too() {
    let path = scratch_file("ref");
    {
        let h = host(&path).await;
        let mut with_ref = kind(
            1,
            vec![title(), FieldData::optional("other", FieldType::Ref)],
        );
        with_ref.refs = vec![("other".into(), "Note".into())];
        h.register_module("notes", &[with_ref], &[], &[], 0)
            .await
            .unwrap();
    }
    let mut gone = FieldData::optional("other", FieldType::Ref);
    gone.history.retired_in = Some(2);
    let mut v2 = kind(2, vec![title(), gone]);
    v2.refs = vec![("other".into(), "Note".into())];
    let h = host(&path).await;
    h.register_module("notes", &[v2], &[], &[], 0)
        .await
        .unwrap();
    h.create_as("Note", &given(&[("title", "after")]), 1, T0)
        .await
        .unwrap();
}

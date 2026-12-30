//! The keys `computed` and `one_per_owner` of a sheet reach the host: the host adds the owner column and its unique index, fills the computed
//! column from the stamp, and refuses a word or a field name it does not accept when the module is registered.

mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, ComputedWord, FieldData, FieldType, KindSource, Sees, WordSet};
use support::{As, me};

const T0: i64 = 1_794_823_200_000;

fn profile() -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: "Profile".into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields: vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional("describes", FieldType::Text),
        ],
        parts: vec![],
        refs: vec![],
        read_only: vec!["describes".into()],
        sees: Sees::Owner,
        sets: vec![WordSet::Records, WordSet::Trash, WordSet::Read],
        ai_access: AiAccess::No,
        extends: vec![],
        forms: vec![],
        member: None,
        ordered_in: None,
        word_written: vec!["describes".into()],
        computed: vec![("describes".into(), ComputedWord::Actor)],
        one_per_owner: true,
        on_gone: vec![],
        follows: None,
        unique: Vec::new(),
    }
}

async fn host() -> ObjectHost {
    ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
}

fn row() -> Vec<(String, String)> {
    vec![("title".to_owned(), "me".to_owned())]
}

#[tokio::test]
async fn a_sheet_with_computed_and_one_per_owner_runs_on_the_host() {
    let h = host().await;
    let key = h
        .register_module("people", &[profile()], &[], &[], 0)
        .await
        .unwrap();
    let mine = me(1);
    let g = mine.write().unwrap();
    h.module_write_create("Profile", &key, &row(), &g, T0)
        .await
        .unwrap();
    let who = mine.stamp().caller().canonical();
    let seen = h.list_as("Profile", 1, None, 10).await.unwrap().records;
    assert!(seen[0].values.contains(&("describes".to_owned(), who)));
    let again = h
        .module_write_create("Profile", &key, &row(), &g, T0 + 1)
        .await;
    assert_eq!(again.unwrap_err().code(), "one-per-owner-taken");
    // The generic create may not give the host's columns either.
    let given = vec![
        ("title".to_owned(), "x".to_owned()),
        ("owner".to_owned(), "someone".to_owned()),
    ];
    let r = h
        .create("Profile", &given, &me(2).write().unwrap(), T0 + 2)
        .await;
    assert!(r.is_err());
}

#[tokio::test]
async fn a_sheet_that_names_the_hosts_column_or_a_wrong_computed_column_is_refused() {
    let mut owner_field = profile();
    owner_field
        .fields
        .push(FieldData::optional("owner", FieldType::Text));
    let r = host()
        .await
        .register_module("people", &[owner_field], &[], &[], 0)
        .await;
    assert_eq!(r.unwrap_err().code(), "one-per-owner-wrong");
    let mut missing = profile();
    missing.computed = vec![("nothing".into(), ComputedWord::Actor)];
    let r = host()
        .await
        .register_module("people", &[missing], &[], &[], 0)
        .await;
    assert_eq!(r.unwrap_err().code(), "computed-invalid");
}

fn person_kind() -> KindSource {
    let mut k = profile();
    k.kind = "Person".into();
    k.fields = vec![FieldData::required("title", FieldType::Text)];
    k.read_only = vec![];
    k.word_written = vec![];
    k.computed = vec![];
    k.one_per_owner = false;
    k
}

fn primary_kind() -> KindSource {
    let mut k = person_kind();
    k.kind = "Primary".into();
    k.fields = vec![
        FieldData::required("title", FieldType::Text),
        FieldData::optional("person", FieldType::Ref),
    ];
    k.refs = vec![("person".into(), "Person".into())];
    k.on_gone = vec![("person".into(), fs_format_fsp::GoneWord::Clear)];
    k
}

#[tokio::test]
async fn a_reference_with_on_gone_clear_reads_empty_when_its_target_is_trashed_and_shows_again_when_restored()
 {
    let h = host().await;
    h.register_module("people", &[person_kind(), primary_kind()], &[], &[], 0)
        .await
        .unwrap();
    let mine = me(1);
    let g = mine.write().unwrap();
    let person = h.create("Person", &row(), &g, T0).await.unwrap();
    let id = person.id.to_string();
    let given = vec![
        ("title".to_owned(), "primary".to_owned()),
        ("person".to_owned(), id.clone()),
    ];
    h.create("Primary", &given, &g, T0 + 1).await.unwrap();
    let shown = |page: fs_core_objects_host::RecordsPage| {
        page.records[0]
            .values
            .iter()
            .find(|(n, _)| n == "person")
            .map(|(_, v)| v.clone())
    };
    let before = h.list_as("Primary", 1, None, 10).await.unwrap();
    assert_eq!(shown(before), Some(id));
    h.delete("Person", person.id, person.revision, &g, T0 + 2)
        .await
        .unwrap();
    let after = h.list_as("Primary", 1, None, 10).await.unwrap();
    assert_eq!(after.records.len(), 1, "the primary record stays live");
    assert_eq!(shown(after).as_deref(), Some(""));
    h.restore("Person", person.id, &g, T0 + 3).await.unwrap();
    let back = h.list_as("Primary", 1, None, 10).await.unwrap();
    assert_ne!(shown(back).as_deref(), Some(""));
}

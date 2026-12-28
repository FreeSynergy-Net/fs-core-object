//! The keys `computed` and `one_per_owner` of a sheet reach the host: the host adds the owner column and its unique index, fills the computed
//! column from the stamp, and refuses a word or a field name it does not accept when the module is registered.

mod support;

use fs_core_object_host::{KindData, ObjectHost};
use fs_format_fsp::{AiAccess, ComputedWord, FieldData, FieldType, KindSource, Sees, WordSet};
use fs_objects::Store;
use support::{As, me};

const T0: i64 = 1_794_823_200_000;

fn profile() -> KindSource {
    KindSource {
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

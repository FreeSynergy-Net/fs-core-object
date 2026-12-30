//! The column names a sheet may not use: the words the storage engine refuses as a bare column name are refused first, with a code of their own;
//! every other keyword of the SQLite list still registers, creates and lists (so the compiled list is not too long, and an engine change that
//! refuses one more word shows up here).

mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, PartSource, Sees, WordSet};
use support::As;

const KEYWORDS: &str = "abort action add after all alter always analyze and as asc attach autoincrement before begin between by cascade case cast check collate column commit conflict constraint create cross current current_date current_time current_timestamp database default deferrable deferred delete desc detach distinct do drop each else end escape except exclude exclusive exists explain fail filter first following for foreign from full generated glob group groups having if ignore immediate in index indexed initially inner insert instead intersect into is isnull join key last left like limit match materialized natural no not nothing notnull null nulls of offset on or order others outer over partition plan pragma preceding primary query raise range recursive references regexp reindex release rename replace restrict returning right rollback row rows savepoint select set table temp temporary then ties to transaction trigger unbounded union unique update using vacuum values view virtual when where window with without";
const REFUSED: &str = "add all alter and as autoincrement between case cast check collate commit constraint create default deferrable delete distinct drop else escape exists foreign from group having in index insert into is isnull join limit not nothing notnull null on or order primary raise references returning select set table then to transaction unique update using values when where without";

fn source(column: &str) -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: "Thing".into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields: vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional(column, FieldType::Text),
        ],
        parts: vec![PartSource {
            unique: vec![],
            names: vec![],
            refs: vec![],
            read_only: vec![],
            one_of: None,
            native_only: false,
            name: "row".into(),
            max: 3,
            fields: vec![FieldData::optional(column, FieldType::Text)],
        }],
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

async fn host() -> ObjectHost {
    ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
}

#[tokio::test]
async fn every_word_of_the_list_is_refused_and_every_other_keyword_works() {
    for word in KEYWORDS.split(' ') {
        let h = host().await;
        let registered = h
            .register_module("probe", &[source(word)], &[], &[], 0)
            .await;
        if REFUSED.split(' ').any(|r| r == word) {
            assert_eq!(
                registered.unwrap_err().code(),
                "column-name-invalid",
                "{word}"
            );
            assert_eq!(h.kind_version("Thing"), None, "{word}");
            continue;
        }
        assert!(
            registered.is_ok(),
            "{word}: the engine refuses it, add it to src/sql_words.rs"
        );
        let given = vec![
            ("title".to_owned(), "t".to_owned()),
            (word.replace('_', "-"), "x".to_owned()),
        ];
        h.create_as("Thing", &given, 1, 1).await.unwrap();
        assert_eq!(
            h.list_as("Thing", 1, None, 5).await.unwrap().records.len(),
            1,
            "{word}"
        );
    }
}

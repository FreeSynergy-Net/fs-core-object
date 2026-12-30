//! `on_gone = "clear"`: a reference that reads empty when its target is gone, checked at every write like any reference; a required one
//! stays required (written empty or pointing at a trashed target it is refused); a key on a field that is no reference is refused.

mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{
    AiAccess, ComputedWord, FieldData, FieldType, GoneWord, KindSource, Sees, WordSet,
};
use support::{As, me};

const T0: i64 = 1_794_823_200_000;

fn kind(name: &str, fields: Vec<FieldData>) -> KindSource {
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
        refs: vec![],
        read_only: vec![],
        sees: Sees::Owner,
        sets: vec![WordSet::Records, WordSet::Trash, WordSet::Read],
        ai_access: AiAccess::No,
        extends: vec![],
        forms: vec![],
        member: None,
        ordered_in: None,
        word_written: vec![],
        computed: Vec::<(String, ComputedWord)>::new(),
        one_per_owner: false,
        on_gone: vec![],
        follows: None,
        unique: Vec::new(),
    }
}

fn pointing(required: bool) -> KindSource {
    let person = if required {
        FieldData::required("person", FieldType::Ref)
    } else {
        FieldData::optional("person", FieldType::Ref)
    };
    let mut k = kind(
        "Primary",
        vec![FieldData::required("title", FieldType::Text), person],
    );
    k.refs = vec![("person".into(), "Person".into())];
    k.on_gone = vec![("person".into(), GoneWord::Clear)];
    k
}

async fn host(primary: KindSource) -> Result<ObjectHost, String> {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let person = kind(
        "Person",
        vec![FieldData::required("title", FieldType::Text)],
    );
    h.register_module("people", &[person, primary], &[], &[], 0)
        .await
        .map_err(|e| e.code().to_owned())?;
    Ok(h)
}

fn row(title: &str, person: &str) -> Vec<(String, String)> {
    vec![
        ("title".to_owned(), title.to_owned()),
        ("person".to_owned(), person.to_owned()),
    ]
}

#[tokio::test]
async fn a_required_on_gone_reference_stays_required_and_reads_empty_after_the_trash() {
    let h = host(pointing(true)).await.unwrap();
    let mine = me(1);
    let g = mine.write().unwrap();
    let title = vec![("title".to_owned(), "p".to_owned())];
    let person = h.create("Person", &title, &g, T0).await.unwrap();
    let made = h
        .create("Primary", &row("a", &person.id.to_string()), &g, T0 + 1)
        .await
        .unwrap();
    // Written empty: refused, the column is required.
    let r = h
        .update("Primary", made.id, made.revision, &row("a", ""), &g, T0 + 2)
        .await;
    assert_eq!(r.unwrap_err().code(), "reference-unseen");
    // After the target is trashed: the primary reads empty, and a new write that points at the trashed target is refused.
    h.delete("Person", person.id, person.revision, &g, T0 + 3)
        .await
        .unwrap();
    let page = h.list_as("Primary", 1, None, 10).await.unwrap();
    let shown = page.records[0].values.iter().find(|(n, _)| n == "person");
    assert_eq!(shown.map(|(_, v)| v.as_str()), Some(""));
    let r = h
        .create("Primary", &row("b", &person.id.to_string()), &g, T0 + 4)
        .await;
    assert_eq!(r.unwrap_err().code(), "reference-unseen");
}

#[tokio::test]
async fn on_gone_on_a_field_that_is_no_reference_is_refused_when_the_module_is_registered() {
    let mut k = kind(
        "Primary",
        vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional("note", FieldType::Text),
        ],
    );
    k.on_gone = vec![("note".into(), GoneWord::Clear)];
    let r = host(k).await;
    assert_eq!(r.err().as_deref(), Some("sheet-entry-unknown"));
}

#[tokio::test]
async fn the_change_feed_shows_an_on_gone_reference_empty_while_its_target_is_gone() {
    use fs_core_objects_store::log_codec::LogValue;
    let h = host(pointing(false)).await.unwrap();
    let mine = me(1);
    let g = mine.write().unwrap();
    let title = vec![("title".to_owned(), "p".to_owned())];
    let person = h.create("Person", &title, &g, T0).await.unwrap();
    let made = h
        .create("Primary", &row("a", &person.id.to_string()), &g, T0 + 1)
        .await
        .unwrap();
    let shown = |page: fs_core_objects_host::FeedPage| {
        page.entries
            .iter()
            .flat_map(|e| e.changes.iter())
            .filter(|c| c.field == "person")
            .filter_map(|c| c.new.clone())
            .collect::<Vec<LogValue>>()
    };
    let before = shown(h.feed(made.id, &mine, None, 10).await.unwrap());
    assert_eq!(before.len(), 1);
    assert_ne!(before[0], LogValue::Text(String::new()));
    h.delete("Person", person.id, person.revision, &g, T0 + 2)
        .await
        .unwrap();
    let after = shown(h.feed(made.id, &mine, None, 10).await.unwrap());
    assert_eq!(after, vec![LogValue::Text(String::new())]);
}

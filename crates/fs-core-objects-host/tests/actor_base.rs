//! The base kind `Actor`: a reference whose target is `Actor` accepts an object of any kind that extends it (judged by the real kind of the
//! object); a reference with ONE target still checks that the object is of exactly that kind.

mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{
    AiAccess, ComputedWord, FieldData, FieldType, GoneWord, KindSource, Sees, WordSet,
};
use support::{As, me};

const T0: i64 = 1_794_823_200_000;

fn kind(name: &str, title: &str, fields: Vec<FieldData>, sees: Vec<Sees>) -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: name.into(),
        key: String::new(),
        version: 1,
        title: title.into(),
        label: None,
        fields,
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        sees,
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

fn actor(name: &str, sees: Vec<Sees>) -> KindSource {
    let mut k = kind(name, "name", vec![], sees);
    k.extends = vec!["Actor".into()];
    k
}

/// `Person` (everybody sees it) and `Robot` (owner only) extend `Actor`; `Thing` does not; `Note` points at an `Actor` (`by`) and at a
/// `Person` (`one`).
async fn host() -> ObjectHost {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let thing = kind(
        "Thing",
        "title",
        vec![FieldData::required("title", FieldType::Text)],
        Vec::new(),
    );
    let mut note = kind(
        "Note",
        "title",
        vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional("by", FieldType::Ref),
            FieldData::optional("one", FieldType::Ref),
        ],
        vec![Sees::Shared],
    );
    note.on_gone = vec![("by".into(), GoneWord::Clear)];
    note.refs = vec![
        ("by".into(), "Actor".into()),
        ("one".into(), "Person".into()),
    ];
    h.register_module(
        "people",
        &[
            actor("Person", vec![Sees::Shared]),
            actor("Robot", Vec::new()),
            thing,
            note,
        ],
        &[],
        &[],
        0,
    )
    .await
    .unwrap();
    h
}

fn name(n: &str) -> Vec<(String, String)> {
    vec![("name".to_owned(), n.to_owned())]
}

fn note(field: &str, target: &str) -> Vec<(String, String)> {
    vec![
        ("title".to_owned(), "n".to_owned()),
        (field.to_owned(), target.to_owned()),
    ]
}

#[tokio::test]
async fn a_person_and_a_robot_both_fill_an_actor_field() {
    let h = host().await;
    let mine = me(1);
    let g = mine.write().unwrap();
    let person = h.create("Person", &name("p"), &g, T0).await.unwrap();
    let robot = h.create("Robot", &name("r"), &g, T0 + 1).await.unwrap();
    for target in [person.id, robot.id] {
        let made = h
            .create("Note", &note("by", &target.to_string()), &g, T0 + 2)
            .await;
        assert!(
            made.is_ok(),
            "{:?}",
            made.err().map(|e| e.code().to_owned())
        );
    }
}

#[tokio::test]
async fn a_kind_outside_the_ancestry_is_refused_in_an_actor_field() {
    let h = host().await;
    let mine = me(1);
    let g = mine.write().unwrap();
    let thing = h
        .create("Thing", &[("title".to_owned(), "t".to_owned())], &g, T0)
        .await
        .unwrap();
    let r = h
        .create("Note", &note("by", &thing.id.to_string()), &g, T0 + 1)
        .await;
    assert_eq!(r.unwrap_err().code(), "reference-unseen");
}

#[tokio::test]
async fn a_one_target_reference_still_refuses_an_object_of_another_kind() {
    let h = host().await;
    let mine = me(1);
    let g = mine.write().unwrap();
    let robot = h.create("Robot", &name("r"), &g, T0).await.unwrap();
    let r = h
        .create("Note", &note("one", &robot.id.to_string()), &g, T0 + 1)
        .await;
    assert_eq!(r.unwrap_err().code(), "reference-unseen");
}

#[tokio::test]
async fn an_owner_only_actor_of_another_person_is_refused_and_a_shared_one_is_accepted() {
    let h = host().await;
    let (first, second) = (me(1), me(2));
    let owner = first.write().unwrap();
    let other = second.write().unwrap();
    let person = h.create("Person", &name("p"), &owner, T0).await.unwrap();
    let robot = h.create("Robot", &name("r"), &owner, T0 + 1).await.unwrap();
    assert!(
        h.create("Note", &note("by", &person.id.to_string()), &other, T0 + 2)
            .await
            .is_ok()
    );
    let r = h
        .create("Note", &note("by", &robot.id.to_string()), &other, T0 + 3)
        .await;
    assert_eq!(r.unwrap_err().code(), "reference-unseen");
}

fn by_of(page: &fs_core_objects_host::RecordsPage) -> Vec<String> {
    page.records
        .iter()
        .filter_map(|r| r.values.iter().find(|(n, _)| n == "by"))
        .map(|(_, v)| v.clone())
        .collect()
}

#[tokio::test]
async fn an_actor_reads_empty_when_it_is_trashed_or_not_seen_by_the_asker() {
    let h = host().await;
    let (first, second) = (me(1), me(2));
    let owner = first.write().unwrap();
    let person = h.create("Person", &name("p"), &owner, T0).await.unwrap();
    let robot = h.create("Robot", &name("r"), &owner, T0 + 1).await.unwrap();
    h.create("Note", &note("by", &person.id.to_string()), &owner, T0 + 2)
        .await
        .unwrap();
    h.create("Note", &note("by", &robot.id.to_string()), &owner, T0 + 3)
        .await
        .unwrap();
    let _ = &second;
    // The owner sees both actors; a stranger sees the person (shared) and not the robot (owner only): that one reads empty.
    let mine = h.list_as("Note", 1, None, 10).await.unwrap();
    assert!(by_of(&mine).iter().all(|v| !v.is_empty()));
    let theirs = h.list_as("Note", 2, None, 10).await.unwrap();
    let shown = by_of(&theirs);
    assert_eq!(shown.iter().filter(|v| v.is_empty()).count(), 1);
    assert_eq!(shown.len(), 2);
    // A trashed person reads empty for everybody.
    h.delete("Person", person.id, person.revision, &owner, T0 + 4)
        .await
        .unwrap();
    let after = h.list_as("Note", 1, None, 10).await.unwrap();
    assert_eq!(by_of(&after).iter().filter(|v| v.is_empty()).count(), 1);
}

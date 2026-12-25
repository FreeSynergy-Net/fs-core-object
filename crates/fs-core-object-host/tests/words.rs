//! The words `create` and `list`: one record of a kind is written whole or not at all, and a list shows what the reader may see.

use fs_core_object_host::{KindSpec, ObjectHost, Refusal};
use fs_core_value::{PartyKind, PersonRef, Reference};
use fs_objects::read::Sight;
use fs_objects::spec::Logical::{Bool, FreeText, Int, Ref, Text, Utc};
use fs_objects::{Col, Domain, Step, Store, Table};

const T0: i64 = 1_794_823_200_000;

const TASK: Table = Table {
    name: "tasks_task",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::req("done", Bool),
        Col::opt("due", Utc),
        Col::opt("points", Int),
        Col::opt("note", FreeText),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const DOMAIN: Domain = Domain::new("tasks", "tasks", &[TASK], &[Step::Create(&[TASK])]);
type Case = (&'static str, Vec<(String, String)>, &'static str);

const SPEC: KindSpec = KindSpec {
    kind: "Task",
    table: &TASK,
    title: "title",
    read_only: &[],
    parts: &[],
};

fn person(n: u8) -> PersonRef {
    PersonRef {
        id: Reference::parse(&format!("urn:uuid:01927f00-0000-7000-8000-0000000000a{n}")).unwrap(),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    ObjectHost::new(store, vec![SPEC])
}

fn fields(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[tokio::test]
async fn a_created_record_is_listed_with_its_fields_as_text() {
    let h = host().await;
    let made = h
        .create(
            "Task",
            &fields(&[("title", "Write"), ("done", "false"), ("points", "3")]),
            &person(1),
            T0,
        )
        .await
        .unwrap();
    assert_eq!(made.revision, 1);
    let page = h.list("Task", &Sight::All, None, 10).await.unwrap();
    assert_eq!(page.records.len(), 1);
    let r = &page.records[0];
    assert_eq!((r.id, r.name.as_str(), r.revision), (made.id, "Write", 1));
    assert_eq!(
        r.values,
        fields(&[("title", "Write"), ("done", "0"), ("points", "3")]),
        "a field nobody said is absent"
    );
    assert_eq!(page.next, None);
}

#[tokio::test]
async fn a_refused_create_writes_nothing() {
    let h = host().await;
    let cases: [Case; 6] = [
        (
            "Nothing",
            fields(&[("title", "x"), ("done", "0")]),
            "kind-unknown",
        ),
        (
            "Task",
            fields(&[("title", "x"), ("done", "0"), ("color", "red")]),
            "field-unknown",
        ),
        (
            "Task",
            fields(&[("title", "x"), ("done", "0"), ("id", "x")]),
            "field-unknown",
        ),
        ("Task", fields(&[("title", "x")]), "field-missing"),
        (
            "Task",
            fields(&[("title", "x"), ("done", "maybe")]),
            "value-invalid",
        ),
        (
            "Task",
            fields(&[("title", "x"), ("done", "0"), ("points", "many")]),
            "value-invalid",
        ),
    ];
    for (kind, given, code) in cases {
        let r = h.create(kind, &given, &person(1), T0).await;
        assert_eq!(r.as_ref().map_err(Refusal::code), Err(code), "{given:?}");
    }
    assert!(
        h.list("Task", &Sight::All, None, 10)
            .await
            .unwrap()
            .records
            .is_empty(),
        "nothing of the refused creates is stored"
    );
}

#[tokio::test]
async fn an_invalid_value_names_its_field() {
    let h = host().await;
    let r = h
        .create(
            "Task",
            &fields(&[("title", "x"), ("done", "0"), ("due", "tomorrow")]),
            &person(1),
            T0,
        )
        .await;
    let Err(Refusal::Invalid(problems)) = r else {
        panic!("refused: {r:?}");
    };
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].field, "due");
}

#[tokio::test]
async fn a_list_pages_in_name_order_and_the_sight_hides_the_records_of_others() {
    let h = host().await;
    for (i, who) in [(1_u8, 1_u8), (2, 1), (3, 2)] {
        h.create(
            "Task",
            &fields(&[("title", &format!("task {i}")), ("done", "0")]),
            &person(who),
            T0 + i64::from(i),
        )
        .await
        .unwrap();
    }
    let first = h.list("Task", &Sight::All, None, 2).await.unwrap();
    assert_eq!(
        first
            .records
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["task 1", "task 2"]
    );
    let more = h
        .list("Task", &Sight::All, first.next.as_ref(), 2)
        .await
        .unwrap();
    assert_eq!(more.records.len(), 1);
    assert_eq!(more.records[0].name, "task 3");
    assert_eq!(more.next, None);
    let mine = h
        .list("Task", &Sight::Owners(vec![person(1)]), None, 10)
        .await
        .unwrap();
    assert_eq!(mine.records.len(), 2, "only the records of the owner");
    let nobody = h
        .list("Task", &Sight::Owners(Vec::new()), None, 10)
        .await
        .unwrap();
    assert_eq!(nobody.records.len(), 0);
}

#[tokio::test]
async fn a_list_of_an_unknown_kind_is_refused() {
    let h = host().await;
    let r = h.list("Nothing", &Sight::All, None, 10).await;
    assert_eq!(r.map(|_| ()).map_err(|e| e.code()), Err("kind-unknown"));
}

const SCORED: Table = Table {
    name: "scored_item",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::derived("score", Int, true),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};

#[tokio::test]
async fn a_derived_column_given_by_the_caller_is_refused_and_nothing_is_stored() {
    let store = Store::open(":memory:", 0).await.unwrap();
    let domain = Domain::new("scored", "scored", &[SCORED], &[Step::Create(&[SCORED])]);
    store.register_domain(&domain, 0).await.unwrap();
    let h = ObjectHost::new(
        store,
        vec![KindSpec {
            kind: "Item",
            table: &SCORED,
            title: "title",
            read_only: &[],
            parts: &[],
        }],
    );
    let refused = h
        .create(
            "Item",
            &fields(&[("title", "x"), ("score", "99")]),
            &person(1),
            T0,
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "field-unknown");
    assert_eq!(
        h.list("Item", &Sight::All, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        0
    );
    h.create("Item", &fields(&[("title", "x")]), &person(1), T0)
        .await
        .unwrap();
}

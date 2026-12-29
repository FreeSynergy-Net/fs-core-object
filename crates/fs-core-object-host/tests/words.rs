//! The words `create` and `list`: one record of a kind is written whole or not at all, and a list shows what the reader may see.

use fs_core_object_host::{KindData, ObjectHost, Refusal};
use fs_objects::spec::Logical::{Bool, FreeText, Int, Ref, Text, Utc};
use fs_objects::{Col, Domain, Step, Store, Table};

mod support;
use support::As;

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

fn spec() -> KindData {
    KindData::new("Task", &TASK, "title")
}

async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    ObjectHost::new(store, vec![spec()]).unwrap()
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
        .create_as(
            "Task",
            &fields(&[("title", "Write"), ("done", "false"), ("points", "3")]),
            1,
            T0,
        )
        .await
        .unwrap();
    assert_eq!(made.revision, 1);
    let page = h.list_as("Task", 1, None, 10).await.unwrap();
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
        let r = h.create_as(kind, &given, 1, T0).await;
        assert_eq!(r.as_ref().map_err(Refusal::code), Err(code), "{given:?}");
    }
    assert!(
        h.list_as("Task", 1, None, 10)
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
        .create_as(
            "Task",
            &fields(&[("title", "x"), ("done", "0"), ("due", "tomorrow")]),
            1,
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
    for (i, who) in [(1_u8, 1_u8), (2, 1), (3, 1), (4, 2)] {
        h.create_as(
            "Task",
            &fields(&[("title", &format!("task {i}")), ("done", "0")]),
            who,
            T0 + i64::from(i),
        )
        .await
        .unwrap();
    }
    let first = h.list_as("Task", 1, None, 2).await.unwrap();
    assert_eq!(
        first
            .records
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["task 1", "task 2"]
    );
    let more = h.list_as("Task", 1, first.next.as_ref(), 2).await.unwrap();
    assert_eq!(more.records.len(), 1);
    assert_eq!(more.records[0].name, "task 3");
    assert_eq!(more.next, None);
    let theirs = h.list_as("Task", 2, None, 10).await.unwrap();
    assert_eq!(theirs.records.len(), 1, "only the records of the owner");
    let nobody = h.list_as("Task", 3, None, 10).await.unwrap();
    assert_eq!(nobody.records.len(), 0);
}

#[tokio::test]
async fn a_list_of_an_unknown_kind_is_refused() {
    let h = host().await;
    let r = h.list_as("Nothing", 1, None, 10).await;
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
    let h = ObjectHost::new(store, vec![KindData::new("Item", &SCORED, "title")]).unwrap();
    let refused = h
        .create_as("Item", &fields(&[("title", "x"), ("score", "99")]), 1, T0)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "field-unknown");
    assert_eq!(
        h.list_as("Item", 1, None, 10).await.unwrap().records.len(),
        0
    );
    h.create_as("Item", &fields(&[("title", "x")]), 1, T0)
        .await
        .unwrap();
}

#[tokio::test]
// A run that a person started writes as its principal (tests/caller_run.rs); a run that an AI or a machine started is refused there.
async fn the_host_itself_refuses_a_delegated_or_non_person_call() {
    use fs_core_contract::Acting;
    let h = host().await;
    let given = fields(&[("title", "x"), ("done", "0")]);
    for (acting, delegated, code) in [
        (Acting::Ai, Some(2), "delegated-not-served"),
        (Acting::Ai, None, "actor-not-a-person"),
        (Acting::Machine, None, "actor-not-a-person"),
    ] {
        let verified = support::call(1, acting, delegated, true);
        let grant = verified.write().unwrap();
        let r = h.create("Task", &given, &grant, T0).await;
        assert_eq!(r.unwrap_err().code(), code);
        let listed = h.list("Task", &verified, None, 10).await;
        // A read an AI ceiling refuses answers like an absent record; a machine is no person.
        let read_code = if matches!(acting, Acting::Ai) && delegated.is_none() {
            "record-unseen"
        } else {
            code
        };
        assert_eq!(listed.unwrap_err().code(), read_code);
    }
    assert_eq!(
        h.list_as("Task", 1, None, 10).await.unwrap().records.len(),
        0
    );
}

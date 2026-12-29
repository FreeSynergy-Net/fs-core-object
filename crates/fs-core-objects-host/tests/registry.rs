//! The kinds of a running host: a kind from a module's sheet is added with no change to the host; a second description of a kind is refused.

mod plans_fixture;
mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use plans_fixture::{plan_spec, plans_store, tag_spec};
use support::As;

const T0: i64 = 1_794_823_200_000;

fn title(t: &str) -> Vec<(String, String)> {
    vec![("title".to_owned(), t.to_owned())]
}

#[tokio::test]
async fn a_kind_is_added_to_a_running_host_and_a_second_description_is_refused() {
    let host = ObjectHost::new(plans_store(":memory:").await, vec![plan_spec()]).unwrap();
    assert_eq!(host.kind_version("Tag"), None);
    let before = host.create_as("Tag", &title("urgent"), 1, T0).await;
    assert_eq!(before.unwrap_err().code(), "kind-unknown");
    host.register_kind(tag_spec().version(3)).unwrap();
    assert_eq!(host.kind_version("Tag"), Some(3));
    host.create_as("Tag", &title("urgent"), 1, T0)
        .await
        .unwrap();
    // A shared kind added at run time is shared at once, and the kinds already served are untouched.
    assert_eq!(
        host.list_as("Tag", 2, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        1
    );
    assert_eq!(host.kind_version("Plan"), Some(1));
    let again = host.register_kind(tag_spec());
    assert_eq!(again.unwrap_err().code(), "kind-exists");
    assert_eq!(
        host.kind_version("Tag"),
        Some(3),
        "the first description stays"
    );
}

#[tokio::test]
async fn a_kind_with_a_bad_column_or_a_repeated_kind_never_starts_a_host() {
    let twice = ObjectHost::new(
        plans_store(":memory:").await,
        vec![plan_spec(), plan_spec()],
    );
    assert_eq!(twice.err().map(|r| r.code()), Some("kind-exists"));
    let host = ObjectHost::new(plans_store(":memory:").await, Vec::<KindData>::new()).unwrap();
    assert_eq!(host.kind_version("Plan"), None);
}

#[tokio::test]
async fn two_kinds_over_one_table_are_refused_at_start_and_at_registration() {
    use fs_core_objects_host::PartSpec;
    // The tag kind over the PLAN table, and a plan whose part is the plan table itself.
    let same_table = KindData::new("Tag", &plans_fixture::PLAN, "title");
    let at_start = ObjectHost::new(
        plans_store(":memory:").await,
        vec![plan_spec(), same_table.clone()],
    );
    assert_eq!(at_start.err().map(|r| r.code()), Some("table-shared"));
    let host = ObjectHost::new(plans_store(":memory:").await, vec![plan_spec()]).unwrap();
    assert_eq!(
        host.register_kind(same_table).unwrap_err().code(),
        "table-shared"
    );
    let own_part = KindData::new("Tag", &plans_fixture::TAG, "title").part(PartSpec::new(
        "again",
        &plans_fixture::TAG,
        2,
    ));
    assert_eq!(
        host.register_kind(own_part).unwrap_err().code(),
        "table-shared"
    );
    assert_eq!(
        host.kind_version("Tag"),
        None,
        "a refused kind is not served"
    );
    host.register_kind(tag_spec()).unwrap();
}

#[tokio::test]
async fn a_table_name_is_lower_snake_case_so_two_spellings_of_one_table_cannot_exist() {
    use fs_core_objects_host::{check_kinds, check_tables};
    use fs_core_objects_store::spec::Logical::{Ref, Text};
    use fs_core_objects_store::{Col, Table};
    const SHOUT: Table = Table {
        name: "PLANS_TAG",
        cols: &[
            Col::req("id", Ref),
            Col::req("object", Ref),
            Col::req("title", Text),
        ],
        constraints: &[],
        indexes: &[],
    };
    let shouting = KindData::new("Tag", &SHOUT, "title");
    assert_eq!(
        check_kinds(&[shouting]).unwrap_err().code(),
        "column-name-invalid"
    );
    // The same table in two spellings is one table (a second line of defence of `check_tables`).
    let upper = KindData::new("Other", &SHOUT, "title");
    assert_eq!(
        check_tables(&[tag_spec(), upper]).unwrap_err().code(),
        "table-shared"
    );
}

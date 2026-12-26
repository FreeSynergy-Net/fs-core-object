//! The sample start: records of a `samples.toml` through the ordinary create, into a fresh store only; any problem is a named code.

mod plans_fixture;
mod support;

use fs_core_object_host::{SampleProblem, SampleSet};
use fs_core_value::{PartyKind, PersonRef};
use plans_fixture::plans;
use support::{As, person};

const T0: i64 = 1_794_823_200_000;

fn sample_person() -> PersonRef {
    PersonRef {
        id: person(7),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

const GOOD: &str = r#"
source = "plans.sample"

[[plan]]
id = "trip"
title = "Trip"
due-date = 1000
step-1-label = "book"
step-2-label = "pack"

[[plan]]
title = "Sub trip"
parent = "@trip"

[[tag]]
title = "urgent"
"#;

#[tokio::test]
async fn the_sample_records_are_made_with_their_parts_and_references() {
    let h = plans().await;
    let set = SampleSet::parse(GOOD).unwrap();
    assert_eq!(set.len(), 3);
    let ids = h.seed(&set, &sample_person(), T0).await.unwrap();
    assert_eq!(ids.len(), 3);
    // The sample person owns them: they are listed for that person and nobody else.
    assert_eq!(
        h.list_as("Plan", 7, None, 10).await.unwrap().records.len(),
        2
    );
    assert_eq!(
        h.list_as("Plan", 1, None, 10).await.unwrap().records.len(),
        0
    );
    let shown = h.list_as("Plan", 7, None, 10).await.unwrap().records;
    let trip = shown.iter().find(|r| r.name == "Trip").unwrap();
    assert!(trip.values.contains(&("due-date".into(), "1000".into())));
    assert!(
        trip.values
            .contains(&("step-2-label".into(), "pack".into()))
    );
    let sub = shown.iter().find(|r| r.name == "Sub trip").unwrap();
    assert!(sub.values.contains(&("parent".into(), ids[0].to_string())));
    // A second start into the same store is refused: a sample never goes into a store that holds objects.
    assert_eq!(
        h.seed(&set, &sample_person(), T0).await.unwrap_err(),
        SampleProblem::StoreNotEmpty
    );
}

#[tokio::test]
async fn a_bad_sample_is_a_named_problem_and_an_empty_set_is_no_start() {
    let shape = |text: &str| SampleSet::parse(text).unwrap_err().code();
    assert_eq!(shape("not toml ["), "sample-shape");
    assert_eq!(shape("plan = \"x\""), "sample-shape");
    assert_eq!(shape("[[plan]]\ntitle = [\"a\"]"), "sample-shape");
    assert_eq!(
        shape("[[plan]]\nid = \"a\"\n[[plan]]\nid = \"a\""),
        "sample-shape"
    );
    let h = plans().await;
    let person = sample_person();
    let run = |text: &'static str| {
        let (h, person) = (&h, &person);
        async move {
            h.seed(&SampleSet::parse(text).unwrap(), person, T0)
                .await
                .unwrap_err()
        }
    };
    assert_eq!(
        run("[[nothing]]\ntitle = \"x\"").await,
        SampleProblem::KindUnknown("nothing".into())
    );
    assert_eq!(
        run("[[plan]]\ntitle = \"x\"\nparent = \"@ghost\"").await,
        SampleProblem::ReferenceUnknown("ghost".into())
    );
    let refused = run("[[plan]]\ntitle = \"ok\"\n[[plan]]\ntitle = \"x\"\ncolor = \"red\"").await;
    assert_eq!(
        refused,
        SampleProblem::Refused("plan".into(), 2, "field-unknown")
    );
    let empty = SampleSet::parse("source = \"x\"").unwrap();
    assert!(empty.is_empty());
    assert_eq!(h.seed(&empty, &person, T0).await.unwrap(), Vec::new());
}

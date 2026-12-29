//! (feature `samples`) The sample start: records of a `samples.toml` through the ordinary create, as the fixed sample person, into a
//! fresh store only, in file order; any problem is a named code.

#![cfg(feature = "samples")]

mod plans_fixture;
mod support;

use fs_core_objects_host::{ObjectHost, SAMPLE_PERSON, SampleProblem, SampleSet};
use fs_core_value::Reference;
use plans_fixture::{plan_kinds, plans_store};
use support::{As, call_as};

const T0: i64 = 1_794_823_200_000;

/// The tag comes FIRST in the file and the plan after it: the kinds run in file order (not alphabetical), so `@urgent` is already known.
const GOOD: &str = r#"
source = "plans.sample"

[[tag]]
id = "urgent"
title = "urgent"

[[plan]]
id = "trip"
title = "Trip"
due-date = 1000
tag = "@urgent"
step-1-label = "book"
step-2-label = "pack"

[[plan]]
title = "Sub trip"
parent = "@trip"
"#;

async fn start(text: &str) -> Result<ObjectHost, SampleProblem> {
    let set = SampleSet::parse(text)?;
    ObjectHost::new_with_samples(plans_store(":memory:").await, plan_kinds(), &set, T0).await
}

#[tokio::test]
async fn the_sample_records_are_made_in_file_order_as_the_sample_person() {
    let h = start(GOOD).await.unwrap();
    let sample = call_as(Reference::parse(SAMPLE_PERSON).unwrap());
    let shown = h.list("Plan", &sample, None, 10).await.unwrap().records;
    assert_eq!(shown.len(), 2);
    let trip = shown.iter().find(|r| r.name == "Trip").unwrap();
    assert!(trip.values.contains(&("due-date".into(), "1000".into())));
    assert!(
        trip.values
            .contains(&("step-2-label".into(), "pack".into()))
    );
    assert!(trip.values.iter().any(|(n, _)| n == "tag"));
    let sub = shown.iter().find(|r| r.name == "Sub trip").unwrap();
    assert!(sub.values.iter().any(|(n, v)| n == "parent" && v.len() > 8));
    // Nobody else owns them: an ordinary person lists no plan (the plan kind is not shared).
    assert_eq!(
        h.list_as("Plan", 1, None, 10).await.unwrap().records.len(),
        0
    );
}

#[tokio::test]
async fn a_store_that_holds_objects_is_never_seeded() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("samples-not-empty.db");
    let _ = std::fs::remove_file(&dir);
    let path = dir.to_str().unwrap();
    {
        let h = ObjectHost::new(plans_store(path).await, plan_kinds()).unwrap();
        h.create_as("Plan", &[("title".into(), "real".into())], 1, T0)
            .await
            .unwrap();
    }
    let set = SampleSet::parse(GOOD).unwrap();
    let again = ObjectHost::new_with_samples(plans_store(path).await, plan_kinds(), &set, T0).await;
    assert_eq!(again.err(), Some(SampleProblem::StoreNotEmpty));
    let _ = std::fs::remove_file(&dir);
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
    let problem = |text: &'static str| async move { start(text).await.err().unwrap() };
    assert_eq!(
        problem("[[nothing]]\ntitle = \"x\"").await,
        SampleProblem::KindUnknown("nothing".into())
    );
    assert_eq!(
        problem("[[plan]]\ntitle = \"x\"\nparent = \"@ghost\"").await,
        SampleProblem::ReferenceUnknown("ghost".into())
    );
    assert_eq!(
        problem("[[plan]]\ntitle = \"ok\"\n[[plan]]\ntitle = \"x\"\ncolor = \"red\"").await,
        SampleProblem::Refused("plan".into(), 2, "field-unknown")
    );
    // An empty set starts a host with no record.
    assert!(start("source = \"x\"").await.is_ok());
}

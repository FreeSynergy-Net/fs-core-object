//! The log of a run, the refusals: the outcome bound, a spec that a generic word could defeat, and the generic append word on the steps part.

mod items_fixture;
mod run_log_fixture;
mod support;

use fs_core_object_host::{KindData, ModuleKey, ObjectHost, Refusal, RunLogSpec, StepRow};
use fs_core_value::ObjectId;
use fs_objects::Store;
use items_fixture::T0;
use run_log_fixture::{begin, done, runs, setup, spec, step};
use support::me;

#[tokio::test]
async fn a_spec_that_a_generic_word_could_defeat_is_refused_at_registration() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let loose_state = {
        let mut k = runs(5);
        k.word_written.clear();
        k.read_only.clear();
        k
    };
    let r = h
        .register_module_with("a", &[loose_state], &[("WorkflowRun", spec())], 0)
        .await;
    assert_eq!(r.unwrap_err().code(), "run-log-spec-wrong");
    let no_part = RunLogSpec::new("nothing", "state", &["running", "done"], 1, "done");
    let r = h
        .register_module_with("b", &[runs(5)], &[("WorkflowRun", no_part)], 0)
        .await;
    assert_eq!(r.unwrap_err().code(), "run-log-spec-wrong");
    let bad_ceiling = RunLogSpec::new("steps", "state", &["running", "done"], 1, "running");
    let r = h
        .register_module_with("c", &[runs(5)], &[("WorkflowRun", bad_ceiling)], 0)
        .await;
    assert_eq!(r.unwrap_err().code(), "run-log-spec-wrong");
}

async fn attempt(
    h: &ObjectHost,
    run: ObjectId,
    row: &StepRow,
    who: fs_core_door_client::Verified,
    key: &ModuleKey,
) -> Result<(), String> {
    h.run_step_done(
        "WorkflowRun",
        key,
        run,
        row,
        None,
        &who.write().unwrap(),
        T0 + 6,
    )
    .await
    .map(|_| ())
    .map_err(|e: Refusal| e.code().to_owned())
}

#[tokio::test]
async fn the_owner_cannot_append_to_the_steps_part_by_the_generic_append_word() {
    let (h, key) = setup(10).await;
    let run = begin(&h, &key).await;
    let mine = me(1);
    let forged = vec![vec![
        ("step".to_owned(), "forged".to_owned()),
        ("outcome".to_owned(), "yes".to_owned()),
        ("ended".to_owned(), "2026-12-28T10:00:00Z".to_owned()),
    ]];
    let r = h
        .part_append(
            "WorkflowRun",
            run,
            "steps",
            &forged,
            &mine.write().unwrap(),
            T0 + 7,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "word-not-offered");
    let shown = h.get("WorkflowRun", run, &mine).await.unwrap();
    assert!(!shown.values.iter().any(|(n, _)| n.starts_with("steps-")));
}

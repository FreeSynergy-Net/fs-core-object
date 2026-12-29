//! The log of a run: the steps are an append-only part of the header, the state moves forward only, one unit per step, the module's key
//! first, a chain that a person started, the owner of the run; the ceiling ends the run; the outcome is canonical and has an actor.

mod items_fixture;
mod run_log_fixture;
mod support;

use fs_connection_local_contract::Acting;
use run_log_fixture::{attempt, begin, done, run_reference, runs, setup, step};
use support::{call, me, run_call, run_call_as};

#[tokio::test]
async fn a_step_is_written_with_the_state_in_one_unit_and_only_once() {
    let (h, key) = setup(10).await;
    let run = begin(&h, &key).await;
    assert!(
        done(&h, &key, run, &step("first", None), None)
            .await
            .is_ok()
    );
    assert_eq!(
        done(&h, &key, run, &step("first", None), None)
            .await
            .unwrap_err(),
        "step-exists"
    );
    let (_, ceiling) = done(&h, &key, run, &step("second", Some("yes")), Some("done"))
        .await
        .unwrap();
    assert!(!ceiling);
    let row = h.get("WorkflowRun", run, &me(1)).await.unwrap();
    let shown: Vec<String> = row.values.iter().map(|(n, v)| format!("{n}={v}")).collect();
    assert!(shown.contains(&"state=done".to_owned()), "{shown:?}");
    assert!(shown.contains(&"steps-2-outcome=yes".to_owned()));
    assert!(shown.contains(&format!("steps-2-actor={}", run_reference(run).canonical())));
    assert!(shown.contains(&"steps-2-acting=run".to_owned()));
    assert!(!shown.iter().any(|s| s.starts_with("steps-1-actor")));
    // The run has ended: no step after the end.
    assert_eq!(
        done(&h, &key, run, &step("third", None), None)
            .await
            .unwrap_err(),
        "run-ended"
    );
}

#[tokio::test]
async fn the_state_goes_forward_only_and_only_to_a_known_state() {
    let (h, key) = setup(10).await;
    let run = begin(&h, &key).await;
    assert!(
        done(&h, &key, run, &step("a", None), Some("waiting"))
            .await
            .is_ok()
    );
    assert_eq!(
        done(&h, &key, run, &step("b", None), Some("running"))
            .await
            .unwrap_err(),
        "run-state-backward"
    );
    assert_eq!(
        done(&h, &key, run, &step("b", None), Some("sleeping"))
            .await
            .unwrap_err(),
        "run-state-unknown"
    );
    assert!(
        done(&h, &key, run, &step("b", None), Some("waiting"))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn the_row_that_reaches_the_ceiling_ends_the_run_refused() {
    let (h, key) = setup(2).await;
    let run = begin(&h, &key).await;
    assert!(!done(&h, &key, run, &step("a", None), None).await.unwrap().1);
    assert!(done(&h, &key, run, &step("b", None), None).await.unwrap().1);
    let row = h.get("WorkflowRun", run, &me(1)).await.unwrap();
    assert!(
        row.values
            .contains(&("state".to_owned(), "refused".to_owned()))
    );
    assert_eq!(
        done(&h, &key, run, &step("c", None), None)
            .await
            .unwrap_err(),
        "run-ended"
    );
}

#[tokio::test]
async fn only_the_modules_seat_for_the_owner_on_a_persons_chain_writes() {
    let (h, key) = setup(10).await;
    let other = h
        .register_module(
            "others",
            &[{
                let mut k = runs(5);
                k.kind = "OtherRun".into();
                k
            }],
            &[],
            &[],
            0,
        )
        .await
        .unwrap();
    let run = begin(&h, &key).await;
    let row = step("a", None);
    assert_eq!(
        attempt(&h, run, &row, run_call(4, Acting::Person, 1), &other)
            .await
            .unwrap_err(),
        "module-key-wrong"
    );
    for (who, code) in [
        (run_call(4, Acting::Ai, 1), "actor-not-a-person"),
        (run_call(4, Acting::Machine, 1), "actor-not-a-person"),
        (me(1), "actor-not-a-person"),
        (
            call(4, Acting::Machine, Some(1), true),
            "delegated-not-served",
        ),
        (run_call(4, Acting::Person, 2), "record-unseen"),
    ] {
        assert_eq!(attempt(&h, run, &row, who, &key).await.unwrap_err(), code);
    }
}

#[tokio::test]
async fn an_outcome_is_the_canonical_text_within_the_bound() {
    let (h, key) = setup(10).await;
    let run = begin(&h, &key).await;
    let long = format!("no:{}", "a".repeat(300));
    for bad in ["", "YES", "yes ", "no", "maybe", long.as_str()] {
        assert_eq!(
            done(&h, &key, run, &step("x", Some(bad)), None)
                .await
                .unwrap_err(),
            "outcome-invalid",
            "{bad:?}"
        );
    }
    assert!(
        done(&h, &key, run, &step("x", Some("not-yet:review")), None)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_run_steps_its_own_record_only_not_a_second_run_of_the_same_owner_and_module() {
    let (h, key) = setup(10).await;
    let run_a = begin(&h, &key).await;
    let run_b = begin(&h, &key).await;
    let row = step("a", None);
    // The stamp of run A names A: it steps A.
    assert!(done(&h, &key, run_a, &row, None).await.is_ok());
    // The same stamp on the record of run B is refused, and nothing is written there.
    let seat_of_a = run_call_as(run_reference(run_a), Acting::Person, 1);
    assert_eq!(
        attempt(&h, run_b, &row, seat_of_a, &key).await.unwrap_err(),
        "run-not-this-record"
    );
    assert!(done(&h, &key, run_b, &row, None).await.is_ok());
}

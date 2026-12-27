//! The kind that takes outcomes protects its own guard: the seat and the end state are written by no generic word, and a kind whose
//! description would let one write them is refused at registration.
//!
//! Pattern: Test over the real host with a kind described in code.

use fs_core_contract::Acting;

use crate::run_outcome_tests::{OUT, STEP, T0, given, host, put, step};
use crate::support::{me, person, run_call};
use crate::{KindData, PartSpec, RunOutcomeSpec};

#[tokio::test]
async fn no_generic_word_writes_the_seat_or_the_end_state() {
    let h = host().await;
    let id = step(&h, Some(5), "running").await;
    // A person's own create, and a person's and a run's update, are refused on both columns.
    let mine = me(1);
    let made = h
        .create(
            "RunStep",
            &given(Some(6), "running"),
            &mine.write().unwrap(),
            T0,
        )
        .await;
    assert_eq!(made.unwrap_err().code(), "field-read-only");
    let rev = h.get("RunStep", id, &mine).await.unwrap().revision;
    let run = run_call(3, Acting::Person, 1);
    for who in [&mine, &run] {
        for (col, v) in [
            ("seat", person(7).canonical()),
            ("state", "running".to_owned()),
        ] {
            let r = h
                .update(
                    "RunStep",
                    id,
                    rev,
                    &[(col.to_owned(), v)],
                    &who.write().unwrap(),
                    T0 + 3,
                )
                .await;
            assert_eq!(r.unwrap_err().code(), "field-read-only", "{col}");
        }
    }
    // The declared seat is still the one the plan wrote.
    let seat = run_call(5, Acting::Person, 1);
    assert!(put(&h, id, &seat, "yes").await.is_ok());
}

#[test]
fn a_kind_whose_seat_or_end_column_a_generic_word_could_write_is_refused() {
    let base = || {
        KindData::new("RunStep", &STEP, "title").part(
            PartSpec::new("outcome", &OUT, 1)
                .native_only(true)
                .append_only(true),
        )
    };
    let spec = || RunOutcomeSpec::new("outcome", "seat", "state", &["done"]);
    let code = |k: KindData| crate::check_kinds(&[k]).unwrap_err().code();
    assert_eq!(
        code(base().read_only(&["state"]).run_outcome(spec())),
        "run-outcome-spec-wrong"
    );
    assert_eq!(
        code(base().read_only(&["seat"]).run_outcome(spec())),
        "run-outcome-spec-wrong"
    );
    let not_a_column = RunOutcomeSpec::new("outcome", "nothing", "state", &["done"]);
    assert_eq!(
        code(
            base()
                .read_only(&["seat", "state"])
                .run_outcome(not_a_column)
        ),
        "run-outcome-spec-wrong"
    );
    let no_part = RunOutcomeSpec::new("other", "seat", "state", &["done"]);
    assert_eq!(
        code(base().read_only(&["seat", "state"]).run_outcome(no_part)),
        "run-outcome-spec-wrong"
    );
    let loose = KindData::new("RunStep", &STEP, "title")
        .part(PartSpec::new("outcome", &OUT, 1).native_only(true))
        .read_only(&["seat", "state"])
        .run_outcome(spec());
    assert_eq!(code(loose), "run-outcome-spec-wrong");
    crate::check_kinds(&[base().read_only(&["seat", "state"]).run_outcome(spec())]).unwrap();
}

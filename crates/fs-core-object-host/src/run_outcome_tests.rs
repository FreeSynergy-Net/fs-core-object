//! The outcome of a step of a run: stored once in the step record, by the machine seat declared for the step, for the person the run
//! acts for; a canonical outcome only; never after the end of the run; never by another seat, an AI, a person's own hand or a delegation.
//!
//! Pattern: Test over the real host with a kind described in code; the trusted create stands for the plan writer's word.

use crate::extra::Extra;
use crate::support::{call, me, person, run_call};
use crate::{KindData, ObjectHost, PartSpec, Refusal, RunOutcomeSpec};
use fs_core_contract::Acting;
use fs_core_value::{PartyKind, PersonRef};
use fs_objects::spec::Logical::{Int, Ref, Text};
use fs_objects::{Col, Domain, Step, Store, Table};

pub(crate) const T0: i64 = 1_794_823_200_000;

pub(crate) const STEP: Table = Table {
    name: "rsteps_step",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::opt("seat", Text),
        Col::opt("state", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
pub(crate) const OUT: Table = Table {
    name: "rsteps_outcome",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("position", Int),
        Col::req("rank", Text),
        Col::req("value", Text),
        Col::req("actor", Text),
        Col::req("acting", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &["CREATE UNIQUE INDEX rsteps_outcome_rank ON rsteps_outcome (object, rank)"],
};
const DOMAIN: Domain = Domain::new(
    "rsteps",
    "rsteps",
    &[STEP, OUT],
    &[Step::Create(&[STEP, OUT])],
);

pub(crate) async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let kind = KindData::new("RunStep", &STEP, "title")
        .part(
            PartSpec::new("outcome", &OUT, 1)
                .native_only(true)
                .append_only(true),
        )
        .read_only(&["seat", "state"])
        .run_outcome(RunOutcomeSpec::new(
            "outcome",
            "seat",
            "state",
            &["done", "refused"],
        ));
    ObjectHost::new(store, vec![kind]).unwrap()
}

pub(crate) fn given(seat: Option<u8>, state: &str) -> Vec<(String, String)> {
    let mut g = vec![
        ("title".to_owned(), "decide".to_owned()),
        ("state".to_owned(), state.to_owned()),
    ];
    if let Some(n) = seat {
        g.push(("seat".to_owned(), person(n).canonical()));
    }
    g
}

/// A step of person 1's run whose declared seat is person `seat` (or none).
pub(crate) async fn step(h: &ObjectHost, seat: Option<u8>, state: &str) -> fs_core_value::ObjectId {
    let owner = PersonRef {
        id: person(1),
        kind: PartyKind::Person,
        frozen_copy: None,
    };
    let trusted = ["seat".to_owned(), "state".to_owned()];
    h.create_trusted(
        "RunStep",
        &given(seat, state),
        &owner,
        T0,
        &trusted,
        Extra::default(),
    )
    .await
    .unwrap()
    .id
}

pub(crate) async fn put(
    h: &ObjectHost,
    id: fs_core_value::ObjectId,
    v: &fs_core_door_client::Verified,
    value: &str,
) -> Result<u64, String> {
    h.run_outcome_put("RunStep", id, value, &v.write().unwrap(), T0 + 1)
        .await
        .map(|c| c.revision)
        .map_err(|e: Refusal| e.code().to_owned())
}

#[tokio::test]
async fn the_declared_seat_stores_the_outcome_for_the_person_the_run_acts_for() {
    let h = host().await;
    let id = step(&h, Some(5), "running").await;
    let seat = run_call(5, Acting::Person, 1);
    assert!(put(&h, id, &seat, "yes").await.is_ok());
    let page = h.list("RunStep", &me(1), None, 10).await.unwrap();
    let shown: Vec<String> = page.records[0]
        .values
        .iter()
        .filter(|(n, _)| n.starts_with("outcome-"))
        .map(|(n, v)| format!("{n}={v}"))
        .collect();
    assert!(
        shown.contains(&"outcome-1-value=yes".to_owned()),
        "{shown:?}"
    );
    assert!(shown.contains(&format!("outcome-1-actor={}", person(5).canonical())));
    assert!(shown.contains(&"outcome-1-acting=run".to_owned()));
    // A run of a person's chain whose caller is the declared seat is accepted the same way.
    let id2 = step(&h, Some(6), "running").await;
    assert!(
        put(&h, id2, &run_call(6, Acting::Person, 1), "no:too-late")
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn another_seat_or_no_declared_seat_is_refused_alike() {
    let h = host().await;
    let declared = step(&h, Some(5), "running").await;
    let none = step(&h, None, "running").await;
    let other = run_call(6, Acting::Person, 1);
    assert_eq!(
        put(&h, declared, &other, "yes").await.unwrap_err(),
        "seat-not-declared"
    );
    let seat = run_call(5, Acting::Person, 1);
    assert_eq!(
        put(&h, none, &seat, "yes").await.unwrap_err(),
        "seat-not-declared"
    );
}

#[tokio::test]
async fn an_ai_a_machine_started_chain_a_persons_own_hand_and_a_delegation_are_refused() {
    let h = host().await;
    let id = step(&h, Some(5), "running").await;
    let refused = [
        (run_call(5, Acting::Ai, 1), "actor-not-a-person"),
        (run_call(5, Acting::Machine, 1), "actor-not-a-person"),
        (call(5, Acting::Ai, None, true), "actor-not-a-person"),
        (me(1), "actor-not-a-person"),
        (
            call(5, Acting::Machine, Some(1), true),
            "delegated-not-served",
        ),
    ];
    for (who, code) in refused {
        assert_eq!(put(&h, id, &who, "yes").await.unwrap_err(), code);
    }
}

#[tokio::test]
async fn only_the_canonical_text_of_an_outcome_within_the_bound_is_stored() {
    let h = host().await;
    let id = step(&h, Some(5), "running").await;
    let seat = run_call(5, Acting::Person, 1);
    let long = format!("no:{}", "a".repeat(300));
    for bad in [
        "",
        "YES",
        "yes ",
        "no",
        "nothing:x",
        "maybe",
        "no:Bad Word",
        long.as_str(),
    ] {
        assert_eq!(
            put(&h, id, &seat, bad).await.unwrap_err(),
            "outcome-invalid",
            "{bad:?}"
        );
    }
    assert!(put(&h, id, &seat, "not-yet:review").await.is_ok());
}

#[tokio::test]
async fn an_outcome_is_written_once_also_by_two_puts_at_once() {
    let h = host().await;
    let id = step(&h, Some(5), "running").await;
    let seat = run_call(5, Acting::Person, 1);
    let (a, b) = tokio::join!(put(&h, id, &seat, "yes"), put(&h, id, &seat, "no:other"));
    assert_eq!(
        [a.is_ok(), b.is_ok()].iter().filter(|x| **x).count(),
        1,
        "{a:?} {b:?}"
    );
    let lost = if a.is_ok() { b } else { a };
    assert_eq!(lost.unwrap_err(), "outcome-exists");
    assert_eq!(
        put(&h, id, &seat, "yes").await.unwrap_err(),
        "outcome-exists"
    );
}

#[tokio::test]
async fn an_ended_run_a_trashed_step_and_another_persons_step_take_no_outcome() {
    let h = host().await;
    let seat = run_call(5, Acting::Person, 1);
    let ended = step(&h, Some(5), "done").await;
    assert_eq!(put(&h, ended, &seat, "yes").await.unwrap_err(), "run-ended");
    let trashed = step(&h, Some(5), "running").await;
    let rev = h.get("RunStep", trashed, &me(1)).await.unwrap().revision;
    h.delete("RunStep", trashed, rev, &me(1).write().unwrap(), T0 + 2)
        .await
        .unwrap();
    assert_eq!(
        put(&h, trashed, &seat, "yes").await.unwrap_err(),
        "record-unseen"
    );
    let live = step(&h, Some(5), "running").await;
    let stranger = run_call(5, Acting::Person, 2);
    assert_eq!(
        put(&h, live, &stranger, "yes").await.unwrap_err(),
        "record-unseen"
    );
}

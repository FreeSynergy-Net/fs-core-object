//! Who a call writes as: a person as themselves; a RUN as its principal person, only when the chain started with a person; an AI, a
//! machine, a run that an AI or a machine started, and a delegated stamp (an AI for a person) are refused.

#![allow(clippy::many_single_char_names)]

mod items_fixture;
mod support;

use fs_connection_local_contract::Acting;
use fs_core_objects_host::ObjectHost;
use items_fixture::{T0, given, host};
use support::{As, call, me, run_call};

async fn tasks_of(h: &ObjectHost, who: u8) -> usize {
    h.list_as("Document", who, None, 10)
        .await
        .unwrap()
        .records
        .len()
}

#[tokio::test]
async fn a_run_started_by_a_person_writes_as_its_principal_and_nothing_else_does() {
    let h = host(10).await;
    // The run's caller is person 3; the person accountable (principal) is person 1; a person started the chain.
    let run = run_call(3, Acting::Person, 1);
    let g = run.write().unwrap();
    let made = h
        .create("Document", &given(&[("title", "from a run")]), &g, T0)
        .await
        .unwrap();
    // The record is the principal's, not the run's caller's.
    assert_eq!(tasks_of(&h, 1).await, 1);
    assert_eq!(tasks_of(&h, 3).await, 0);
    assert_eq!(made.revision, 1);
}

#[tokio::test]
async fn a_run_started_by_an_ai_or_a_machine_an_ai_a_machine_and_a_delegation_stay_refused() {
    let h = host(10).await;
    let row = given(&[("title", "x")]);
    for origin in [Acting::Ai, Acting::Machine] {
        let run = run_call(3, origin, 1);
        let g = run.write().unwrap();
        let r = h.create("Document", &row, &g, T0).await;
        assert_eq!(r.unwrap_err().code(), "actor-not-a-person", "{origin:?}");
    }
    for acting in [Acting::Ai, Acting::Machine] {
        let v = call(3, acting, None, true);
        let g = v.write().unwrap();
        let r = h.create("Document", &row, &g, T0).await;
        assert_eq!(r.unwrap_err().code(), "actor-not-a-person", "{acting:?}");
    }
    let delegated = call(3, Acting::Ai, Some(1), true);
    let g = delegated.write().unwrap();
    let r = h.create("Document", &row, &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "delegated-not-served");
    // A plain person still writes as themselves.
    let mine = me(2);
    let g = mine.write().unwrap();
    h.create("Document", &row, &g, T0).await.unwrap();
    assert_eq!(tasks_of(&h, 2).await, 1);
    assert_eq!(tasks_of(&h, 1).await, 0);
}

#[tokio::test]
async fn a_run_never_deletes_restores_or_purges_even_for_a_person_it_acts_for() {
    let h = host(10).await;
    let d = items_fixture::doc(&h, 1).await;
    let run = run_call(3, Acting::Person, 1);
    let g = run.write().unwrap();
    // The data words take the run as its principal; the words that destroy or change rights are a person's own hand.
    let del = h.delete("Document", d, 1, &g, T0 + 1).await;
    assert_eq!(del.unwrap_err().code(), "actor-not-a-person");
    let mine = me(1);
    let gm = mine.write().unwrap();
    h.delete("Document", d, 1, &gm, T0 + 2).await.unwrap();
    let res = h.restore("Document", d, &g, T0 + 3).await;
    assert_eq!(res.unwrap_err().code(), "actor-not-a-person");
}

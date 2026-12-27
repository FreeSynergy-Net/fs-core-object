//! The log of a run: the steps are an append-only part of the header, the state moves forward only, one unit per step, the module's key
//! first, a chain that a person started, the owner of the run; the ceiling ends the run; the outcome is canonical and has an actor.

mod items_fixture;
mod support;

use fs_core_contract::Acting;
use fs_core_object_host::{KindData, ModuleKey, ObjectHost, Refusal, RunLogSpec, StepRow};
use fs_core_value::ObjectId;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, PartSource, Sees, WordSet};
use fs_objects::Store;
use items_fixture::{T0, given};
use support::{call, me, person, run_call};

fn runs(ceiling: u32) -> KindSource {
    let text = |n: &str| FieldData::optional(n, FieldType::Text);
    KindSource {
        kind: "WorkflowRun".into(),
        key: String::new(),
        version: 1,
        title: "workflow".into(),
        label: None,
        fields: vec![
            FieldData::required("workflow", FieldType::Text),
            FieldData::optional(
                "state",
                FieldType::Enum(vec![
                    "running".into(),
                    "waiting".into(),
                    "done".into(),
                    "refused".into(),
                ]),
            ),
        ],
        parts: vec![PartSource {
            unique: vec![],
            names: vec![],
            refs: vec![],
            read_only: vec![],
            one_of: None,
            native_only: true,
            name: "steps".into(),
            max: ceiling,
            fields: vec![
                FieldData::required("step", FieldType::Text),
                text("answer"),
                text("outcome"),
                text("actor"),
                text("acting"),
                FieldData::required("ended", FieldType::Text),
            ],
        }],
        refs: vec![],
        read_only: vec!["state".into()],
        sees: Sees::Owner,
        sets: vec![
            WordSet::Records,
            WordSet::Trash,
            WordSet::Versions,
            WordSet::Read,
        ],
        ai_access: AiAccess::No,
        extends: vec![],
        forms: vec![],
        member: None,
        ordered_in: None,
        word_written: vec!["state".into()],
    }
}

fn spec() -> RunLogSpec {
    RunLogSpec::new(
        "steps",
        "state",
        &["running", "waiting", "done", "refused"],
        2,
        "refused",
    )
}

async fn setup(ceiling: u32) -> (ObjectHost, ModuleKey) {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let key = h
        .register_module_with("flows", &[runs(ceiling)], &[("WorkflowRun", spec())], 0)
        .await
        .unwrap();
    (h, key)
}

/// A run of person 1 made by the module's seat (a run that person 1 started, caller person 4).
async fn begin(h: &ObjectHost, key: &ModuleKey) -> ObjectId {
    let seat = run_call(4, Acting::Person, 1);
    h.module_create(
        "WorkflowRun",
        key,
        &given(&[("workflow", "new-task"), ("state", "running")]),
        &seat.write().unwrap(),
        T0,
    )
    .await
    .unwrap()
    .id
}

fn step(name: &str, outcome: Option<&str>) -> StepRow {
    StepRow {
        step: name.to_owned(),
        answer: None,
        outcome: outcome.map(str::to_owned),
        ended: "2026-12-28T10:00:00Z".to_owned(),
    }
}

async fn done(
    h: &ObjectHost,
    key: &ModuleKey,
    run: ObjectId,
    row: &StepRow,
    state: Option<&str>,
) -> Result<(u64, bool), String> {
    let seat = run_call(4, Acting::Person, 1);
    h.run_step_done(
        "WorkflowRun",
        key,
        run,
        row,
        state,
        &seat.write().unwrap(),
        T0 + 5,
    )
    .await
    .map(|d| (d.revision, d.ceiling))
    .map_err(|e: Refusal| e.code().to_owned())
}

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
    assert!(shown.contains(&format!("steps-2-actor={}", person(4).canonical())));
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

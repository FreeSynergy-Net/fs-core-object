//! The shared fixture of the run log rows (the sheet of a run, its spec, a set-up host and the helpers that write a step).

#![allow(
    dead_code,
    unused_imports,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::must_use_candidate
)]

use crate::items_fixture::{T0, given};
use crate::support::{person, run_call, run_call_as};
use fs_connection_local_contract::Acting;
use fs_core_objects_host::{KindData, ModuleKey, ObjectHost, Refusal, RunLogSpec, StepRow};
use fs_core_objects_store::Store;
use fs_core_value::ObjectId;
use fs_core_value::Reference;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, PartSource, Sees, WordSet};

pub fn runs(ceiling: u32) -> KindSource {
    let text = |n: &str| FieldData::optional(n, FieldType::Text);
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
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
        computed: vec![],
        one_per_owner: false,
        on_gone: vec![],
        follows: None,
        unique: Vec::new(),
    }
}

pub fn spec() -> RunLogSpec {
    RunLogSpec::new(
        "steps",
        "state",
        &["running", "waiting", "done", "refused"],
        2,
        "refused",
    )
}

pub async fn setup(ceiling: u32) -> (ObjectHost, ModuleKey) {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let key = h
        .register_module(
            "flows",
            &[runs(ceiling)],
            &[("WorkflowRun", spec())],
            &[],
            0,
        )
        .await
        .unwrap();
    (h, key)
}

/// A run of person 1 made by the module's seat (a run that person 1 started, caller person 4).
pub async fn begin(h: &ObjectHost, key: &ModuleKey) -> ObjectId {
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

pub fn step(name: &str, outcome: Option<&str>) -> StepRow {
    StepRow {
        step: name.to_owned(),
        answer: None,
        outcome: outcome.map(str::to_owned),
        ended: "2026-12-28T10:00:00Z".to_owned(),
    }
}

pub async fn done(
    h: &ObjectHost,
    key: &ModuleKey,
    run: ObjectId,
    row: &StepRow,
    state: Option<&str>,
) -> Result<(u64, bool), String> {
    let seat = run_call_as(run_reference(run), Acting::Person, 1);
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

pub async fn attempt(
    h: &ObjectHost,
    run: ObjectId,
    row: &StepRow,
    who: fs_door_client::Verified,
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

/// The reference of a run as its own stamp carries it (the caller): `urn:uuid:` and the record id.
pub fn run_reference(run: ObjectId) -> Reference {
    Reference::parse(&format!("urn:uuid:{run}")).unwrap()
}

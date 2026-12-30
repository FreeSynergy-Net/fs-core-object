//! `list` on a kind with no table: the timeline of the host word that serves it, as a records page, for the caller only.

mod support;
#[path = "support/tasks.rs"]
mod tasks;

use capnp::message::ReaderOptions;
use capnp::serialize;
use fs_connection_local::Handler;
use fs_connection_local_contract::Acting;
use fs_connection_local_contract::records_capnp::page;
use fs_connection_local_serve::{Decide, Served, Serving};
use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::{Domain, Step, Store};
use fs_core_value::Reference;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, ServedBy, WordSet};
use support::call as caller;
use tasks::{TASK, body, refused, word};
use tokio::runtime::Runtime;

struct Everything;

impl Decide for Everything {
    fn may(&self, _: &Reference, _: &str, _: &str, _: &str) -> bool {
        true
    }
}

fn activity() -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::ServedBy(ServedBy::PersonFeed),
        in_timeline: true,
        kind: "activity".into(),
        key: String::new(),
        version: 1,
        title: "at".into(),
        label: None,
        fields: vec![FieldData::required("at", FieldType::Text)],
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        sees: Sees::Owner,
        sets: vec![WordSet::Read],
        ai_access: AiAccess::No,
        extends: vec![],
        forms: vec![],
        member: None,
        ordered_in: None,
        word_written: vec![],
        computed: vec![],
        one_per_owner: false,
        on_gone: vec![],
        follows: None,
        unique: Vec::new(),
    }
}

fn serving(rt: &Runtime) -> Serving {
    let host = rt.block_on(async {
        let store = Store::open(":memory:", 0).await.unwrap();
        let domain = Domain::new("tasks", "tasks", &[TASK], &[Step::Create(&[TASK])]);
        store.register_domain(&domain, 0).await.unwrap();
        let host = ObjectHost::new(store, vec![KindData::new("Task", &TASK, "title")]).unwrap();
        host.register_module("feedmod", &[activity()], &[], &[], 0)
            .await
            .unwrap();
        host
    });
    Serving::new(
        host,
        rt.handle().clone(),
        vec![
            Served {
                module: "tasks",
                kind: "Task",
            },
            Served {
                module: "feedmod",
                kind: "activity",
            },
        ],
        Box::new(Everything),
    )
}

#[test]
fn the_timeline_lists_what_the_caller_did_and_nobody_elses() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    body(s.handle(
        &caller(1, Acting::Person, None, true),
        &word("tasks", "create", &[("title", "Write"), ("done", "0")]),
    ));
    let ask = word("feedmod", "list", &[]);
    let mine = body(s.handle(&caller(1, Acting::Person, None, true), &ask));
    let msg = serialize::read_message(&mut &mine[..], ReaderOptions::new()).unwrap();
    let records = msg
        .get_root::<page::Reader>()
        .unwrap()
        .get_records()
        .unwrap();
    assert_eq!(records.len(), 1);
    let paths: Vec<String> = records
        .get(0)
        .get_values()
        .unwrap()
        .iter()
        .map(|v| v.get_path().unwrap().to_str().unwrap().to_owned())
        .collect();
    assert_eq!(paths, ["at", "verb", "ofRecord"]);
    let yours = body(s.handle(&caller(2, Acting::Person, None, true), &ask));
    let msg = serialize::read_message(&mut &yours[..], ReaderOptions::new()).unwrap();
    assert_eq!(
        msg.get_root::<page::Reader>()
            .unwrap()
            .get_records()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn an_ai_seat_a_machine_and_a_bad_parameter_get_a_refusal() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    for acting in [Acting::Ai, Acting::Machine] {
        assert_eq!(
            refused(&s.handle(
                &caller(1, acting, None, true),
                &word("feedmod", "list", &[])
            )),
            "actor-not-a-person"
        );
    }
    let me = caller(1, Acting::Person, None, true);
    for (params, code) in [
        (&[("limit", "201")][..], "limit-invalid"),
        (&[("other", "x")][..], "field-unknown"),
        (&[("limit", "1"), ("limit", "2")][..], "field-repeated"),
    ] {
        assert_eq!(
            refused(&s.handle(&me, &word("feedmod", "list", params))),
            code
        );
    }
}

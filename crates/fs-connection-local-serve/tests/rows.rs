//! The words of a module over the serving layer, behind the real door client: who may write, what a call answers, and that the actor
//! never comes from the body.

mod support;
#[path = "support/tasks.rs"]
mod tasks;

use capnp::message::ReaderOptions;
use capnp::serialize;
use fs_core_command::Mode;
use fs_core_connector::Handler;
use fs_core_contract::Acting;
use fs_core_contract::records_capnp::{page, write_result};
use support::call as caller;
use tasks::{body, refused, serving, word, word_in};
use tokio::runtime::Runtime;

#[test]
fn a_person_creates_a_record_and_lists_it() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let me = caller(1, Acting::Person, None, true);
    let made = body(s.handle(
        &me,
        &word("tasks", "create", &[("title", "Write"), ("done", "0")]),
    ));
    let msg = serialize::read_message(&mut &made[..], ReaderOptions::new()).unwrap();
    let id = msg
        .get_root::<write_result::Reader>()
        .unwrap()
        .get_record()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let listed = body(s.handle(&me, &word("tasks", "list", &[])));
    let msg = serialize::read_message(&mut &listed[..], ReaderOptions::new()).unwrap();
    let p = msg.get_root::<page::Reader>().unwrap();
    let records = p.get_records().unwrap();
    assert_eq!(records.len(), 1);
    let r = records.get(0);
    assert_eq!(r.get_id().unwrap().to_str().unwrap(), id);
    assert_eq!(r.get_kind().unwrap().to_str().unwrap(), "Task");
    assert_eq!(r.get_revision().unwrap().to_str().unwrap(), "1");
    let first = r.get_values().unwrap().get(0);
    assert_eq!(first.get_path().unwrap().to_str().unwrap(), "title");
    assert_eq!(first.get_text().unwrap().to_str().unwrap(), "Write");
}

#[test]
fn only_a_person_writes_or_reads_and_a_stopped_door_stops_a_write() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let create = word("tasks", "create", &[("title", "x"), ("done", "0")]);
    // A run that a person started writes as its principal (host rows, tests/caller_run.rs); the serve line only needs the other ways.
    for acting in [Acting::Ai, Acting::Machine] {
        assert_eq!(
            refused(&s.handle(&caller(1, acting, None, true), &create)),
            "actor-not-a-person"
        );
        // A read the AI ceiling (`No` by default) refuses answers like an absent record; a machine is no person.
        let read = if acting == Acting::Ai {
            "record-unseen"
        } else {
            "actor-not-a-person"
        };
        assert_eq!(
            refused(&s.handle(&caller(1, acting, None, true), &word("tasks", "list", &[]))),
            read
        );
    }
    let stopped = caller(1, Acting::Person, None, false);
    assert_eq!(refused(&s.handle(&stopped, &create)), "writes-stopped");
    let page = body(s.handle(
        &caller(1, Acting::Person, None, true),
        &word("tasks", "list", &[]),
    ));
    let msg = serialize::read_message(&mut &page[..], ReaderOptions::new()).unwrap();
    assert_eq!(
        msg.get_root::<page::Reader>()
            .unwrap()
            .get_records()
            .unwrap()
            .len(),
        0,
        "nothing of the refused calls is stored"
    );
}

#[test]
fn a_list_shows_only_the_records_of_the_caller() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    for (n, title) in [(1_u8, "mine"), (2, "yours")] {
        body(s.handle(
            &caller(n, Acting::Person, None, true),
            &word("tasks", "create", &[("title", title), ("done", "0")]),
        ));
    }
    let listed = body(s.handle(
        &caller(2, Acting::Person, None, true),
        &word("tasks", "list", &[]),
    ));
    let msg = serialize::read_message(&mut &listed[..], ReaderOptions::new()).unwrap();
    let records = msg
        .get_root::<page::Reader>()
        .unwrap()
        .get_records()
        .unwrap();
    assert_eq!(records.len(), 1);
    let v = records.get(0).get_values().unwrap().get(0);
    assert_eq!(v.get_text().unwrap().to_str().unwrap(), "yours");
}

#[test]
fn a_bad_call_is_refused_with_a_stable_code() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let me = caller(1, Acting::Person, None, true);
    assert_eq!(refused(&s.handle(&me, b"garbage")), "command-malformed");
    assert_eq!(
        refused(&s.handle(&me, &word("notes", "create", &[]))),
        "word-unknown"
    );
    assert_eq!(
        refused(&s.handle(&me, &word("tasks", "fly", &[]))),
        "word-unknown"
    );
    assert_eq!(
        refused(&s.handle(&me, &word("tasks", "create", &[("title", "x")]))),
        "field-missing"
    );
    assert_eq!(
        refused(&s.handle(&me, &word("tasks", "list", &[("limit", "0")]))),
        "limit-invalid"
    );
    assert_eq!(
        refused(&s.handle(&me, &word("tasks", "list", &[("after", "nonsense")]))),
        "cursor-invalid"
    );
}

#[test]
fn a_rendered_command_never_writes_but_a_list_may_be_rendered() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let me = caller(1, Acting::Person, None, true);
    let render = word_in(
        Mode::Render,
        "tasks",
        "create",
        &[("title", "x"), ("done", "0")],
    );
    assert_eq!(refused(&s.handle(&me, &render)), "mode-not-act");
    let listed = body(s.handle(&me, &word_in(Mode::Render, "tasks", "list", &[])));
    let msg = serialize::read_message(&mut &listed[..], ReaderOptions::new()).unwrap();
    assert_eq!(
        msg.get_root::<page::Reader>()
            .unwrap()
            .get_records()
            .unwrap()
            .len(),
        0,
        "the rendered create stored nothing"
    );
}

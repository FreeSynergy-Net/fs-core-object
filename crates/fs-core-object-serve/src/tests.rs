//! The words of a module over the serving layer: who may write, what a call answers, and that the actor never comes from the body.

use super::*;
use crate::call::{Call, Grant};
use fs_core_connector::Answer;
use fs_core_object_host::ObjectHost;

use capnp::message::ReaderOptions;
use capnp::serialize;
use fs_core_command::{Command, Mode, ParamName, Target, encode};
use fs_core_contract::Acting;
use fs_core_contract::records_capnp::{page, write_result};
use fs_core_object_host::KindSpec;
use fs_core_value::{CheckedName, CommandWord, ModuleName, Reference};
use fs_objects::spec::Logical::{Bool, Ref, Text};
use fs_objects::{Col, Domain, Step, Store, Table};
use tokio::runtime::Runtime;

const TASK: Table = Table {
    name: "tasks_task",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::req("done", Bool),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const DOMAIN: Domain = Domain::new("tasks", "tasks", &[TASK], &[Step::Create(&[TASK])]);

fn serving(rt: &Runtime) -> Serving {
    let store = rt.block_on(async {
        let s = Store::open(":memory:", 0).await.unwrap();
        s.register_domain(&DOMAIN, 0).await.unwrap();
        s
    });
    let host = ObjectHost::new(
        store,
        vec![KindSpec {
            kind: "Task",
            table: &TASK,
            title: "title",
            read_only: &[],
            parts: &[],
        }],
    );
    Serving::new(
        host,
        rt.handle().clone(),
        vec![Served {
            module: "tasks",
            kind: "Task",
        }],
        Box::new(Rules),
    )
}

/// A verified call made up for the tests: the door itself has its own rows; here only what the host reads of a call matters.
struct Fake {
    actor: Reference,
    acting: Acting,
    may_write: bool,
    delegated: bool,
}

/// The decision of the tests: only the word `create`/`list` on `Task`, and never for the actor ending in `a9`.
struct Rules;

impl Decide for Rules {
    fn may(&self, actor: &Reference, module: &str, _word: &str, kind: &str) -> bool {
        module == "tasks" && kind == "Task" && !actor.to_string().ends_with("a9")
    }
}

impl Call for Fake {
    fn actor(&self) -> &Reference {
        &self.actor
    }
    fn acting(&self) -> Acting {
        self.acting
    }
    fn delegated(&self) -> bool {
        self.delegated
    }
    fn write(&self) -> Option<Grant> {
        self.may_write.then_some(Grant(()))
    }
}

fn caller(n: u8, acting: Acting) -> Fake {
    Fake {
        actor: Reference::parse(&format!("urn:uuid:01927f00-0000-7000-8000-0000000000a{n}"))
            .unwrap(),
        acting,
        may_write: true,
        delegated: false,
    }
}

fn call(module: &str, word: &str, params: &[(&str, &str)]) -> Vec<u8> {
    call_in(Mode::Act, module, word, params)
}

fn call_in(mode: Mode, module: &str, word: &str, params: &[(&str, &str)]) -> Vec<u8> {
    let target = Target::Word {
        module: ModuleName::parse(module).unwrap(),
        word: CommandWord::parse(word).unwrap(),
    };
    let params = params
        .iter()
        .map(|(n, v)| (ParamName::parse(n).unwrap(), (*v).to_owned()))
        .collect();
    encode(&Command::new(mode, target, params).unwrap()).unwrap()
}

fn body(a: Answer) -> Vec<u8> {
    match a {
        Answer::Body(b) => b,
        Answer::Refused(code) => panic!("refused: {code}"),
    }
}

fn refused(a: &Answer) -> &'static str {
    match a {
        Answer::Refused(code) => code,
        Answer::Body(_) => panic!("answered"),
    }
}

#[test]
fn a_person_creates_a_record_and_lists_it() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let me = caller(1, Acting::Person);
    let made = body(s.answer(
        &me,
        &call("tasks", "create", &[("title", "Write"), ("done", "0")]),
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
    let listed = body(s.answer(&me, &call("tasks", "list", &[])));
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
    let create = call("tasks", "create", &[("title", "x"), ("done", "0")]);
    for acting in [Acting::Ai, Acting::Machine, Acting::Run] {
        assert_eq!(
            refused(&s.answer(&caller(1, acting), &create)),
            "actor-not-a-person"
        );
        assert_eq!(
            refused(&s.answer(&caller(1, acting), &call("tasks", "list", &[]))),
            "actor-not-a-person"
        );
    }
    let mut stopped = caller(1, Acting::Person);
    stopped.may_write = false;
    assert_eq!(refused(&s.answer(&stopped, &create)), "writes-stopped");
    let page = body(s.answer(&caller(1, Acting::Person), &call("tasks", "list", &[])));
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
        body(s.answer(
            &caller(n, Acting::Person),
            &call("tasks", "create", &[("title", title), ("done", "0")]),
        ));
    }
    let listed = body(s.answer(&caller(2, Acting::Person), &call("tasks", "list", &[])));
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
    let me = caller(1, Acting::Person);
    assert_eq!(refused(&s.answer(&me, b"garbage")), "command-malformed");
    assert_eq!(
        refused(&s.answer(&me, &call("notes", "create", &[]))),
        "word-unknown"
    );
    assert_eq!(
        refused(&s.answer(&me, &call("tasks", "fly", &[]))),
        "word-unknown"
    );
    assert_eq!(
        refused(&s.answer(&me, &call("tasks", "create", &[("title", "x")]))),
        "field-missing"
    );
    assert_eq!(
        refused(&s.answer(&me, &call("tasks", "list", &[("limit", "0")]))),
        "limit-invalid"
    );
    assert_eq!(
        refused(&s.answer(&me, &call("tasks", "list", &[("after", "nonsense")]))),
        "cursor-invalid"
    );
}

#[test]
fn a_rendered_command_never_writes_but_a_list_may_be_rendered() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let me = caller(1, Acting::Person);
    let render = call_in(
        Mode::Render,
        "tasks",
        "create",
        &[("title", "x"), ("done", "0")],
    );
    assert_eq!(refused(&s.answer(&me, &render)), "mode-not-act");
    let listed = body(s.answer(&me, &call_in(Mode::Render, "tasks", "list", &[])));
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

#[test]
fn a_delegated_stamp_and_a_forbidden_word_are_refused_and_store_nothing() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let create = call("tasks", "create", &[("title", "x"), ("done", "0")]);
    let mut delegated = caller(1, Acting::Person);
    delegated.delegated = true;
    assert_eq!(
        refused(&s.answer(&delegated, &create)),
        "delegated-not-served"
    );
    assert_eq!(
        refused(&s.answer(&delegated, &call("tasks", "list", &[]))),
        "delegated-not-served"
    );
    let barred = caller(9, Acting::Person);
    assert_eq!(refused(&s.answer(&barred, &create)), "word-not-allowed");
    assert_eq!(
        refused(&s.answer(&barred, &call("tasks", "list", &[]))),
        "word-not-allowed"
    );
    let page = body(s.answer(&caller(1, Acting::Person), &call("tasks", "list", &[])));
    let msg = serialize::read_message(&mut &page[..], ReaderOptions::new()).unwrap();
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
fn a_create_answers_the_revision_after_it() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let made = body(s.answer(
        &caller(1, Acting::Person),
        &call("tasks", "create", &[("title", "x"), ("done", "0")]),
    ));
    let msg = serialize::read_message(&mut &made[..], ReaderOptions::new()).unwrap();
    let change = msg
        .get_root::<write_result::Reader>()
        .unwrap()
        .get_change()
        .unwrap();
    assert_eq!(change.get_revision().unwrap().to_str().unwrap(), "1");
}

/// A decider that allows nothing: the shape a missing permission store takes, so every create and list is refused (fail closed).
struct Nothing;

impl Decide for Nothing {
    fn may(&self, _: &Reference, _: &str, _: &str, _: &str) -> bool {
        false
    }
}

#[test]
fn a_decider_that_allows_nothing_refuses_every_create_and_list() {
    let rt = Runtime::new().unwrap();
    let mut s = serving(&rt);
    s.decide = Box::new(Nothing);
    let me = caller(1, Acting::Person);
    for word in [
        call("tasks", "create", &[("title", "x"), ("done", "0")]),
        call("tasks", "list", &[]),
    ] {
        assert_eq!(refused(&s.answer(&me, &word)), "word-not-allowed");
    }
}

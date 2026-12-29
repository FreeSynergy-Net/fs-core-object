//! Who may use a word: a delegated stamp, a forbidden person, a decider that allows nothing, and the revision a create answers.

mod support;
#[path = "support/tasks.rs"]
mod tasks;

use capnp::message::ReaderOptions;
use capnp::serialize;
use fs_connection_local::Handler;
use fs_connection_local_contract::Acting;
use fs_connection_local_contract::records_capnp::{page, write_result};
use fs_connection_local_serve::Decide;
use fs_core_value::Reference;
use support::call as caller;
use tasks::{body, refused, serving, serving_with, word};
use tokio::runtime::Runtime;

#[test]
fn a_delegated_stamp_and_a_forbidden_word_are_refused_and_store_nothing() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let create = word("tasks", "create", &[("title", "x"), ("done", "0")]);
    let delegated = caller(1, Acting::Ai, Some(2), true);
    assert_eq!(
        refused(&s.handle(&delegated, &create)),
        "delegated-not-served"
    );
    assert_eq!(
        refused(&s.handle(&delegated, &word("tasks", "list", &[]))),
        "delegated-not-served"
    );
    let barred = caller(9, Acting::Person, None, true);
    assert_eq!(refused(&s.handle(&barred, &create)), "word-not-allowed");
    assert_eq!(
        refused(&s.handle(&barred, &word("tasks", "list", &[]))),
        "word-not-allowed"
    );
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
        0
    );
}

#[test]
fn a_create_answers_the_revision_after_it() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let made = body(s.handle(
        &caller(1, Acting::Person, None, true),
        &word("tasks", "create", &[("title", "x"), ("done", "0")]),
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
    let s = serving_with(&rt, Box::new(Nothing));
    let me = caller(1, Acting::Person, None, true);
    for word in [
        word("tasks", "create", &[("title", "x"), ("done", "0")]),
        word("tasks", "list", &[]),
    ] {
        assert_eq!(refused(&s.handle(&me, &word)), "word-not-allowed");
    }
}

/// A person who may read a kind but not write it: the shape of a shared kind (languages), whose records only its maintainers create.
struct ReadersOnly;

impl Decide for ReadersOnly {
    fn may(&self, _: &Reference, _: &str, word: &str, _: &str) -> bool {
        word == "list"
    }
}

#[test]
fn a_person_who_may_list_a_kind_but_not_create_it_creates_nothing() {
    let rt = Runtime::new().unwrap();
    let s = serving_with(&rt, Box::new(ReadersOnly));
    let me = caller(1, Acting::Person, None, true);
    let create = word("tasks", "create", &[("title", "x"), ("done", "0")]);
    assert_eq!(refused(&s.handle(&me, &create)), "word-not-allowed");
    let listed = body(s.handle(&me, &word("tasks", "list", &[])));
    let msg = serialize::read_message(&mut &listed[..], ReaderOptions::new()).unwrap();
    assert_eq!(
        msg.get_root::<page::Reader>()
            .unwrap()
            .get_records()
            .unwrap()
            .len(),
        0
    );
}

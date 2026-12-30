//! The word `changes` over the serving layer, behind the real door client: the feed of one record as a `ChangesPage`, with the sight of the
//! caller, the bounds, and no parameter that is silently ignored.

mod support;
#[path = "support/tasks.rs"]
mod tasks;

use capnp::message::ReaderOptions;
use capnp::serialize;
use fs_connection_local::Handler;
use fs_connection_local_contract::Acting;
use fs_connection_local_contract::change_capnp::{ChangeKind, changes_page};
use fs_connection_local_contract::records_capnp::write_result;
use support::call as caller;
use tasks::{body, refused, serving, word};
use tokio::runtime::Runtime;

fn made(s: &fs_connection_local_serve::Serving, n: u8) -> String {
    let out = body(s.handle(
        &caller(n, Acting::Person, None, true),
        &word("tasks", "create", &[("title", "Write"), ("done", "0")]),
    ));
    let msg = serialize::read_message(&mut &out[..], ReaderOptions::new()).unwrap();
    msg.get_root::<write_result::Reader>()
        .unwrap()
        .get_record()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned()
}

#[test]
fn the_owner_reads_the_create_of_a_record_as_a_changes_page() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let id = made(&s, 1);
    let out = body(s.handle(
        &caller(1, Acting::Person, None, true),
        &word("tasks", "changes", &[("scope", &id)]),
    ));
    let msg = serialize::read_message(&mut &out[..], ReaderOptions::new()).unwrap();
    let page = msg.get_root::<changes_page::Reader>().unwrap();
    let items = page.get_items().unwrap();
    assert_eq!(items.len(), 1);
    let item = items.get(0);
    assert_eq!(item.get_object().unwrap().to_str().unwrap(), id);
    assert_eq!(item.get_kind().unwrap(), ChangeKind::Create);
    assert_eq!(page.get_next().unwrap().get_opaque().unwrap().len(), 0);
}

#[test]
fn a_stranger_sees_nothing_of_it_and_an_ai_seat_nothing_at_all() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let id = made(&s, 1);
    let ask = word("tasks", "changes", &[("scope", &id)]);
    assert_eq!(
        refused(&s.handle(&caller(2, Acting::Person, None, true), &ask)),
        "record-unseen"
    );
    for acting in [Acting::Ai, Acting::Machine] {
        assert_eq!(
            refused(&s.handle(&caller(1, acting, None, true), &ask)),
            "actor-not-a-person"
        );
    }
}

#[test]
fn bad_parameters_are_refused_never_ignored() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let id = made(&s, 1);
    let me = caller(1, Acting::Person, None, true);
    let cases: [(&[(&str, &str)], &str); 6] = [
        (&[], "scope-missing"),
        (&[("scope", "nope")], "scope-invalid"),
        (&[("scope", &id), ("limit", "201")], "limit-invalid"),
        (&[("scope", &id), ("limit", "0")], "limit-invalid"),
        (&[("scope", &id), ("run", "r1")], "run-unsupported"),
        (&[("scope", &id), ("other", "x")], "field-unknown"),
    ];
    for (params, code) in cases {
        assert_eq!(
            refused(&s.handle(&me, &word("tasks", "changes", params))),
            code
        );
    }
}

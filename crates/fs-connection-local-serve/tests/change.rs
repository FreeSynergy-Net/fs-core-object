//! The words `update`, `delete` and `restore` over the serving layer: id and expected revision, one owner, stable codes.

mod support;
#[path = "support/tasks.rs"]
mod tasks;

use capnp::message::ReaderOptions;
use capnp::serialize;
use fs_connection_local::{Answer, Handler};
use fs_connection_local_contract::Acting;
use fs_connection_local_contract::records_capnp::{page, write_result};
use support::call as caller;
use tasks::{body, refused, serving, word};
use tokio::runtime::Runtime;

fn made(a: Answer) -> (String, String) {
    let b = body(a);
    let msg = serialize::read_message(&mut &b[..], ReaderOptions::new()).unwrap();
    let r = msg.get_root::<write_result::Reader>().unwrap();
    let id = r.get_record().unwrap().to_str().unwrap().to_owned();
    let rev = r
        .get_change()
        .unwrap()
        .get_revision()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    (id, rev)
}

fn titles(a: Answer) -> Vec<String> {
    let b = body(a);
    let msg = serialize::read_message(&mut &b[..], ReaderOptions::new()).unwrap();
    let records = msg
        .get_root::<page::Reader>()
        .unwrap()
        .get_records()
        .unwrap();
    (0..records.len())
        .map(|i| {
            let v = records.get(i).get_values().unwrap().get(0);
            v.get_text().unwrap().to_str().unwrap().to_owned()
        })
        .collect()
}

#[test]
fn a_record_is_updated_deleted_and_restored_by_its_owner_under_the_seen_revision() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let me = caller(1, Acting::Person, None, true);
    let (id, rev) = made(s.handle(
        &me,
        &word("tasks", "create", &[("title", "one"), ("done", "0")]),
    ));
    assert_eq!(rev, "1");
    let (_, rev) = made(s.handle(
        &me,
        &word(
            "tasks",
            "update",
            &[("id", &id), ("expect", "1"), ("title", "two")],
        ),
    ));
    assert_eq!(rev, "2");
    assert_eq!(titles(s.handle(&me, &word("tasks", "list", &[]))), ["two"]);
    let stale = word(
        "tasks",
        "update",
        &[("id", &id), ("expect", "1"), ("title", "late")],
    );
    assert_eq!(refused(&s.handle(&me, &stale)), "changed");
    let other = caller(2, Acting::Person, None, true);
    let theirs = word("tasks", "delete", &[("id", &id), ("expect", "2")]);
    assert_eq!(refused(&s.handle(&other, &theirs)), "record-unseen");
    let (_, rev) = made(s.handle(&me, &theirs));
    assert_eq!(rev, "3");
    assert_eq!(titles(s.handle(&me, &word("tasks", "list", &[]))).len(), 0);
    let (_, rev) = made(s.handle(&me, &word("tasks", "restore", &[("id", &id)])));
    assert_eq!(rev, "4");
    assert_eq!(titles(s.handle(&me, &word("tasks", "list", &[]))), ["two"]);
}

#[test]
fn a_bad_change_is_refused_with_a_stable_code_and_a_stopped_door_stops_it() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let me = caller(1, Acting::Person, None, true);
    let (id, _) = made(s.handle(
        &me,
        &word("tasks", "create", &[("title", "one"), ("done", "0")]),
    ));
    for (params, code) in [
        (vec![("expect", "1"), ("title", "x")], "id-missing"),
        (
            vec![("id", "nonsense"), ("expect", "1"), ("title", "x")],
            "id-invalid",
        ),
        (vec![("id", id.as_str()), ("title", "x")], "expect-missing"),
        (
            vec![("id", id.as_str()), ("expect", "x"), ("title", "x")],
            "expect-invalid",
        ),
        (vec![("id", id.as_str()), ("expect", "1")], "field-missing"),
        (
            vec![("id", id.as_str()), ("expect", "1"), ("color", "red")],
            "field-unknown",
        ),
    ] {
        let r = refused(&s.handle(&me, &word("tasks", "update", &params)));
        assert_eq!(r, code);
    }
    let stopped = caller(1, Acting::Person, None, false);
    let update = word(
        "tasks",
        "update",
        &[("id", &id), ("expect", "1"), ("title", "x")],
    );
    assert_eq!(refused(&s.handle(&stopped, &update)), "writes-stopped");
    assert_eq!(titles(s.handle(&me, &word("tasks", "list", &[]))), ["one"]);
}

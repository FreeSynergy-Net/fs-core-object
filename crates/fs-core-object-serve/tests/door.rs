//! The serving layer behind the REAL door client: a call is a signed stamp checked by `DoorClient::verify`, and what the host does with
//! it (who owns a record, delegated and AI stamps, a body that names another person) is proven on that `Verified`, not on a made-up call.

mod support;

use capnp::message::ReaderOptions;
use capnp::serialize;
use fs_core_command::{Command, Mode, ParamName, Target, encode as encode_command};
use fs_core_connector::{Answer, Handler};
use fs_core_contract::Acting;
use fs_core_contract::records_capnp::page;
use fs_core_object_host::{KindSpec, ObjectHost};
use fs_core_object_serve::{Decide, Served, Serving};
use fs_core_value::{CheckedName, CommandWord, ModuleName, Reference};
use fs_objects::spec::Logical::{Ref, Text};
use fs_objects::{Col, Domain, Step, Store, Table};
use support::{call, me};
use tokio::runtime::Runtime;

const NOTE: Table = Table {
    name: "notes_note",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::opt("owner", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};

struct Allow;

impl Decide for Allow {
    fn may(&self, _: &Reference, module: &str, _: &str, kind: &str) -> bool {
        module == "notes" && kind == "Note"
    }
}

fn serving(rt: &Runtime) -> Serving {
    let store = rt.block_on(async {
        let s = Store::open(":memory:", 0).await.unwrap();
        let d = Domain::new("notes", "notes", &[NOTE], &[Step::Create(&[NOTE])]);
        s.register_domain(&d, 0).await.unwrap();
        s
    });
    let host = ObjectHost::new(
        store,
        vec![KindSpec {
            kind: "Note",
            table: &NOTE,
            title: "title",
            read_only: &[],
            parts: &[],
            refs: &[],
            shared: false,
        }],
    )
    .unwrap();
    Serving::new(
        host,
        rt.handle().clone(),
        vec![Served {
            module: "notes",
            kind: "Note",
        }],
        Box::new(Allow),
    )
}

fn word(word: &str, params: &[(&str, &str)]) -> Vec<u8> {
    let target = Target::Word {
        module: ModuleName::parse("notes").unwrap(),
        word: CommandWord::parse(word).unwrap(),
    };
    let params = params
        .iter()
        .map(|(n, v)| (ParamName::parse(n).unwrap(), (*v).to_owned()))
        .collect();
    encode_command(&Command::new(Mode::Act, target, params).unwrap()).unwrap()
}

fn shown(a: Answer) -> usize {
    let Answer::Body(b) = a else {
        panic!("refused")
    };
    let msg = serialize::read_message(&mut &b[..], ReaderOptions::new()).unwrap();
    msg.get_root::<page::Reader>()
        .unwrap()
        .get_records()
        .unwrap()
        .len() as usize
}

fn code(a: &Answer) -> &'static str {
    match a {
        Answer::Refused(c) => c,
        Answer::Body(_) => panic!("answered"),
    }
}

#[test]
fn the_owner_of_a_record_is_the_stamp_never_a_param_of_the_body() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let mine = me(1);
    // The body names another person in a field called `owner`: it is stored as plain text and changes no owner.
    let made = s.handle(
        &mine,
        &word(
            "create",
            &[
                ("title", "mine"),
                ("owner", "urn:uuid:01927f00-0000-7000-8000-0000000000a2"),
            ],
        ),
    );
    assert!(matches!(made, Answer::Body(_)));
    assert_eq!(shown(s.handle(&mine, &word("list", &[]))), 1);
    let other = me(2);
    assert_eq!(
        shown(s.handle(&other, &word("list", &[]))),
        0,
        "the person named in the body does not own it"
    );
}

#[test]
fn a_delegated_or_ai_stamp_through_the_real_client_creates_and_lists_nothing() {
    let rt = Runtime::new().unwrap();
    let s = serving(&rt);
    let create = word("create", &[("title", "x")]);
    let delegated = call(1, Acting::Ai, Some(2), true);
    assert_eq!(code(&s.handle(&delegated, &create)), "delegated-not-served");
    assert_eq!(
        code(&s.handle(&delegated, &word("list", &[]))),
        "delegated-not-served"
    );
    let ai = call(1, Acting::Ai, None, true);
    assert_eq!(code(&s.handle(&ai, &create)), "actor-not-a-person");
    assert_eq!(
        code(&s.handle(&ai, &word("list", &[]))),
        "actor-not-a-person"
    );
    let mine = me(1);
    assert_eq!(
        shown(s.handle(&mine, &word("list", &[]))),
        0,
        "nothing stored"
    );
}

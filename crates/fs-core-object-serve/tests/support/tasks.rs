//! The `tasks` module of the serving rows: its table, a serving layer over it, and small builders of commands and answers.

#![allow(dead_code)]

use fs_core_command::{Command, Mode, ParamName, Target, encode};
use fs_core_connector::Answer;
use fs_core_object_host::{KindSpec, ObjectHost};
use fs_core_object_serve::{Decide, Served, Serving};
use fs_core_value::{CheckedName, CommandWord, ModuleName, Reference};
use fs_objects::spec::Logical::{Bool, Ref, Text};
use fs_objects::{Col, Domain, Step, Store, Table};
use tokio::runtime::Runtime;

use crate::support::person;

pub const TASK: Table = Table {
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

pub fn serving(rt: &Runtime) -> Serving {
    serving_with(rt, Box::new(Rules))
}

pub fn serving_with(rt: &Runtime, decide: Box<dyn Decide>) -> Serving {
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
            refs: &[],
            shared: false,
        }],
    )
    .unwrap();
    Serving::new(
        host,
        rt.handle().clone(),
        vec![Served {
            module: "tasks",
            kind: "Task",
        }],
        decide,
    )
}

/// The decision of the tests: only the module `tasks` and kind `Task`, and never for the person 9.
pub struct Rules;

impl Decide for Rules {
    fn may(&self, actor: &Reference, module: &str, _word: &str, kind: &str) -> bool {
        module == "tasks" && kind == "Task" && *actor != person(9)
    }
}

pub fn word(module: &str, word: &str, params: &[(&str, &str)]) -> Vec<u8> {
    word_in(Mode::Act, module, word, params)
}

pub fn word_in(mode: Mode, module: &str, word: &str, params: &[(&str, &str)]) -> Vec<u8> {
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

pub fn body(a: Answer) -> Vec<u8> {
    match a {
        Answer::Body(b) => b,
        Answer::Refused(code) => panic!("refused: {code}"),
    }
}

pub fn refused(a: &Answer) -> &'static str {
    match a {
        Answer::Refused(code) => code,
        Answer::Body(_) => panic!("answered"),
    }
}

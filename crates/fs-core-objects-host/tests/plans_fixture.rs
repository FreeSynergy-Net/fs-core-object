//! The plans fixture of the host tests: a kind with a part, references, a read-only field and a shared tag kind.

#![allow(dead_code, clippy::missing_panics_doc, clippy::must_use_candidate)]

use fs_core_objects_host::{KindData, ObjectHost, PartSpec};
use fs_core_objects_store::spec::Logical::{Int, Ref, Text, Utc};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};

pub const PLAN: Table = Table {
    name: "plans_plan",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::opt("due_date", Utc),
        Col::opt("status", Text),
        Col::opt("parent", Ref),
        Col::opt("tag", Ref),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const STEP: Table = Table {
    name: "plans_step",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("position", Int),
        Col::req("rank", Text),
        Col::req("label", Text),
        Col::opt("effort", Int),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &["CREATE UNIQUE INDEX plans_step_rank_unique ON plans_step (object, rank)"],
};
pub fn plan_spec() -> KindData {
    KindData::new("Plan", &PLAN, "title")
        .read_only(&["status", "step-*-effort"])
        .part(PartSpec::new("step", &STEP, 3))
        .reference("parent", "Plan")
        .reference("tag", "Tag")
}

pub const TAG: Table = Table {
    name: "plans_tag",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
/// A shared kind: every caller may refer to a tag, whoever owns it.
pub fn tag_spec() -> KindData {
    KindData::new("Tag", &TAG, "title").shared()
}

pub async fn plans() -> ObjectHost {
    ObjectHost::new(plans_store(":memory:").await, plan_kinds()).unwrap()
}

pub fn plan_kinds() -> Vec<KindData> {
    vec![plan_spec(), tag_spec()]
}

/// A store at `path` with the tables of the plans registered.
pub async fn plans_store(path: &str) -> Store {
    let store = Store::open(path, 0).await.unwrap();
    let domain = Domain::new(
        "plans",
        "plans",
        &[PLAN, STEP, TAG],
        &[Step::Create(&[PLAN, STEP, TAG])],
    );
    store.register_domain(&domain, 0).await.unwrap();
    store
}

//! The plans fixture of the host tests: a kind with a part, references, a read-only field and a shared tag kind.

#![allow(dead_code, clippy::missing_panics_doc, clippy::must_use_candidate)]

use fs_core_object_host::{KindSpec, ObjectHost, PartSpec, RefSpec};
use fs_objects::spec::Logical::{Int, Ref, Text, Utc};
use fs_objects::{Col, Domain, Step, Store, Table};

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
        Col::req("label", Text),
        Col::opt("effort", Int),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
pub const PLAN_SPEC: KindSpec = KindSpec {
    kind: "Plan",
    table: &PLAN,
    title: "title",
    read_only: &["status", "step-*-effort"],
    parts: &[PartSpec {
        name: "step",
        table: &STEP,
        max: 3,
    }],
    refs: &[
        RefSpec {
            field: "parent",
            target: "Plan",
        },
        RefSpec {
            field: "tag",
            target: "Tag",
        },
    ],
    shared: false,
};

const TAG: Table = Table {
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
const TAG_SPEC: KindSpec = KindSpec {
    kind: "Tag",
    table: &TAG,
    title: "title",
    read_only: &[],
    parts: &[],
    refs: &[],
    shared: true,
};

pub async fn plans() -> ObjectHost {
    ObjectHost::new(plans_store(":memory:").await, plan_kinds()).unwrap()
}

pub fn plan_kinds() -> Vec<KindSpec> {
    vec![PLAN_SPEC, TAG_SPEC]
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

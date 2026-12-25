//! Owned parts and field names: parts are written and shown with their record, names are kebab, read-only fields are refused.

use fs_core_object_host::{KindSpec, ObjectHost, PartSpec};
use fs_core_value::{PartyKind, PersonRef, Reference};
use fs_objects::read::Sight;
use fs_objects::spec::Logical::{Int, Ref, Text, Utc};
use fs_objects::{Col, Domain, Step, Store, Table};

const T0: i64 = 1_794_823_200_000;

fn person(n: u8) -> PersonRef {
    PersonRef {
        id: Reference::parse(&format!("urn:uuid:01927f00-0000-7000-8000-0000000000a{n}")).unwrap(),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

fn fields(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

const PLAN: Table = Table {
    name: "plans_plan",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::opt("due_date", Utc),
        Col::opt("status", Text),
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
const PLAN_SPEC: KindSpec = KindSpec {
    kind: "Plan",
    table: &PLAN,
    title: "title",
    read_only: &["status", "step-1-effort"],
    parts: &[PartSpec {
        name: "step",
        table: &STEP,
        max: 3,
    }],
};

async fn plans() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    let domain = Domain::new(
        "plans",
        "plans",
        &[PLAN, STEP],
        &[Step::Create(&[PLAN, STEP])],
    );
    store.register_domain(&domain, 0).await.unwrap();
    ObjectHost::new(store, vec![PLAN_SPEC])
}

#[tokio::test]
async fn a_record_is_written_and_shown_with_its_parts_in_kebab_names() {
    let h = plans().await;
    h.create(
        "Plan",
        &fields(&[
            ("title", "Trip"),
            ("due-date", "1000"),
            ("step-2-label", "pack"),
            ("step-1-label", "book"),
        ]),
        &person(1),
        T0,
    )
    .await
    .unwrap();
    let page = h.list("Plan", &Sight::All, None, 10).await.unwrap();
    assert_eq!(
        page.records[0].values,
        fields(&[
            ("title", "Trip"),
            ("due-date", "1000"),
            ("step-1-label", "book"),
            ("step-2-label", "pack"),
        ])
    );
}

#[tokio::test]
async fn read_only_names_and_bad_part_fields_are_refused_and_store_nothing() {
    let h = plans().await;
    let cases: [(&[(&str, &str)], &str); 7] = [
        (&[("title", "x"), ("status", "done")], "field-read-only"),
        (
            &[
                ("title", "x"),
                ("step-1-label", "a"),
                ("step-1-effort", "3"),
            ],
            "field-read-only",
        ),
        (&[("title", "x"), ("due_date", "1")], "field-unknown"),
        (&[("title", "x"), ("step-4-label", "a")], "field-unknown"),
        (&[("title", "x"), ("step-0-label", "a")], "field-unknown"),
        (&[("title", "x"), ("step-1-position", "9")], "field-unknown"),
        (&[("title", "x"), ("step-1-effort", "1")], "field-read-only"),
    ];
    for (given, code) in cases {
        let r = h.create("Plan", &fields(given), &person(1), T0).await;
        assert_eq!(r.unwrap_err().code(), code, "{given:?}");
    }
    let missing = h
        .create(
            "Plan",
            &fields(&[("title", "x"), ("step-1-effort", "2")]),
            &person(1),
            T0,
        )
        .await;
    assert!(missing.is_err());
    assert_eq!(
        h.list("Plan", &Sight::All, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        0
    );
}

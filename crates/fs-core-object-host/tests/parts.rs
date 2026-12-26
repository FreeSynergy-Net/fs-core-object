//! Owned parts and field names: parts are written and shown with their record, names are kebab, read-only fields are refused.

use fs_core_object_host::{KindSpec, ObjectHost, PartSpec, RefSpec};
use fs_objects::spec::Logical::{Int, Ref, Text, Utc};
use fs_objects::{Col, Domain, Step, Store, Table};

mod support;
use support::As;

const T0: i64 = 1_794_823_200_000;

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
const PLAN_SPEC: KindSpec = KindSpec {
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

async fn plans() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    let domain = Domain::new(
        "plans",
        "plans",
        &[PLAN, STEP, TAG],
        &[Step::Create(&[PLAN, STEP, TAG])],
    );
    store.register_domain(&domain, 0).await.unwrap();
    ObjectHost::new(store, vec![PLAN_SPEC, TAG_SPEC])
}

#[tokio::test]
async fn a_record_is_written_and_shown_with_its_parts_in_kebab_names() {
    let h = plans().await;
    h.create_as(
        "Plan",
        &fields(&[
            ("title", "Trip"),
            ("due-date", "1000"),
            ("step-2-label", "pack"),
            ("step-1-label", "book"),
        ]),
        1,
        T0,
    )
    .await
    .unwrap();
    let page = h.list_as("Plan", 1, None, 10).await.unwrap();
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
        let r = h.create_as("Plan", &fields(given), 1, T0).await;
        assert_eq!(r.unwrap_err().code(), code, "{given:?}");
    }
    let missing = h
        .create_as(
            "Plan",
            &fields(&[("title", "x"), ("step-1-effort", "2")]),
            1,
            T0,
        )
        .await;
    assert!(missing.is_err());
    assert_eq!(
        h.list_as("Plan", 1, None, 10).await.unwrap().records.len(),
        0
    );
}

#[tokio::test]
async fn a_read_only_part_field_holds_for_every_number_and_one_spelling_per_number() {
    let h = plans().await;
    for name in ["step-2-effort", "step-3-effort"] {
        let r = h
            .create_as(
                "Plan",
                &fields(&[("title", "x"), ("step-2-label", "a"), (name, "1")]),
                1,
                T0,
            )
            .await;
        assert_eq!(r.unwrap_err().code(), "field-read-only", "{name}");
    }
    let r = h
        .create_as(
            "Plan",
            &fields(&[("title", "x"), ("step-01-label", "a")]),
            1,
            T0,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "field-unknown");
}

#[tokio::test]
async fn a_reference_to_an_absent_or_unseen_record_gets_the_same_refusal() {
    let h = plans().await;
    let mine = h
        .create_as("Plan", &fields(&[("title", "root")]), 1, T0)
        .await
        .unwrap();
    let theirs = h
        .create_as("Plan", &fields(&[("title", "secret")]), 2, T0)
        .await
        .unwrap();
    let absent = "urn:uuid:01927f00-0000-7000-8000-00000000ffff";
    let ok = h
        .create_as(
            "Plan",
            &fields(&[("title", "child"), ("parent", &mine.id.to_string())]),
            1,
            T0,
        )
        .await;
    assert!(ok.is_ok(), "a reference to my own record is accepted");
    for target in [theirs.id.to_string(), absent.to_owned()] {
        let r = h
            .create_as(
                "Plan",
                &fields(&[("title", "bad"), ("parent", &target)]),
                1,
                T0,
            )
            .await;
        assert_eq!(r.unwrap_err().code(), "reference-unseen", "{target}");
    }
    assert_eq!(
        h.list_as("Plan", 1, None, 10).await.unwrap().records.len(),
        2
    );
}

#[tokio::test]
async fn a_reference_must_have_the_declared_kind_and_a_shared_kind_is_referred_to_by_everyone() {
    let h = plans().await;
    let tag = h
        .create_as("Tag", &fields(&[("title", "urgent")]), 2, T0)
        .await
        .unwrap();
    let plan = h
        .create_as("Plan", &fields(&[("title", "mine")]), 1, T0)
        .await
        .unwrap();
    // A tag of another person: shared, so allowed.
    let tagged = h
        .create_as(
            "Plan",
            &fields(&[("title", "tagged"), ("tag", &tag.id.to_string())]),
            1,
            T0,
        )
        .await;
    assert!(tagged.is_ok(), "a shared kind is referred to by everyone");
    // The right id in the wrong field: a plan where a tag is declared, a tag where a plan is declared.
    for (field, target) in [("tag", plan.id), ("parent", tag.id)] {
        let r = h
            .create_as(
                "Plan",
                &fields(&[("title", "wrong"), (field, &target.to_string())]),
                1,
                T0,
            )
            .await;
        assert_eq!(r.unwrap_err().code(), "reference-unseen", "{field}");
    }
}

#[tokio::test]
async fn a_shared_kind_is_listed_for_everyone_and_any_other_kind_for_its_owner_only() {
    let h = plans().await;
    h.create_as("Tag", &fields(&[("title", "urgent")]), 2, T0)
        .await
        .unwrap();
    h.create_as("Plan", &fields(&[("title", "private")]), 2, T0)
        .await
        .unwrap();
    assert_eq!(
        h.list_as("Tag", 1, None, 10).await.unwrap().records.len(),
        1
    );
    assert_eq!(
        h.list_as("Plan", 1, None, 10).await.unwrap().records.len(),
        0
    );
    assert_eq!(
        h.list_as("Plan", 2, None, 10).await.unwrap().records.len(),
        1
    );
}

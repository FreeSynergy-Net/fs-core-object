//! The rules of a part on a workflow-like kind: unique step ids, names that restrict, a one-of group, a kebab `name`, a reference column.
#![allow(clippy::many_single_char_names)]
mod support;
use fs_core_objects::Place;
use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_core_value::ObjectId;
use fs_format_fsp::{
    AiAccess, ColumnNames, FieldData, FieldType, KindSource, OneOf, PartSource, Sees, WordSet,
};
use support::{As, me};
const T0: i64 = 1_794_823_200_000;
fn workflow() -> KindSource {
    let none = || PartSource {
        name: String::new(),
        max: 20,
        fields: vec![],
        unique: vec![],
        names: vec![],
        refs: vec![],
        read_only: vec![],
        one_of: None,
        native_only: false,
    };
    let names = |column: &str| ColumnNames {
        column: column.into(),
        part: "step".into(),
        target: "step-id".into(),
    };
    let step = PartSource {
        name: "step".into(),
        fields: vec![
            FieldData::required("step-id", FieldType::Name),
            FieldData::required(
                "flow",
                FieldType::Enum(vec!["continue".into(), "goto".into()]),
            ),
            FieldData::optional("flow-target", FieldType::Name),
        ],
        unique: vec!["step-id".into()],
        names: vec![names("flow-target")],
        one_of: Some(OneOf {
            select: "flow".into(),
            groups: vec![
                ("continue".into(), vec![]),
                ("goto".into(), vec!["flow-target".into()]),
            ],
        }),
        ..none()
    };
    let argument = PartSource {
        name: "argument".into(),
        fields: vec![
            FieldData::required("step-id", FieldType::Name),
            FieldData::required(
                "kind",
                FieldType::Enum(vec!["literal".into(), "ref".into()]),
            ),
            FieldData::optional("literal", FieldType::Text),
            FieldData::optional("ref", FieldType::Text),
        ],
        names: vec![names("step-id")],
        one_of: Some(OneOf {
            select: "kind".into(),
            groups: vec![
                ("literal".into(), vec!["literal".into()]),
                ("ref".into(), vec!["ref".into()]),
            ],
        }),
        ..none()
    };
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: "Workflow".into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields: vec![FieldData::required("title", FieldType::Text)],
        parts: vec![step, argument],
        refs: vec![],
        read_only: vec![],
        sees: Sees::Owner,
        sets: vec![
            WordSet::Records,
            WordSet::Trash,
            WordSet::Versions,
            WordSet::Read,
        ],
        ai_access: AiAccess::No,
        extends: vec![],
        forms: vec![],
        member: None,
        ordered_in: None,
        word_written: vec![],
        computed: vec![],
        one_per_owner: false,
        on_gone: vec![],
        follows: None,
        unique: Vec::new(),
    }
}

fn given(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

async fn host() -> ObjectHost {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    h.register_plain("flows", &[workflow()], 0).await.unwrap();
    h
}

async fn make(h: &ObjectHost, list: &[(&str, &str)]) -> Result<ObjectId, &'static str> {
    let mut all = vec![("title", "w")];
    all.extend_from_slice(list);
    h.create_as("Workflow", &given(&all), 1, T0)
        .await
        .map(|c| c.id)
        .map_err(|e| e.code())
}

async fn update(
    h: &ObjectHost,
    id: ObjectId,
    expect: u64,
    list: &[(&str, &str)],
) -> Result<u64, &'static str> {
    let v = me(1);
    let g = v.write().unwrap();
    h.update("Workflow", id, expect, &given(list), &g, T0 + 1)
        .await
        .map(|c| c.revision)
        .map_err(|e| e.code())
}

const TWO_STEPS: &[(&str, &str)] = &[
    ("step-1-step-id", "start"),
    ("step-1-flow", "goto"),
    ("step-1-flow-target", "end"),
    ("step-2-step-id", "end"),
    ("step-2-flow", "continue"),
    ("argument-1-step-id", "start"),
    ("argument-1-kind", "literal"),
    ("argument-1-literal", "x"),
];

#[tokio::test]
async fn a_workflow_with_steps_that_name_each_other_is_made_in_one_unit() {
    assert!(make(&host().await, TWO_STEPS).await.is_ok());
}

#[tokio::test]
async fn a_step_id_is_unique_a_name_names_a_real_step_and_a_name_is_a_kebab_word() {
    let h = host().await;
    let twice = [
        ("step-1-step-id", "a"),
        ("step-1-flow", "continue"),
        ("step-2-step-id", "a"),
        ("step-2-flow", "continue"),
    ];
    assert_eq!(make(&h, &twice).await.unwrap_err(), "duplicate");
    let lost = [
        ("step-1-step-id", "a"),
        ("step-1-flow", "continue"),
        ("argument-1-step-id", "nobody"),
        ("argument-1-kind", "literal"),
        ("argument-1-literal", "x"),
    ];
    assert_eq!(make(&h, &lost).await.unwrap_err(), "name-unknown");
    let goto = [
        ("step-1-step-id", "a"),
        ("step-1-flow", "goto"),
        ("step-1-flow-target", "nowhere"),
    ];
    assert_eq!(make(&h, &goto).await.unwrap_err(), "name-unknown");
    let loud = [("step-1-step-id", "Not Kebab"), ("step-1-flow", "continue")];
    assert_eq!(make(&h, &loud).await.unwrap_err(), "value-invalid");
}

#[tokio::test]
async fn the_one_of_group_needs_exactly_the_columns_of_the_chosen_word() {
    let h = host().await;
    let base = |extra: &[(&'static str, &'static str)]| {
        let mut v = vec![
            ("step-1-step-id", "a"),
            ("step-1-flow", "continue"),
            ("argument-1-step-id", "a"),
        ];
        v.extend_from_slice(extra);
        v
    };
    let both = base(&[
        ("argument-1-kind", "literal"),
        ("argument-1-literal", "x"),
        ("argument-1-ref", ".subject"),
    ]);
    assert_eq!(make(&h, &both).await.unwrap_err(), "sum-mismatch");
    let none = base(&[("argument-1-kind", "ref")]);
    assert_eq!(make(&h, &none).await.unwrap_err(), "sum-mismatch");
    let goto_without_target = [("step-1-step-id", "a"), ("step-1-flow", "goto")];
    assert_eq!(
        make(&h, &goto_without_target).await.unwrap_err(),
        "sum-mismatch"
    );
    let continue_with_target = [
        ("step-1-step-id", "a"),
        ("step-1-flow", "continue"),
        ("step-1-flow-target", "a"),
    ];
    assert_eq!(
        make(&h, &continue_with_target).await.unwrap_err(),
        "sum-mismatch"
    );
    assert!(
        make(
            &h,
            &base(&[("argument-1-kind", "ref"), ("argument-1-ref", ".subject")])
        )
        .await
        .is_ok()
    );
}

#[tokio::test]
async fn removing_a_named_step_is_still_named_and_removing_it_with_its_rows_passes() {
    let h = host().await;
    let id = make(&h, TWO_STEPS).await.unwrap();
    assert_eq!(
        update(&h, id, 1, &[("step-2-remove", "true")])
            .await
            .unwrap_err(),
        "still-named"
    );
    assert_eq!(
        update(&h, id, 1, &[("step-1-remove", "true")])
            .await
            .unwrap_err(),
        "still-named"
    );
    let both = [
        ("step-1-remove", "true"),
        ("step-2-remove", "true"),
        ("argument-1-remove", "true"),
    ];
    assert!(update(&h, id, 1, &both).await.is_ok());
}

#[tokio::test]
async fn a_rename_with_its_dependants_in_one_unit_passes_and_alone_does_not() {
    let h = host().await;
    let id = make(&h, TWO_STEPS).await.unwrap();
    let alone = update(&h, id, 1, &[("step-2-step-id", "finish")]).await;
    assert_eq!(alone.unwrap_err(), "still-named");
    let all = [
        ("step-2-step-id", "finish"),
        ("step-1-flow-target", "finish"),
    ];
    assert!(update(&h, id, 1, &all).await.is_ok());
}

#[tokio::test]
async fn the_item_words_check_the_same_rules_on_the_end_state() {
    let h = host().await;
    let id = make(&h, TWO_STEPS).await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    let lost = h
        .item_put(
            "Workflow",
            id,
            "argument",
            None,
            Place::Last,
            &given(&[("step-id", "nobody"), ("kind", "literal"), ("literal", "y")]),
            &g,
            T0 + 2,
        )
        .await;
    assert_eq!(lost.unwrap_err().code(), "name-unknown");
    let limit = fs_core_objects::PageLimit::cut(10, 100).unwrap();
    let steps = h
        .items("Workflow", id, "step", &me(1), None, limit)
        .await
        .unwrap()
        .items;
    let end = steps
        .iter()
        .find(|s| s.values.contains(&("step-id".into(), "end".into())))
        .unwrap();
    let removed = h
        .item_remove("Workflow", id, "step", (end.id, &end.etag), &g, T0 + 3)
        .await;
    assert_eq!(removed.unwrap_err().code(), "still-named");
}

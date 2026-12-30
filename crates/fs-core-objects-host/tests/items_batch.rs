//! `items_apply`: several item operations of one container in ONE unit, the part rules checked on the end state of the whole batch.
#![allow(clippy::many_single_char_names, dead_code)]
mod support;
use fs_core_objects::Place;
use fs_core_objects_host::{ItemOp, KindData, ObjectHost};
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

const TWO: &[(&str, &str)] = &[
    ("step-1-step-id", "start"),
    ("step-1-flow", "continue"),
    ("argument-1-step-id", "start"),
    ("argument-1-kind", "literal"),
    ("argument-1-literal", "x"),
];

async fn ids(h: &ObjectHost, w: ObjectId, part: &str) -> Vec<fs_core_objects_host::Item> {
    let v = me(1);
    h.items(
        "Workflow",
        w,
        part,
        &v,
        None,
        fs_core_objects::PageLimit::cut(50, 100).unwrap(),
    )
    .await
    .unwrap()
    .items
}

#[tokio::test]
async fn a_step_and_the_argument_that_names_it_go_in_one_batch_where_a_lone_remove_is_refused() {
    let h = host().await;
    let w = make(&h, TWO).await.unwrap();
    let step = ids(&h, w, "step").await.remove(0);
    let arg = ids(&h, w, "argument").await.remove(0);
    let v = me(1);
    let g = v.write().unwrap();
    let alone = h
        .item_remove("Workflow", w, "step", (step.id, &step.etag), &g, T0 + 1)
        .await;
    assert_eq!(alone.unwrap_err().code(), "still-named");
    let both = [
        ItemOp::Remove {
            part: "argument".into(),
            item: (arg.id, arg.etag.clone()),
        },
        ItemOp::Remove {
            part: "step".into(),
            item: (step.id, step.etag.clone()),
        },
    ];
    h.items_apply("Workflow", w, &both, &g, T0 + 2)
        .await
        .unwrap();
    assert_eq!(ids(&h, w, "step").await.len(), 0);
    assert_eq!(ids(&h, w, "argument").await.len(), 0);
}

#[tokio::test]
async fn a_new_step_and_an_argument_that_names_it_pass_together_and_one_bad_operation_writes_nothing()
 {
    let h = host().await;
    let w = make(&h, TWO).await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    let put = |part: &str, list: &[(&str, &str)]| ItemOp::Put {
        part: part.into(),
        item: None,
        place: Place::Last,
        given: given(list),
    };
    let step = put("step", &[("step-id", "next"), ("flow", "continue")]);
    let arg = put(
        "argument",
        &[("step-id", "next"), ("kind", "literal"), ("literal", "y")],
    );
    // the argument alone names a step that does not exist yet
    let lone = h
        .items_apply("Workflow", w, std::slice::from_ref(&arg), &g, T0 + 1)
        .await;
    assert_eq!(lone.unwrap_err().code(), "name-unknown");
    // the bad operation (an unknown item) after good ones: nothing of the batch is written
    let missing = fs_core_objects_store::new_id(T0 + 7).unwrap();
    let bad = ItemOp::Remove {
        part: "step".into(),
        item: (missing, String::new()),
    };
    let all = [step.clone(), arg.clone(), bad];
    let refused = h.items_apply("Workflow", w, &all, &g, T0 + 2).await;
    assert_eq!(refused.unwrap_err().code(), "item-unseen");
    assert_eq!(ids(&h, w, "step").await.len(), 1);
    assert_eq!(ids(&h, w, "argument").await.len(), 1);
    h.items_apply("Workflow", w, &[step, arg], &g, T0 + 3)
        .await
        .unwrap();
    assert_eq!(ids(&h, w, "step").await.len(), 2);
    assert_eq!(ids(&h, w, "argument").await.len(), 2);
    let empty = h.items_apply("Workflow", w, &[], &g, T0 + 4).await;
    assert_eq!(empty.unwrap_err().code(), "value-invalid");
}

#[tokio::test]
async fn two_puts_at_the_end_get_two_ordered_keys_and_a_batch_over_the_bound_is_refused() {
    let h = host().await;
    let w = make(&h, TWO).await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    let step = |id: &str| ItemOp::Put {
        part: "step".into(),
        item: None,
        place: Place::Last,
        given: given(&[("step-id", id), ("flow", "continue")]),
    };
    h.items_apply("Workflow", w, &[step("b"), step("c")], &g, T0 + 1)
        .await
        .unwrap();
    let steps = ids(&h, w, "step").await;
    let keys: Vec<_> = steps.iter().map(|i| i.key.clone()).collect();
    assert_eq!(steps.len(), 3);
    assert!(keys.windows(2).all(|p| p[0] < p[1]), "{keys:?}");
    // the two parts of the kind hold 20 rows each: a batch of 41 cannot be valid
    let too_long: Vec<ItemOp> = (0..41).map(|i| step(&format!("s{i}"))).collect();
    let refused = h.items_apply("Workflow", w, &too_long, &g, T0 + 2).await;
    assert_eq!(refused.unwrap_err().code(), "value-invalid");
}

#[tokio::test]
async fn an_item_named_twice_a_stranger_and_a_stale_etag_write_nothing() {
    let h = host().await;
    let w = make(&h, TWO).await.unwrap();
    let step = ids(&h, w, "step").await.remove(0);
    let v = me(1);
    let g = v.write().unwrap();
    let twice = [
        ItemOp::Move {
            part: "step".into(),
            item: (step.id, step.etag.clone()),
            place: Place::Last,
        },
        ItemOp::Move {
            part: "step".into(),
            item: (step.id, step.etag.clone()),
            place: Place::Last,
        },
    ];
    let refused = h.items_apply("Workflow", w, &twice, &g, T0 + 1).await;
    assert_eq!(refused.unwrap_err().code(), "value-invalid");
    // a stranger: the container is not theirs, nothing is written
    let other = me(2);
    let og = other.write().unwrap();
    let one = [ItemOp::Remove {
        part: "step".into(),
        item: (step.id, step.etag.clone()),
    }];
    let stranger = h.items_apply("Workflow", w, &one, &og, T0 + 2).await;
    assert_eq!(stranger.unwrap_err().code(), "record-unseen");
    // a stale etag handed in by the caller is `changed` at once and nothing is written
    let stale = [ItemOp::Remove {
        part: "step".into(),
        item: (step.id, "not-the-etag".into()),
    }];
    let changed = h.items_apply("Workflow", w, &stale, &g, T0 + 3).await;
    assert_eq!(changed.unwrap_err().code(), "changed");
    assert_eq!(ids(&h, w, "step").await.len(), 1);
}

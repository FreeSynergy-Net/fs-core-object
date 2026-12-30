//! A part marked `native_only` in the sheet is written by the module's own words only: every generic word that would write it is refused
//! (`part-native-only`) and nothing is written; reads stay, and a sibling part without the flag works as before.

mod support;

use fs_core_objects::Place;
use fs_core_objects_host::{ItemOp, KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, PartSource, Sees, WordSet};
use support::{As, me};

const T0: i64 = 1_794_823_200_000;

fn part(name: &str, native_only: bool) -> PartSource {
    PartSource {
        name: name.into(),
        max: 5,
        fields: vec![FieldData::required("label", FieldType::Text)],
        unique: vec![],
        names: vec![],
        refs: vec![],
        read_only: vec![],
        one_of: None,
        native_only,
    }
}

fn plan() -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: "Plan".into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields: vec![FieldData::required("title", FieldType::Text)],
        parts: vec![part("steps", true), part("notes", false)],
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
    h.register_module("plans", &[plan()], &[], &[], 0)
        .await
        .unwrap();
    h
}

#[tokio::test]
async fn no_generic_word_writes_a_native_only_part_and_a_sibling_part_still_works() {
    let h = host().await;
    let code = |e: fs_core_objects_host::Refusal| e.code();
    // create with a part field of the native-only part
    let refused = h
        .create_as(
            "Plan",
            &given(&[("title", "t"), ("steps-1-label", "x")]),
            1,
            T0,
        )
        .await
        .unwrap_err();
    assert_eq!(code(refused), "part-native-only");
    assert_eq!(
        h.list_as("Plan", 1, None, 10).await.unwrap().records.len(),
        0
    );
    let made = h
        .create_as(
            "Plan",
            &given(&[("title", "t"), ("notes-1-label", "n")]),
            1,
            T0,
        )
        .await
        .unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    // update with a part field, a part removal, item.put and items_apply
    let upd = h
        .update(
            "Plan",
            made.id,
            1,
            &given(&[("steps-1-label", "x")]),
            &g,
            T0 + 1,
        )
        .await
        .unwrap_err();
    assert_eq!(code(upd), "part-native-only");
    let rem = h
        .update(
            "Plan",
            made.id,
            1,
            &given(&[("steps-1-remove", "true")]),
            &g,
            T0 + 1,
        )
        .await
        .unwrap_err();
    assert_eq!(code(rem), "part-native-only");
}

#[tokio::test]
async fn the_item_words_and_the_batch_refuse_a_native_only_part_and_reads_stay() {
    let h = host().await;
    let code = |e: fs_core_objects_host::Refusal| e.code();
    let made = h
        .create_as(
            "Plan",
            &given(&[("title", "t"), ("notes-1-label", "n")]),
            1,
            T0,
        )
        .await
        .unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    let one = given(&[("label", "x")]);
    let put = h
        .item_put(
            "Plan",
            made.id,
            "steps",
            None,
            Place::Last,
            &one,
            &g,
            T0 + 1,
        )
        .await
        .unwrap_err();
    assert_eq!(code(put), "part-native-only");
    let mv = h
        .item_move(
            "Plan",
            made.id,
            "steps",
            (made.id, "etag"),
            Place::Last,
            &g,
            T0 + 1,
        )
        .await
        .unwrap_err();
    assert_eq!(code(mv), "part-native-only");
    let rm = h
        .item_remove("Plan", made.id, "steps", (made.id, "etag"), &g, T0 + 1)
        .await
        .unwrap_err();
    assert_eq!(code(rm), "part-native-only");
    let op = ItemOp::Put {
        part: "steps".into(),
        item: None,
        place: Place::Last,
        given: one.clone(),
    };
    let batch = h.items_apply("Plan", made.id, &[op], &g, T0 + 1).await;
    assert_eq!(code(batch.unwrap_err()), "part-native-only");
    // reads stay, the sibling part takes a generic write
    let limit = fs_core_objects::PageLimit::cut(10, 10).unwrap();
    let seen = h.items("Plan", made.id, "steps", &v, None, limit).await;
    assert_eq!(seen.unwrap().items.len(), 0);
    h.item_put(
        "Plan",
        made.id,
        "notes",
        None,
        Place::Last,
        &given(&[("label", "m")]),
        &g,
        T0 + 2,
    )
    .await
    .unwrap();
}

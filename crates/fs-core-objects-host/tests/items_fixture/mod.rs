//! The fixture of the item rows: a document kind with a paragraph part, built from a sheet, and the helpers to put and read paragraphs.

#![allow(dead_code)]

use crate::support::{As, me};
use fs_core_objects::{PageLimit, Place};
use fs_core_objects_host::{Item, KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_core_value::ObjectId;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, PartSource, Sees, WordSet};

pub const T0: i64 = 1_794_823_200_000;

pub fn document(max: u32) -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: "Document".into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields: vec![FieldData::required("title", FieldType::Text)],
        parts: vec![PartSource {
            unique: vec![],
            names: vec![],
            refs: vec![],
            read_only: vec![],
            one_of: None,
            native_only: false,
            name: "paragraph".into(),
            max,
            fields: vec![
                FieldData::required("text", FieldType::FreeText),
                FieldData::optional(
                    "style",
                    FieldType::Enum(vec!["plain".into(), "quote".into()]),
                ),
            ],
        }],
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

pub fn given(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

pub async fn host(max: u32) -> ObjectHost {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    h.register_module("writing", &[document(max)], &[], &[], 0)
        .await
        .unwrap();
    h
}

pub async fn doc(h: &ObjectHost, who: u8) -> ObjectId {
    h.create_as("Document", &given(&[("title", "d")]), who, T0)
        .await
        .unwrap()
        .id
}

pub async fn put(
    h: &ObjectHost,
    d: ObjectId,
    who: u8,
    place: Place,
    text: &str,
) -> Result<Item, &'static str> {
    let v = me(who);
    let g = v.write().unwrap();
    h.item_put(
        "Document",
        d,
        "paragraph",
        None,
        place,
        &given(&[("text", text)]),
        &g,
        T0 + 1,
    )
    .await
    .map_err(|r| r.code())
}

pub async fn all(h: &ObjectHost, d: ObjectId, who: u8) -> Vec<Item> {
    let limit = PageLimit::cut(100, 100).unwrap();
    h.items("Document", d, "paragraph", &me(who), None, limit)
        .await
        .unwrap()
        .items
}

pub fn texts(items: &[Item]) -> Vec<&str> {
    items
        .iter()
        .map(|i| {
            i.values
                .iter()
                .find(|(n, _)| n == "text")
                .map_or("", |(_, t)| t.as_str())
        })
        .collect()
}

//! The kinds and helpers of the rows of `module_unit` (a guard module: `Decision`, `Challenge`, `Notice`).

#![allow(dead_code)]

use fs_core_objects_host::{KindData, ModuleKey, ModuleWrite, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};

use crate::support::As;

pub const T0: i64 = 1_794_823_200_000;

pub fn kind(name: &str, fields: Vec<FieldData>) -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: name.into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields,
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        sees: Vec::new(),
        sets: vec![WordSet::Records, WordSet::Trash, WordSet::Read],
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

/// `Decision` (owner only, `ended` is written by the module) and `Challenge` (owner only, `token` is unique per owner).
pub fn guard_kinds() -> Vec<KindSource> {
    let mut decision = kind(
        "Decision",
        vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional("ended", FieldType::Int),
        ],
    );
    decision.read_only = vec!["ended".into()];
    decision.word_written = vec!["ended".into()];
    let mut challenge = kind(
        "Challenge",
        vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional("token", FieldType::Text),
        ],
    );
    challenge.unique = vec!["token".into()];
    let mut notice = kind(
        "Notice",
        vec![FieldData::required("title", FieldType::Text)],
    );
    notice.sees = vec![Sees::Shared];
    vec![decision, challenge, notice]
}

pub async fn setup() -> (ObjectHost, ModuleKey) {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let key = h
        .register_module("guarding", &guard_kinds(), &[], &[], 0)
        .await
        .unwrap();
    (h, key)
}

pub fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
        .collect()
}

pub fn decision(title: &str) -> ModuleWrite {
    ModuleWrite::Create {
        kind: "Decision".into(),
        fields: fields(&[("title", title)]),
    }
}

pub fn challenge(token: &str) -> ModuleWrite {
    ModuleWrite::Create {
        kind: "Challenge".into(),
        fields: fields(&[("title", "c"), ("token", token)]),
    }
}

pub async fn count(h: &ObjectHost, kind: &str) -> usize {
    h.list_as(kind, 8, None, 50).await.unwrap().records.len()
}

//! Shared by the rows of `extends`: a small kind builder and the field helper.

#![allow(dead_code)]

use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};

/// A kind offering the generic records words, owner-only, extending `parents`. A kind without a parent declares the title field itself;
/// a kind with a parent takes it from there.
pub fn kind(name: &str, parents: &[&str], own: &[&str]) -> KindSource {
    let mut fields = if parents.is_empty() {
        vec![FieldData::required("title", FieldType::Text)]
    } else {
        vec![]
    };
    fields.extend(own.iter().map(|n| FieldData::optional(n, FieldType::Text)));
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: name.into(),
        key: name.to_lowercase(),
        version: 1,
        ordered_in: None,
        title: "title".into(),
        label: None,
        fields,
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        word_written: vec![],
        computed: vec![],
        one_per_owner: false,
        on_gone: vec![],
        follows: None,
        unique: Vec::new(),
        sees: Sees::Owner,
        sets: vec![WordSet::Records],
        ai_access: AiAccess::No,
        extends: parents.iter().map(|p| (*p).to_owned()).collect(),
        forms: vec![],
        member: None,
    }
}

pub fn given(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

//! The fixture of the live-field rows: a clock kind, a scripted source that answers what the test set and counts the asks, and a host with the kind registered.

#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use fs_core_objects::{LiveRefusal, LiveSource};
use fs_core_objects_host::{KindData, ModuleKey, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};

pub const T0: i64 = 1_794_823_200_000;

pub fn clock_kind() -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: "Clock".into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields: vec![FieldData::required("title", FieldType::Text)],
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        sees: Sees::Owner,
        sets: vec![WordSet::Records, WordSet::Read],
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

/// A scripted source: answers what the test set, counts the asks.
pub struct Scripted {
    pub answer: Mutex<Result<String, LiveRefusal>>,
    pub asked: AtomicUsize,
    pub panic_when_asked: AtomicBool,
}

impl Scripted {
    pub fn new(answer: Result<String, LiveRefusal>) -> Arc<Self> {
        Arc::new(Self {
            answer: Mutex::new(answer),
            asked: AtomicUsize::new(0),
            panic_when_asked: AtomicBool::new(false),
        })
    }
}

impl LiveSource for Scripted {
    fn read(&self) -> Result<String, LiveRefusal> {
        assert!(
            !self.panic_when_asked.load(Ordering::SeqCst),
            "the source was asked before the sight check"
        );
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.answer.lock().unwrap().clone()
    }
}

pub async fn host() -> (ObjectHost, ModuleKey) {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let key = h
        .register_module("clocks", &[clock_kind()], &[], &[], 0)
        .await
        .unwrap();
    (h, key)
}

pub fn given(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

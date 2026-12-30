//! The ceiling of a part's maximum: a sheet or a kind described in code that asks for more rows than the host allows builds nothing.
//!
//! Pattern: Specification - one row per way a maximum is declared (sheet, code, a lowered host setting).

mod support;

use fs_core_objects_host::{KindData, Limits, ObjectHost, PartSpec};
use fs_core_objects_store::spec::Logical::{Ref, Text};
use fs_core_objects_store::{Col, Store, Table};
use fs_format_fsp::{
    AiAccess, FieldData, FieldType, KindSource, MAX_PART_ROWS, PartSource, Sees, WordSet,
};

fn sheet(max: u32) -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: "Doc".into(),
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
            name: "line".into(),
            max,
            fields: vec![FieldData::required("text", FieldType::Text)],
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

async fn empty() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    ObjectHost::new(store, Vec::<KindData>::new()).unwrap()
}

fn code<T: std::fmt::Debug>(r: Result<T, fs_core_objects_host::Refusal>) -> &'static str {
    r.unwrap_err().code()
}

#[tokio::test]
async fn a_sheet_part_above_the_ceiling_builds_nothing_and_one_at_it_registers() {
    let h = empty().await;
    assert_eq!(
        code(
            h.register_module("big", &[sheet(MAX_PART_ROWS + 1)], &[], &[], 0)
                .await
        ),
        "module-too-large"
    );
    h.register_module("fits", &[sheet(MAX_PART_ROWS)], &[], &[], 0)
        .await
        .unwrap();
}

#[tokio::test]
async fn the_host_setting_lowers_the_ceiling_and_never_raises_it() {
    let mut lowered = Limits::default();
    lowered.max_part_rows = 8;
    let h = empty().await.with_limits(lowered);
    assert_eq!(
        code(h.register_module("nine", &[sheet(9)], &[], &[], 0).await),
        "module-too-large"
    );
    h.register_module("eight", &[sheet(8)], &[], &[], 0)
        .await
        .unwrap();
    let mut raised = Limits::default();
    raised.max_part_rows = usize::MAX;
    let h = empty().await.with_limits(raised);
    assert_eq!(
        code(
            h.register_module("huge", &[sheet(MAX_PART_ROWS + 1)], &[], &[], 0)
                .await
        ),
        "module-too-large",
        "a host setting is cut to the compiled number"
    );
}

const DOC: Table = Table {
    name: "ceil_doc",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
    ],
    constraints: &["PRIMARY KEY (id)"],
    indexes: &[],
};
const LINE: Table = Table {
    name: "ceil_line",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("position", fs_core_objects_store::spec::Logical::Int),
    ],
    constraints: &["PRIMARY KEY (id)"],
    indexes: &[],
};

#[tokio::test]
async fn a_kind_described_in_code_is_held_to_the_same_ceiling() {
    let too_big = u32::try_from(Limits::default().max_part_rows).unwrap() + 1;
    let kind = || KindData::new("Doc", &DOC, "title").part(PartSpec::new("line", &LINE, too_big));
    let store = Store::open(":memory:", 0).await.unwrap();
    assert_eq!(
        code(ObjectHost::new(store, vec![kind()]).map(|_| ())),
        "module-too-large"
    );
    let h = empty().await;
    assert_eq!(code(h.register_kind(kind())), "module-too-large");
}

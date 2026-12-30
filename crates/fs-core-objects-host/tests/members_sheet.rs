//! A kind of members declared by a SHEET (`member-of`, `parent`, `name-role`, `format-role`, `name-space`): the host reads the keys into the
//! same `MemberSpec` as a kind built in code, so the same member words and the same refusals hold.

mod support;

use fs_core_objects_host::{KindData, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{
    AiAccess, CompareKey, ComputedWord, FieldData, FieldType, KindSource, Member, Sees, WordSet,
};
use fs_object_path::PathFormat::Portable;
use support::me;

const T0: i64 = 1_794_823_200_000;

fn member_kind(name: &str, of: &str, space: Option<&str>) -> KindSource {
    KindSource {
        store: fs_format_fsp::Store::Host,
        in_timeline: true,
        kind: name.into(),
        key: String::new(),
        version: 1,
        title: "name".into(),
        label: None,
        fields: vec![
            FieldData::required("name", FieldType::Text),
            FieldData::required("parent", FieldType::Ref),
            FieldData::required("format", FieldType::Text),
        ],
        parts: vec![],
        refs: vec![("parent".into(), of.into())],
        read_only: vec!["parent".into(), "format".into()],
        sees: Sees::Owner,
        sets: vec![WordSet::Records, WordSet::Trash, WordSet::Read],
        ai_access: AiAccess::No,
        extends: vec![],
        forms: vec![],
        member: Some(Member {
            of: of.into(),
            parent: "parent".into(),
            name_role: "name".into(),
            order_role: None,
            format_role: Some("format".into()),
            compare_key: CompareKey::Exact,
            unique_in_parent: vec!["name".into()],
            name_space: space.map(str::to_owned),
        }),
        ordered_in: None,
        word_written: vec![],
        computed: Vec::<(String, ComputedWord)>::new(),
        one_per_owner: false,
        on_gone: vec![],
        follows: None,
        unique: Vec::new(),
    }
}

async fn host() -> ObjectHost {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    h.register_module(
        "tree",
        &[
            member_kind("Folder", "Folder", Some("entries")),
            member_kind("Leaf", "Folder", Some("entries")),
        ],
        &[],
        &[],
        0,
    )
    .await
    .unwrap();
    h
}

#[tokio::test]
async fn a_sheet_declared_tree_has_a_root_members_and_one_namespace_per_folder() {
    let h = host().await;
    let v = me(1);
    let g = v.write().unwrap();
    let root = h
        .member_create("Folder", None, "root", Some(Portable), &[], &g, T0)
        .await
        .unwrap()
        .id;
    h.member_create("Folder", Some(root), "docs", None, &[], &g, T0)
        .await
        .unwrap();
    // A leaf of the same name space cannot take the name of a folder in the same folder.
    let taken = h
        .member_create("Leaf", Some(root), "docs", None, &[], &g, T0)
        .await;
    assert_eq!(taken.unwrap_err().code(), "name-taken");
    h.member_create("Leaf", Some(root), "a.txt", None, &[], &g, T0)
        .await
        .unwrap();
    // The parent and the format are written by the member words only.
    let lie = h
        .create(
            "Leaf",
            &[
                ("name".to_owned(), "x".to_owned()),
                ("parent".to_owned(), root.to_string()),
            ],
            &g,
            T0,
        )
        .await;
    assert_eq!(lie.unwrap_err().code(), "field-read-only");
}

#[tokio::test]
async fn a_member_key_the_host_does_not_serve_or_a_name_that_is_not_the_title_is_refused() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let mut ordered = member_kind("Folder", "Folder", None);
    ordered.member.as_mut().unwrap().order_role = Some("position".into());
    let r = h.register_module("tree", &[ordered], &[], &[], 0).await;
    assert_eq!(r.err().map(|e| e.code()), Some("kind-not-members"));
    let mut wrong = member_kind("Folder", "Folder", None);
    wrong.member.as_mut().unwrap().name_role = "format".into();
    let r = h.register_module("tree2", &[wrong], &[], &[], 0).await;
    assert_eq!(r.err().map(|e| e.code()), Some("kind-not-members"));
}

//! The fixture of the member rows: a tree of folders and files over two static tables, and the helpers that make, rename, move and list.

#![allow(dead_code)]

use crate::support::me;
use fs_core_objects_host::{Created, KindData, MemberSpec, ObjectHost, Refusal};
use fs_core_objects_store::spec::Logical::{Int, Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};
use fs_core_value::ObjectId;
use fs_object_path::PathFormat;

pub const T0: i64 = 1_794_823_200_000;

const FOLDER: Table = Table {
    name: "files_folder",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("name", Text),
        Col::opt("parent", Ref),
        Col::req("name_key", Text),
        Col::opt("format", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const FILE: Table = Table {
    name: "files_file",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("name", Text),
        Col::opt("parent", Ref),
        Col::req("name_key", Text),
        Col::opt("format", Text),
        Col::opt("size", Int),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const DOMAIN: Domain = Domain::new(
    "files",
    "files",
    &[FOLDER, FILE],
    &[Step::Create(&[FOLDER, FILE])],
);

pub fn spec() -> MemberSpec {
    MemberSpec::new("parent", "name_key", "format").with_space("entries")
}

pub fn folder_kind() -> KindData {
    KindData::new("Folder", &FOLDER, "name")
        .reference("parent", "Folder")
        .members(spec())
}

pub fn file_kind() -> KindData {
    KindData::new("File", &FILE, "name")
        .reference("parent", "Folder")
        .members(spec())
}

pub async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    ObjectHost::new(store, vec![folder_kind(), file_kind()]).unwrap()
}

/// A host whose folders are a SHARED kind: every person sees every folder, by the one sight rule.
pub async fn shared_host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    ObjectHost::new(store, vec![folder_kind().shared(), file_kind()]).unwrap()
}

pub async fn root(h: &ObjectHost, who: u8, name: &str, f: PathFormat) -> ObjectId {
    let v = me(who);
    let g = v.write().unwrap();
    h.member_create("Folder", None, name, Some(f), &[], &g, T0)
        .await
        .unwrap()
        .id
}

pub async fn make(
    h: &ObjectHost,
    who: u8,
    kind: &str,
    parent: ObjectId,
    name: &str,
) -> Result<Created, Refusal> {
    let v = me(who);
    let g = v.write().unwrap();
    h.member_create(kind, Some(parent), name, None, &[], &g, T0)
        .await
}

pub async fn folder(h: &ObjectHost, who: u8, parent: ObjectId, name: &str) -> ObjectId {
    make(h, who, "Folder", parent, name).await.unwrap().id
}

pub async fn names(h: &ObjectHost, who: u8, kind: &str, parent: Option<ObjectId>) -> Vec<String> {
    h.members(kind, parent, &me(who), None, 100)
        .await
        .unwrap()
        .members
        .into_iter()
        .map(|m| m.name)
        .collect()
}

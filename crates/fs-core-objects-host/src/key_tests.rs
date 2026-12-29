//! The release of the Unicode data beside the stored compare keys: a host that finds keys of another release refuses to write members until
//! every key is made again, and a re-key that would give two members of one folder the same key changes nothing.
//!
//! Pattern: Test with a hand-made stale store - the stored release and keys are set by SQL, as an older release would have left them.

#![allow(clippy::many_single_char_names)]

use crate::support::me;
use fs_core_objects_store::spec::Logical::{Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};
use fs_core_value::ObjectId;
use fs_object_path::PathFormat::Portable;

use crate::{KindData, MemberSpec, ObjectHost};

const T0: i64 = 1_794_823_200_000;
const FOLDER: Table = Table {
    name: "keys_folder",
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
const DOMAIN: Domain = Domain::new("keys", "keys", &[FOLDER], &[Step::Create(&[FOLDER])]);

async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let kind = KindData::new("Folder", &FOLDER, "name")
        .reference("parent", "Folder")
        .members(MemberSpec::new("parent", "name_key", "format"));
    ObjectHost::new(store, vec![kind]).unwrap()
}

async fn make(
    h: &ObjectHost,
    parent: Option<ObjectId>,
    name: &str,
) -> Result<ObjectId, crate::Refusal> {
    let v = me(1);
    let g = v.write().unwrap();
    let f = parent.is_none().then_some(Portable);
    h.member_create("Folder", parent, name, f, &[], &g, T0)
        .await
        .map(|c| c.id)
}

/// Writes SQL straight to the store (the way an older release left the data).
async fn sql(h: &ObjectHost, statement: &str, params: Vec<turso::Value>) {
    let c = h.store.begin().await.unwrap();
    let r = c.exec(statement, params).await.map(|_| ());
    c.finish(r).await.unwrap();
}

async fn keys(h: &ObjectHost) -> Vec<String> {
    let c = h.store.read().await;
    let rows = c
        .query(
            "SELECT name_key FROM keys_folder WHERE parent IS NOT NULL ORDER BY name_key",
            vec![],
        )
        .await
        .unwrap();
    rows.iter()
        .map(|r| fs_core_objects_store::codec::get_text(r, 0).unwrap())
        .collect()
}

#[tokio::test]
async fn keys_of_another_release_stop_the_writes_until_every_key_is_made_again() {
    let h = host().await;
    let r = make(&h, None, "r").await.unwrap();
    make(&h, Some(r), "Alpha").await.unwrap();
    // An older release made other keys (and said so).
    sql(
        &h,
        "UPDATE keys_folder SET name_key = 'old-alpha' WHERE parent IS NOT NULL",
        vec![],
    )
    .await;
    sql(
        &h,
        "UPDATE fs_member_name SET name_key = 'old-alpha'",
        vec![],
    )
    .await;
    sql(
        &h,
        "UPDATE fs_member_meta SET value = '0.0.1' WHERE name = 'icu4x'",
        vec![],
    )
    .await;
    // The host starts again over the same store: it reads the release when its first member word runs.
    let mut again = h;
    again.member_tables = tokio::sync::OnceCell::new();
    assert_eq!(
        make(&again, Some(r), "Beta").await.unwrap_err().code(),
        "member-keys-stale"
    );
    assert_eq!(again.member_rekey(T0, &[]).await.unwrap(), 1);
    assert_eq!(keys(&again).await, ["alpha"]);
    assert_eq!(
        make(&again, Some(r), "ALPHA").await.unwrap_err().code(),
        "name-taken"
    );
    make(&again, Some(r), "Beta").await.unwrap();
}

#[tokio::test]
async fn a_re_key_that_would_make_two_names_one_changes_nothing() {
    let h = host().await;
    let r = make(&h, None, "r").await.unwrap();
    make(&h, Some(r), "a").await.unwrap();
    make(&h, Some(r), "b").await.unwrap();
    // The older data kept two names apart that the current data folds together.
    sql(
        &h,
        "UPDATE keys_folder SET name = 'Same' WHERE name_key = 'a'",
        vec![],
    )
    .await;
    sql(
        &h,
        "UPDATE keys_folder SET name = 'SAME' WHERE name_key = 'b'",
        vec![],
    )
    .await;
    sql(
        &h,
        "UPDATE fs_member_meta SET value = '0.0.1' WHERE name = 'icu4x'",
        vec![],
    )
    .await;
    let mut again = h;
    again.member_tables = tokio::sync::OnceCell::new();
    let Err(crate::Refusal::KeyCollision(ids)) = again.member_rekey(T0, &[]).await else {
        panic!("a collision is refused");
    };
    assert_eq!(ids.len(), 2, "every member of the clashing group is named");
    assert_eq!(keys(&again).await, ["a", "b"], "nothing was changed");
    assert_eq!(
        make(&again, Some(r), "c").await.unwrap_err().code(),
        "member-keys-stale",
        "still stale"
    );
    // The way out: the owner of one of them gives it another name, in the same transaction as the re-key.
    assert_eq!(
        again
            .member_rekey(T0, &[(ids[0], "Other".to_owned())])
            .await
            .unwrap(),
        2
    );
    assert_eq!(keys(&again).await, ["other", "same"]);
    // The rename is logged like a rename (old and new name); the keys alone are not.
    let c = again.store.read().await;
    let logged = c
        .query(
            "SELECT old_text, new_text FROM activity_change WHERE field = 'name' AND old_text IS NOT NULL",
            vec![],
        )
        .await
        .unwrap();
    assert_eq!(logged.len(), 1, "one entry for the one rename");
    let (old, new) = (
        fs_core_objects_store::codec::get_text(&logged[0], 0).unwrap(),
        fs_core_objects_store::codec::get_text(&logged[0], 1).unwrap(),
    );
    assert!(
        old.eq_ignore_ascii_case("same") && new == "Other",
        "{old} -> {new}"
    );
    drop(c);
    make(&again, Some(r), "c").await.unwrap();
    // A rename that names no member (a root, or an id nobody has) changes nothing.
    assert_eq!(
        again
            .member_rekey(T0, &[(r, "x".to_owned())])
            .await
            .unwrap_err()
            .code(),
        "record-unseen"
    );
}

#[tokio::test]
async fn a_re_key_that_swaps_two_keys_works_under_the_unique_name_index() {
    let h = host().await;
    let r = make(&h, None, "r").await.unwrap();
    make(&h, Some(r), "x").await.unwrap();
    make(&h, Some(r), "y").await.unwrap();
    // Older data had the two keys the other way round.
    for table in ["keys_folder", "fs_member_name"] {
        // Two steps, because the index is checked row by row.
        for statement in [
            format!(
                "UPDATE {table} SET name_key = 'tmp-' || name_key WHERE name_key IN ('x', 'y')"
            ),
            format!(
                "UPDATE {table} SET name_key = CASE name_key WHEN 'tmp-x' THEN 'y' WHEN 'tmp-y' THEN 'x' ELSE name_key END"
            ),
        ] {
            sql(&h, &statement, vec![]).await;
        }
    }
    sql(
        &h,
        "UPDATE fs_member_meta SET value = '0.0.1' WHERE name = 'icu4x'",
        vec![],
    )
    .await;
    let mut again = h;
    again.member_tables = tokio::sync::OnceCell::new();
    assert_eq!(again.member_rekey(T0, &[]).await.unwrap(), 2);
    assert_eq!(keys(&again).await, ["x", "y"]);
}

#[tokio::test]
async fn the_stored_stamp_is_the_stamp_of_the_data_that_runs() {
    let h = host().await;
    let r = make(&h, None, "r").await.unwrap();
    make(&h, Some(r), "a").await.unwrap();
    let c = h.store.read().await;
    let rows = c
        .query(
            "SELECT value FROM fs_member_meta WHERE name = 'icu4x'",
            vec![],
        )
        .await
        .unwrap();
    let stored = fs_core_objects_store::codec::get_text(&rows[0], 0).unwrap();
    assert_eq!(stored, fs_object_path::data_stamp());
    assert!(stored.starts_with("v1:") && stored.len() == 19, "{stored}");
}

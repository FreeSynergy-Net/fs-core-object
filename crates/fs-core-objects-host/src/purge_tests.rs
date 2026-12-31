//! The follower sweep of a purge is on record and resumes: a purge that is committed but whose sweep did not run leaves the followers
//! swept by the next `resume_sweeps`, and a second resume finds nothing.
//!
//! Pattern: Test of a work list on record (the unit alone stands for a crash before the sweep).

use fs_core_objects_store::Store;
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};

use crate::support::me;
use crate::{KindData, ObjectHost};

/// Test hook: the parents whose sweep fails. One list shared by tests that may run in parallel: it is safe only because every test names ids
/// it just made (fresh ids), so no test fails another's sweep.
pub(crate) static FAIL: std::sync::Mutex<Vec<fs_core_value::ObjectId>> =
    std::sync::Mutex::new(Vec::new());

const T0: i64 = 1_794_823_200_000;

pub(crate) fn kind(name: &str, fields: Vec<FieldData>, sees: Vec<Sees>) -> KindSource {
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
        sees,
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

fn row(title: &str) -> Vec<(String, String)> {
    vec![("title".to_owned(), title.to_owned())]
}

#[tokio::test]
async fn a_sweep_left_on_record_by_a_committed_purge_is_finished_by_the_next_resume() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let group = kind(
        "Group",
        vec![FieldData::required("title", FieldType::Text)],
        vec![Sees::Shared],
    );
    let mut member = kind(
        "Membership",
        vec![
            FieldData::required("title", FieldType::Text),
            FieldData::required("parent", FieldType::Ref),
        ],
        Vec::new(),
    );
    member.refs = vec![("parent".into(), "Group".into())];
    member.read_only = vec!["parent".into()];
    member.word_written = vec!["parent".into()];
    member.follows = Some("parent".into());
    let key = h
        .register_module("groups", &[group, member], &[], &[], 0)
        .await
        .unwrap();
    let mine = me(1);
    let g = mine.write().unwrap();
    let made = h.create("Group", &row("g"), &g, T0).await.unwrap();
    let mut given = row("m");
    given.push(("parent".to_owned(), made.id.to_string()));
    let follower = h
        .module_write_create("Membership", &key, &given, &g, T0 + 1)
        .await
        .unwrap();
    let trashed = h
        .delete("Group", made.id, made.revision, &g, T0 + 2)
        .await
        .unwrap();
    // The purge commits; the process "dies" before the sweep: only the unit runs.
    h.tombstone_tables(T0 + 3).await.unwrap();
    let spec = h.kind("Group").unwrap();
    let actor = crate::caller::person(&mine).unwrap();
    h.purge_unit(&spec, made.id, Some((trashed.revision, &actor)), T0 + 3)
        .await
        .unwrap();
    assert!(h.purged(follower.id).await.unwrap().is_none());
    // The next start finishes it, and a second resume finds nothing to do.
    h.resume_sweeps(T0 + 4).await.unwrap();
    assert!(h.purged(follower.id).await.unwrap().is_some());
    h.resume_sweeps(T0 + 5).await.unwrap();
}

#[tokio::test]
async fn two_resumes_at_once_both_finish_and_the_follower_is_swept_once() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let group = kind(
        "Group",
        vec![FieldData::required("title", FieldType::Text)],
        vec![Sees::Shared],
    );
    let mut member = kind(
        "Membership",
        vec![
            FieldData::required("title", FieldType::Text),
            FieldData::required("parent", FieldType::Ref),
        ],
        Vec::new(),
    );
    member.refs = vec![("parent".into(), "Group".into())];
    member.read_only = vec!["parent".into()];
    member.word_written = vec!["parent".into()];
    member.follows = Some("parent".into());
    let key = h
        .register_module("groups", &[group, member], &[], &[], 0)
        .await
        .unwrap();
    let mine = me(1);
    let g = mine.write().unwrap();
    let made = h.create("Group", &row("g"), &g, T0).await.unwrap();
    let mut followers = Vec::new();
    for n in 0..5 {
        let mut given = row(&format!("m{n}"));
        given.push(("parent".to_owned(), made.id.to_string()));
        let f = h
            .module_write_create("Membership", &key, &given, &g, T0 + 1 + n)
            .await
            .unwrap();
        followers.push(f.id);
    }
    let trashed = h
        .delete("Group", made.id, made.revision, &g, T0 + 10)
        .await
        .unwrap();
    h.tombstone_tables(T0 + 11).await.unwrap();
    let spec = h.kind("Group").unwrap();
    let actor = crate::caller::person(&mine).unwrap();
    h.purge_unit(&spec, made.id, Some((trashed.revision, &actor)), T0 + 11)
        .await
        .unwrap();
    // Two resumes race over the same follower rows: the loser finds a follower gone, which counts as done.
    let (a, b) = tokio::join!(h.resume_sweeps(T0 + 12), h.resume_sweeps(T0 + 12));
    assert!(a.is_ok() && b.is_ok());
    for id in followers {
        assert!(h.purged(id).await.unwrap().is_some());
    }
}

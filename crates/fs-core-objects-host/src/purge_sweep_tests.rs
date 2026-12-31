//! The sweep list of a purge: the order, a failing row counted and skipped, a kind that is not registered yet that stays, and a list longer
//! than one page.
//!
//! Pattern: Test of a work list on record (pending rows written by hand, the failure of one row by a test hook).

use fs_core_objects_store::Store;
use fs_core_objects_store::codec::{get_int, id_value, text};
use fs_core_value::ObjectId;
use fs_format_fsp::{FieldData, FieldType, Sees};

use crate::purge_tests::{FAIL, kind};
use crate::{KindData, ObjectHost};

const T0: i64 = 1_794_823_200_000;

async fn host() -> ObjectHost {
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
    h.register_module("groups", &[group], &[], &[], 0)
        .await
        .unwrap();
    h.tombstone_tables(T0).await.unwrap();
    h
}

async fn pending(h: &ObjectHost, id: ObjectId, kind: &str) {
    let c = h.store.begin().await.unwrap();
    let r = c
        .exec(
            "INSERT INTO fs_tombstone_sweep (id, kind, owner, failed) VALUES (?, ?, 'o', 0)",
            vec![id_value(id), text(kind)],
        )
        .await
        .map(|_| ());
    c.finish(r).await.unwrap();
}

async fn left(h: &ObjectHost) -> Vec<(ObjectId, i64)> {
    let c = h.store.read().await;
    let rows = c
        .query(
            "SELECT id, failed FROM fs_tombstone_sweep ORDER BY id",
            Vec::new(),
        )
        .await
        .unwrap();
    rows.iter()
        .map(|r| {
            (
                fs_core_objects_store::codec::get_id(r, 0).unwrap(),
                get_int(r, 1).unwrap(),
            )
        })
        .collect()
}

fn ids(n: usize) -> Vec<ObjectId> {
    (0..n)
        .map(|i| fs_core_objects_store::new_id(T0 + i64::try_from(i).unwrap()).unwrap())
        .collect()
}

#[tokio::test]
async fn a_failing_row_is_counted_and_skipped_while_the_next_row_is_swept() {
    let h = host().await;
    let three = ids(3);
    for id in &three {
        pending(&h, *id, "Group").await;
    }
    FAIL.lock().unwrap().push(three[1]);
    let r = h.resume_sweeps(T0 + 10).await;
    FAIL.lock().unwrap().clear();
    assert_eq!(r.unwrap_err().code(), "store-unavailable");
    assert_eq!(left(&h).await, vec![(three[1], 1)]);
    // The next call, without the failure, finishes it.
    h.resume_sweeps(T0 + 11).await.unwrap();
    assert_eq!(left(&h).await.len(), 0);
}

#[tokio::test]
async fn a_row_of_a_kind_not_registered_yet_stays_until_the_kind_is() {
    let h = host().await;
    let one = ids(1)[0];
    pending(&h, one, "Later").await;
    // The row stays on record and the answer says one row is left.
    assert_eq!(h.resume_sweeps(T0 + 10).await.unwrap(), 1);
    assert_eq!(left(&h).await, vec![(one, 0)]);
    let later = kind(
        "Later",
        vec![FieldData::required("title", FieldType::Text)],
        vec![Sees::Shared],
    );
    h.register_module("more", &[later], &[], &[], 0)
        .await
        .unwrap();
    h.resume_sweeps(T0 + 11).await.unwrap();
    assert_eq!(left(&h).await.len(), 0);
}

#[tokio::test]
async fn more_rows_of_an_unregistered_kind_than_any_cap_do_not_hide_the_row_behind_them() {
    let h = host().await;
    let all = ids(601);
    for id in &all[..600] {
        pending(&h, *id, "Never").await;
    }
    pending(&h, all[600], "Group").await;
    // The answer says 600 rows are left; the sweepable row behind them is done.
    assert_eq!(h.resume_sweeps(T0 + 1000).await.unwrap(), 600);
    let rest = left(&h).await;
    assert_eq!(rest.len(), 600);
    assert!(rest.iter().all(|(id, _)| *id != all[600]));
}

//! The guard's refusals that tell nothing: an approval that is one writer's alone, a held group that is absent, and a trashed group on the
//! path (restoring it must not close a cycle).
//!
//! Pattern: Test double by hand - the approval rows are written with the row builder.

#![allow(clippy::many_single_char_names)]

use crate::group_nest_tests::{approve_as, circle, err, host, kind, nest, who};
use crate::support::me;

const T0: i64 = 1_794_823_200_000;

#[tokio::test]
async fn an_approval_of_one_writer_alone_is_none_and_the_answer_does_not_tell_whether_the_group_exists()
 {
    let h = host(8).await;
    let (a, stranger) = (circle(&h, 1).await, circle(&h, 2).await);
    // The holder's owner stored both the request and the approval: the held group's owner never asked.
    approve_as(&h, a, stranger, &who(1), &who(1)).await;
    let v = me(1);
    let g = v.write().unwrap();
    let r = h.group_nest("Circle", a, "Circle", stranger, &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "approval-missing");
    // A group that does not exist, with and without a stored approval, answers the same.
    let absent = fs_core_objects_store::new_id(T0 + 7).unwrap();
    let r = h.group_nest("Circle", a, "Circle", absent, &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "approval-missing");
    approve_as(&h, a, absent, &who(1), &who(1)).await;
    let r = h.group_nest("Circle", a, "Circle", absent, &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "approval-missing");
}

#[tokio::test]
async fn a_trashed_group_on_the_path_still_stops_a_cycle() {
    let h = host(8).await;
    let (a, b, c) = (
        circle(&h, 1).await,
        circle(&h, 1).await,
        circle(&h, 1).await,
    );
    nest(&h, 1, a, b).await.unwrap();
    nest(&h, 1, b, c).await.unwrap();
    let v = me(1);
    let g = v.write().unwrap();
    let rev = h
        .group_state(&h.kind("Circle").unwrap(), &kind(8).group.unwrap(), b)
        .await
        .unwrap()
        .0;
    h.delete("Circle", b, rev, &g, T0 + 9).await.unwrap();
    assert_eq!(nest(&h, 1, c, a).await, err("nest-cycle"));
}

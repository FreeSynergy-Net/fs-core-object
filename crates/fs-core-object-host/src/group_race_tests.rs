//! The two races the cycle guard exists for, planned and written by hand: two crossing nests, and two chains that together are too deep.
//!
//! Pattern: Test double by hand - the plans of two words are made first and written one after the other.

#![allow(clippy::many_single_char_names)]

use crate::group_nest::Ends;
use crate::group_nest_tests::{approve, circle, host, who};
use crate::support::me;
use fs_core_value::ObjectId;

const T0: i64 = 1_794_823_200_000;

fn ends(holder: ObjectId, held: ObjectId) -> Ends<'static> {
    Ends {
        holder_kind: "Circle",
        holder,
        held_kind: "Circle",
        held,
    }
}

#[tokio::test]
async fn two_crossing_nests_cannot_both_be_written() {
    let h = host(8).await;
    let (a, b) = (circle(&h, 1).await, circle(&h, 1).await);
    approve(&h, a, b, 1).await;
    approve(&h, b, a, 1).await;
    let me1 = who(1);
    let first = h.nest_plan(ends(a, b), &me1, T0).await.unwrap();
    let second = h.nest_plan(ends(b, a), &me1, T0).await.unwrap();
    h.nest_write(first, &me1, T0).await.unwrap();
    let r = h.nest_write(second, &me1, T0).await;
    assert_eq!(r.unwrap_err().code(), "tree-moved");
    let v = me(1);
    let g = v.write().unwrap();
    let r = h.group_nest("Circle", b, "Circle", a, &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "nest-cycle");
}

#[tokio::test]
async fn two_chains_that_together_are_too_deep_cannot_both_be_written() {
    let h = host(1).await;
    let (a, b, c) = (
        circle(&h, 1).await,
        circle(&h, 1).await,
        circle(&h, 1).await,
    );
    approve(&h, a, b, 1).await;
    approve(&h, b, c, 1).await;
    let me1 = who(1);
    let first = h.nest_plan(ends(a, b), &me1, T0).await.unwrap();
    let second = h.nest_plan(ends(b, c), &me1, T0).await.unwrap();
    h.nest_write(first, &me1, T0).await.unwrap();
    let r = h.nest_write(second, &me1, T0).await;
    assert_eq!(r.unwrap_err().code(), "tree-moved");
    let v = me(1);
    let g = v.write().unwrap();
    let r = h.group_nest("Circle", b, "Circle", c, &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "nest-too-deep");
}

#[tokio::test]
async fn nests_that_race_leave_an_acyclic_graph() {
    let h = host(8).await;
    let (a, b) = (circle(&h, 1).await, circle(&h, 1).await);
    approve(&h, a, b, 1).await;
    approve(&h, b, a, 1).await;
    let v = me(1);
    let g = v.write().unwrap();
    let (x, y) = tokio::join!(
        h.group_nest("Circle", a, "Circle", b, &g, T0),
        h.group_nest("Circle", b, "Circle", a, &g, T0),
    );
    assert_eq!(usize::from(x.is_ok()) + usize::from(y.is_ok()), 1);
}

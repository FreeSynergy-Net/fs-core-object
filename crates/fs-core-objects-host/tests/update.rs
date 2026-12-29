//! The words `update`, `delete` and `restore`: change under the seen revision, trash and take back; only the owner, only a live record.

mod plans_fixture;
mod support;

use fs_core_objects_host::ObjectHost;
use fs_core_value::ObjectId;
use plans_fixture::plans;
use support::{As, me};

const T0: i64 = 1_794_823_200_000;

fn fields(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

async fn update(
    h: &ObjectHost,
    id: ObjectId,
    expect: u64,
    given: &[(&str, &str)],
    who: u8,
) -> Result<u64, &'static str> {
    let verified = me(who);
    let grant = verified.write().unwrap();
    h.update("Plan", id, expect, &fields(given), &grant, T0 + 1)
        .await
        .map(|c| c.revision)
        .map_err(|r| r.code())
}

async fn values(h: &ObjectHost, who: u8) -> Vec<(String, String)> {
    h.list_as("Plan", who, None, 10).await.unwrap().records[0]
        .values
        .clone()
}

#[tokio::test]
async fn an_update_changes_fields_and_parts_under_the_seen_revision() {
    let h = plans().await;
    let made = h
        .create_as(
            "Plan",
            &fields(&[("title", "Trip"), ("step-1-label", "book")]),
            1,
            T0,
        )
        .await
        .unwrap();
    // Change the title, change part 1, add part 2.
    let rev = update(
        &h,
        made.id,
        1,
        &[
            ("title", "Trip 2"),
            ("step-1-label", "booked"),
            ("step-2-label", "pack"),
        ],
        1,
    )
    .await
    .unwrap();
    assert_eq!(rev, 2);
    let shown = values(&h, 1).await;
    assert!(shown.contains(&("title".into(), "Trip 2".into())));
    assert!(shown.contains(&("step-1-label".into(), "booked".into())));
    assert!(shown.contains(&("step-2-label".into(), "pack".into())));
    // A stale revision changes nothing; part 1 goes away.
    assert_eq!(
        update(&h, made.id, 1, &[("title", "late")], 1).await,
        Err("changed")
    );
    assert_eq!(
        update(&h, made.id, 2, &[("step-1-remove", "true")], 1).await,
        Ok(3)
    );
    let shown = values(&h, 1).await;
    assert!(!shown.iter().any(|(n, _)| n == "step-1-label"));
    assert!(shown.contains(&("step-2-label".into(), "pack".into())));
}

#[tokio::test]
async fn only_the_owner_updates_deletes_and_restores_a_live_record() {
    let h = plans().await;
    let made = h
        .create_as("Plan", &fields(&[("title", "mine")]), 1, T0)
        .await
        .unwrap();
    assert_eq!(
        update(&h, made.id, 1, &[("title", "x")], 2).await,
        Err("record-unseen")
    );
    assert_eq!(
        update(&h, made.id, 1, &[("status", "done")], 1).await,
        Err("field-read-only")
    );
    assert_eq!(update(&h, made.id, 1, &[], 1).await, Err("field-missing"));
    let other = me(2);
    let grant = other.write().unwrap();
    assert_eq!(
        h.delete("Plan", made.id, 1, &grant, T0)
            .await
            .unwrap_err()
            .code(),
        "record-unseen"
    );
    assert_eq!(
        h.restore("Plan", made.id, &grant, T0)
            .await
            .unwrap_err()
            .code(),
        "record-unseen"
    );
    let owner = me(1);
    let grant = owner.write().unwrap();
    assert_eq!(
        h.restore("Plan", made.id, &grant, T0)
            .await
            .unwrap_err()
            .code(),
        "record-unseen",
        "not trashed yet"
    );
    assert_eq!(
        h.delete("Plan", made.id, 9, &grant, T0)
            .await
            .unwrap_err()
            .code(),
        "changed"
    );
    let gone = h.delete("Plan", made.id, 1, &grant, T0).await.unwrap();
    assert_eq!(gone.revision, 2);
    assert_eq!(
        h.list_as("Plan", 1, None, 10).await.unwrap().records.len(),
        0
    );
    assert_eq!(
        update(&h, made.id, 2, &[("title", "x")], 1).await,
        Err("record-unseen"),
        "trashed"
    );
    let back = h.restore("Plan", made.id, &grant, T0).await.unwrap();
    assert_eq!(back.revision, 3);
    assert_eq!(
        h.list_as("Plan", 1, None, 10).await.unwrap().records.len(),
        1
    );
}

#[tokio::test]
async fn a_non_owner_learns_nothing_about_a_record_by_any_expect_or_remove_marker() {
    let h = plans().await;
    let made = h
        .create_as(
            "Plan",
            &fields(&[("title", "mine"), ("step-1-label", "a")]),
            1,
            T0,
        )
        .await
        .unwrap();
    for expect in [1, 7] {
        for given in [
            &[("title", "x")][..],
            &[("step-1-remove", "true")][..],
            &[("step-3-remove", "true")][..],
        ] {
            assert_eq!(
                update(&h, made.id, expect, given, 2).await,
                Err("record-unseen"),
                "{expect} {given:?}"
            );
        }
    }
    // The owner, with the same wrong expect, does learn it.
    assert_eq!(
        update(&h, made.id, 7, &[("title", "x")], 1).await,
        Err("changed")
    );
}

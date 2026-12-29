//! Interleavings in sequence on the real store (no threads, no hook): the host writes check inside the transaction, so a write that was
//! worked out from an older read is refused or, where no word guards it, the gap is shown. The race paths of a module are tested
//! through the module's own port and a fake (card 48), not through a seam in this host.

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
    title: &str,
) -> Result<u64, &'static str> {
    let verified = me(1);
    let grant = verified.write().unwrap();
    h.update(
        "Plan",
        id,
        expect,
        &fields(&[("title", title)]),
        &grant,
        T0 + 1,
    )
    .await
    .map(|c| c.revision)
    .map_err(|r| r.code())
}

async fn titles(h: &ObjectHost) -> Vec<String> {
    h.list_as("Plan", 1, None, 50)
        .await
        .unwrap()
        .records
        .iter()
        .flat_map(|r| r.values.iter().filter(|(k, _)| k == "title"))
        .map(|(_, v)| v.clone())
        .collect()
}

#[tokio::test]
async fn an_update_worked_out_from_an_older_read_is_refused_and_the_competing_write_stands() {
    let h = plans().await;
    let made = h
        .create_as("Plan", &fields(&[("title", "first")]), 1, T0)
        .await
        .unwrap();
    // both sides read revision 1; the competing writer commits first
    assert_eq!(update(&h, made.id, 1, "competing").await, Ok(2));
    assert_eq!(update(&h, made.id, 1, "stale").await, Err("changed"));
    assert_eq!(titles(&h).await, vec!["competing".to_owned()]);
}

#[tokio::test]
async fn a_delete_and_a_restore_worked_out_from_an_older_read_change_nothing() {
    let h = plans().await;
    let made = h
        .create_as("Plan", &fields(&[("title", "keep")]), 1, T0)
        .await
        .unwrap();
    assert_eq!(update(&h, made.id, 1, "edited").await, Ok(2));
    let owner = me(1);
    let grant = owner.write().unwrap();
    // a delete under the old revision is refused, the record stays live
    let stale = h.delete("Plan", made.id, 1, &grant, T0).await;
    assert_eq!(stale.unwrap_err().code(), "changed");
    assert_eq!(titles(&h).await, vec!["edited".to_owned()]);
    // two restores of one trashed record: the second finds nothing trashed
    h.delete("Plan", made.id, 2, &grant, T0).await.unwrap();
    h.restore("Plan", made.id, &grant, T0).await.unwrap();
    let second = h.restore("Plan", made.id, &grant, T0).await;
    assert_eq!(second.unwrap_err().code(), "record-unseen");
    assert_eq!(titles(&h).await.len(), 1);
}

#[tokio::test]
async fn a_reference_target_trashed_between_the_read_and_the_write_refuses_the_write() {
    let h = plans().await;
    let target = h
        .create_as("Plan", &fields(&[("title", "target")]), 1, T0)
        .await
        .unwrap();
    // the caller saw the target live, then the target is trashed before the write
    let owner = me(1);
    let grant = owner.write().unwrap();
    h.delete("Plan", target.id, 1, &grant, T0).await.unwrap();
    let child = h
        .create_as(
            "Plan",
            &fields(&[("title", "child"), ("parent", &target.id.to_string())]),
            1,
            T0,
        )
        .await;
    assert_eq!(child.unwrap_err().code(), "reference-unseen");
    assert!(titles(&h).await.is_empty(), "nothing was written");
}

/// THE GAP (write skew): a write that was decided on record A and writes record B is not guarded by `expect` (it is B's) or by a
/// reference (there is none). Today it passes after A changed. Card: `Hold` (the read revision of A checked inside the write unit,
/// error `Moved`) turns this row into a refusal; change the asserts then.
#[tokio::test]
async fn a_write_decided_on_a_record_that_changed_since_still_passes_today() {
    let h = plans().await;
    let membership = h
        .create_as("Plan", &fields(&[("title", "open membership")]), 1, T0)
        .await
        .unwrap();
    // the native read the membership open (revision 1) and decides to write a message
    let owner = me(1);
    let grant = owner.write().unwrap();
    // a competing word closes the membership in between
    h.delete("Plan", membership.id, 1, &grant, T0)
        .await
        .unwrap();
    // the message goes in: nothing names the membership, so nothing refuses it
    let message = h
        .create_as("Plan", &fields(&[("title", "message")]), 1, T0)
        .await;
    assert!(message.is_ok(), "the gap Hold must close");
    assert_eq!(titles(&h).await, vec!["message".to_owned()]);
}

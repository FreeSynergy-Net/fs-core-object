//! `record_by_name`: the record of a name with its parts and the sight of `get`; two of one name are refused, never the newest.

mod items_fixture;
mod support;

use items_fixture::{T0, given, host};
use support::{As, me};

fn code<T: std::fmt::Debug>(r: Result<T, fs_core_objects_host::Refusal>) -> &'static str {
    r.unwrap_err().code()
}

#[tokio::test]
async fn the_record_of_a_name_comes_with_its_parts_and_only_to_who_sees_it() {
    let h = host(10).await;
    let made = h
        .create_as("Document", &given(&[("title", "new-task")]), 1, T0)
        .await
        .unwrap();
    let mine = me(1);
    let row = h
        .record_by_name("Document", "new-task", &mine)
        .await
        .unwrap();
    assert_eq!(row.id, made.id);
    assert_eq!(row.name, "new-task");
    // Another person, an absent name and a trashed record answer alike.
    assert_eq!(
        code(h.record_by_name("Document", "new-task", &me(2)).await),
        "record-unseen"
    );
    assert_eq!(
        code(h.record_by_name("Document", "nothing", &mine).await),
        "record-unseen"
    );
    let rev = row.revision;
    h.delete("Document", made.id, rev, &mine.write().unwrap(), T0 + 1)
        .await
        .unwrap();
    assert_eq!(
        code(h.record_by_name("Document", "new-task", &mine).await),
        "record-unseen"
    );
}

#[tokio::test]
async fn two_records_of_one_name_are_refused_never_the_newest() {
    let h = host(10).await;
    for _ in 0..2 {
        h.create_as("Document", &given(&[("title", "twice")]), 1, T0)
            .await
            .unwrap();
    }
    assert_eq!(
        code(h.record_by_name("Document", "twice", &me(1)).await),
        "name-ambiguous"
    );
}

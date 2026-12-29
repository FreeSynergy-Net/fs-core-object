//! `module_unit` (creates and updates of several kinds in ONE transaction) and `module_list_owned` (the principal's own records of a module kind).

mod support;
mod unit_fixture;

use fs_connection_local_contract::Acting;
use fs_core_objects_host::ModuleWrite;
use fs_format_fsp::{FieldData, FieldType};
use support::{As, call};
use unit_fixture::{T0, challenge, count, decision, fields, kind, setup};

#[tokio::test]
async fn a_unit_writes_several_kinds_in_one_transaction() {
    let (h, key) = setup().await;
    let seat = call(3, Acting::Machine, None, true);
    let done = h
        .module_unit(
            &key,
            &[decision("d"), challenge("t1")],
            &seat.write().unwrap(),
            T0,
        )
        .await
        .unwrap();
    assert_eq!(done.len(), 2);
    assert_eq!(
        (count(&h, "Decision").await, count(&h, "Challenge").await),
        (1, 1)
    );
}

#[tokio::test]
async fn a_taken_unique_value_refuses_the_whole_unit() {
    let (h, key) = setup().await;
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    h.module_unit(&key, &[decision("a"), challenge("same")], &g, T0)
        .await
        .unwrap();
    let r = h
        .module_unit(&key, &[decision("b"), challenge("same")], &g, T0 + 1)
        .await;
    assert_eq!(r.unwrap_err().code(), "value-taken");
    assert_eq!(count(&h, "Decision").await, 1);
}

#[tokio::test]
async fn an_update_and_a_create_commit_together_and_a_stale_revision_refuses_both() {
    let (h, key) = setup().await;
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    let made = h.module_unit(&key, &[decision("a")], &g, T0).await.unwrap();
    let end = |expect: u64| ModuleWrite::Update {
        kind: "Decision".into(),
        id: made[0].id,
        expect,
        fields: fields(&[("ended", "5")]),
    };
    let stale = h
        .module_unit(
            &key,
            &[challenge("t"), end(made[0].revision + 7)],
            &g,
            T0 + 1,
        )
        .await;
    assert_eq!(stale.unwrap_err().code(), "changed");
    assert_eq!(count(&h, "Challenge").await, 0);
    let ok = h
        .module_unit(&key, &[challenge("t"), end(made[0].revision)], &g, T0 + 2)
        .await
        .unwrap();
    assert_eq!(ok.len(), 2);
    let page = h
        .module_list_owned("Decision", &key, &seat, None, None, 10)
        .await
        .unwrap();
    assert_eq!(page.records.len(), 1);
    assert_eq!(page.records[0].id, made[0].id);
    assert_eq!(page.records[0].revision, ok[1].revision);
    assert!(
        page.records[0]
            .values
            .iter()
            .any(|(n, v)| n == "ended" && v == "5")
    );
}

#[tokio::test]
async fn the_size_the_key_the_kind_and_a_record_named_twice_are_checked() {
    let (h, key) = setup().await;
    let other = h
        .register_module(
            "other",
            &[kind(
                "Memo",
                vec![FieldData::required("title", FieldType::Text)],
            )],
            &[],
            &[],
            1,
        )
        .await
        .unwrap();
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    let r = h.module_unit(&key, &[], &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "unit-too-big");
    let r = h.module_unit(&other, &[decision("x")], &g, T0).await;
    assert_eq!(r.unwrap_err().code(), "module-key-wrong");
    let made = h.module_unit(&key, &[decision("a")], &g, T0).await.unwrap();
    let end = ModuleWrite::Update {
        kind: "Decision".into(),
        id: made[0].id,
        expect: made[0].revision,
        fields: fields(&[("ended", "1")]),
    };
    let r = h.module_unit(&key, &[end.clone(), end], &g, T0 + 1).await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
    let ai = call(3, Acting::Ai, None, true);
    let r = h
        .module_unit(&key, &[decision("y")], &ai.write().unwrap(), T0 + 2)
        .await;
    assert_eq!(r.unwrap_err().code(), "actor-not-a-person");
    assert_eq!(count(&h, "Decision").await, 1);
}

#[tokio::test]
async fn the_owned_read_shows_only_the_principals_records_also_of_a_shared_kind() {
    let (h, key) = setup().await;
    let mine = call(3, Acting::Machine, None, true);
    let note = |title: &str| ModuleWrite::Create {
        kind: "Notice".into(),
        fields: fields(&[("title", title)]),
    };
    h.module_unit(&key, &[note("mine")], &mine.write().unwrap(), T0)
        .await
        .unwrap();
    h.create_as("Notice", &fields(&[("title", "theirs")]), 9, T0 + 1)
        .await
        .unwrap();
    let page = h
        .module_list_owned("Notice", &key, &mine, None, None, 10)
        .await
        .unwrap();
    assert_eq!(page.records.len(), 1);
    // The person's own word follows the sight of the kind: it shows both.
    assert_eq!(
        h.list_as("Notice", 8, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        2
    );
    let wrong = h
        .register_module(
            "other",
            &[kind(
                "Memo",
                vec![FieldData::required("title", FieldType::Text)],
            )],
            &[],
            &[],
            1,
        )
        .await
        .unwrap();
    let r = h
        .module_list_owned("Notice", &wrong, &mine, None, None, 10)
        .await;
    assert_eq!(r.unwrap_err().code(), "module-key-wrong");
}

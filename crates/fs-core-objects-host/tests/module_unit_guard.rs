//! The read-guard of `module_unit`, the create slots of a refused unit, the per-owner unique lookup and the words of a module on a kind that offers only `read`.

mod support;
mod unit_fixture;

use fs_connection_local_contract::Acting;
use fs_core_objects_host::{KindData, ModuleWrite, ObjectHost};
use fs_core_objects_store::Store;
use fs_format_fsp::{FieldData, FieldType, WordSet};
use support::{As, call};
use unit_fixture::{T0, challenge, count, decision, fields, guard_kinds, kind, setup};

#[tokio::test]
async fn a_read_guard_refuses_the_whole_unit_when_the_record_moved_or_is_gone() {
    let (h, key) = setup().await;
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    let stay = h
        .module_unit(&key, &[decision("stay")], &g, T0)
        .await
        .unwrap();
    let guard = |expect: u64| ModuleWrite::Guard {
        kind: "Decision".into(),
        id: stay[0].id,
        expect,
    };
    // The guard holds: the other write is stored.
    h.module_unit(
        &key,
        &[guard(stay[0].revision), decision("sent")],
        &g,
        T0 + 1,
    )
    .await
    .unwrap();
    // The stay is closed (moves its revision): the same decision is refused, nothing is stored.
    let end = ModuleWrite::Update {
        kind: "Decision".into(),
        id: stay[0].id,
        expect: stay[0].revision,
        fields: fields(&[("ended", "9")]),
    };
    h.module_unit(&key, &[end], &g, T0 + 2).await.unwrap();
    let r = h
        .module_unit(
            &key,
            &[guard(stay[0].revision), decision("late")],
            &g,
            T0 + 3,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "guard-failed");
    assert_eq!(count(&h, "Decision").await, 2);
    // A guard alone writes nothing and is refused as an empty unit.
    let r = h.module_unit(&key, &[guard(1)], &g, T0 + 4).await;
    assert_eq!(r.unwrap_err().code(), "unit-no-write");
}

#[tokio::test]
async fn a_guard_on_a_shared_kind_holds_for_a_record_of_another_person() {
    let (h, key) = setup().await;
    let theirs = h
        .create_as("Notice", &fields(&[("title", "theirs")]), 9, T0)
        .await
        .unwrap();
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    let guard = |expect: u64| ModuleWrite::Guard {
        kind: "Notice".into(),
        id: theirs.id,
        expect,
    };
    h.module_unit(&key, &[guard(theirs.revision), decision("d")], &g, T0 + 1)
        .await
        .unwrap();
    let r = h
        .module_unit(
            &key,
            &[guard(theirs.revision + 1), decision("e")],
            &g,
            T0 + 2,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "guard-failed");
    // A kind that is not shared stays the principal's own: the other person's decision is no guard.
    let other = h
        .create_as("Decision", &fields(&[("title", "x")]), 9, T0 + 3)
        .await
        .unwrap();
    let own_only = ModuleWrite::Guard {
        kind: "Decision".into(),
        id: other.id,
        expect: other.revision,
    };
    let r = h
        .module_unit(&key, &[own_only, decision("f")], &g, T0 + 4)
        .await;
    assert_eq!(r.unwrap_err().code(), "guard-failed");
}

#[tokio::test]
async fn a_refused_unit_uses_no_create_slot_and_a_unique_lookup_is_the_askers_own() {
    let mut limits = fs_core_objects_host::Limits::default();
    limits.max_module_creates_per_hour = 2;
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
    .with_limits(limits);
    let key = h
        .register_module("guarding", &guard_kinds(), &[], &[], 0)
        .await
        .unwrap();
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    h.module_unit(&key, &[challenge("t")], &g, T0)
        .await
        .unwrap();
    // A refused unit (the token is taken) gives its create slot back: the next unit still fits under the ceiling of two.
    let r = h.module_unit(&key, &[challenge("t")], &g, T0 + 1).await;
    assert_eq!(r.unwrap_err().code(), "value-taken");
    h.module_unit(&key, &[challenge("u")], &g, T0 + 2)
        .await
        .unwrap();
    // Two people hold one value of a per-owner unique field: each finds their own record.
    h.create_as(
        "Challenge",
        &fields(&[("title", "c"), ("token", "x")]),
        9,
        T0 + 2,
    )
    .await
    .unwrap();
    h.create_as(
        "Challenge",
        &fields(&[("title", "c"), ("token", "x")]),
        10,
        T0 + 3,
    )
    .await
    .unwrap();
    for n in [9, 10] {
        let who = support::me(n);
        let found = h
            .find_unique("Challenge", "token", "x", &who)
            .await
            .unwrap();
        assert!(found.is_some());
    }
}

#[tokio::test]
async fn a_kind_that_offers_only_read_is_written_by_the_words_of_its_module_and_by_no_generic_word()
{
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let mut key_kind = kind(
        "DeviceKey",
        vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional("ended", FieldType::Int),
        ],
    );
    key_kind.sets = vec![WordSet::Read];
    key_kind.read_only = vec!["ended".into()];
    key_kind.word_written = vec!["ended".into()];
    let key = h
        .register_module("guarding", &[key_kind], &[], &[], 0)
        .await
        .unwrap();
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    // The generic word of a person: refused. The module's words: written.
    let r = h
        .create_as("DeviceKey", &fields(&[("title", "k")]), 8, T0)
        .await;
    assert_eq!(r.unwrap_err().code(), "word-not-offered");
    let made = h
        .module_create("DeviceKey", &key, &fields(&[("title", "a")]), &g, T0 + 1)
        .await
        .unwrap();
    let unit = h
        .module_unit(
            &key,
            &[ModuleWrite::Create {
                kind: "DeviceKey".into(),
                fields: fields(&[("title", "b")]),
            }],
            &g,
            T0 + 2,
        )
        .await
        .unwrap();
    assert_eq!(unit.len(), 1);
    h.module_update(
        "DeviceKey",
        made.id,
        &key,
        made.revision,
        &fields(&[("ended", "1")]),
        &g,
        T0 + 3,
    )
    .await
    .unwrap();
    let me8 = support::me(8);
    let r = h
        .update(
            "DeviceKey",
            made.id,
            made.revision + 1,
            &fields(&[("title", "x")]),
            &me8.write().unwrap(),
            T0 + 4,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "word-not-offered");
}

#[tokio::test]
async fn the_owned_read_keeps_only_the_records_whose_field_equals_the_value() {
    let (h, key) = setup().await;
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    let made = h
        .module_unit(&key, &[decision("a"), decision("b")], &g, T0)
        .await
        .unwrap();
    let end = ModuleWrite::Update {
        kind: "Decision".into(),
        id: made[0].id,
        expect: made[0].revision,
        fields: fields(&[("ended", "5")]),
    };
    h.module_unit(&key, &[end], &g, T0 + 1).await.unwrap();
    let page = |filter: Option<(&'static str, &'static str)>| {
        let (h, key, seat) = (&h, &key, &seat);
        async move {
            h.module_list_owned("Decision", key, seat, filter, None, 10)
                .await
        }
    };
    assert_eq!(page(None).await.unwrap().records.len(), 2);
    let ended = page(Some(("ended", "5"))).await.unwrap();
    assert_eq!(ended.records.len(), 1);
    assert_eq!(ended.records[0].id, made[0].id);
    let by_title = page(Some(("title", "b"))).await.unwrap();
    assert_eq!(by_title.records.len(), 1);
    assert_eq!(
        page(Some(("nothing", "x"))).await.unwrap_err().code(),
        "field-unknown"
    );
    assert_eq!(
        page(Some(("ended", "soon"))).await.unwrap_err().code(),
        "value-invalid"
    );
}

//! `module_unit` (creates and updates of several kinds in ONE transaction) and `module_list_owned` (the principal's own records of a module
//! kind, with id, revision and every field).

mod support;

use fs_core_contract::Acting;
use fs_core_object_host::{KindData, ModuleKey, ModuleWrite, ObjectHost};
use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};
use fs_objects::Store;
use support::{As, call};

const T0: i64 = 1_794_823_200_000;

fn kind(name: &str, fields: Vec<FieldData>) -> KindSource {
    KindSource {
        kind: name.into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields,
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        sees: Sees::Owner,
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

/// `Decision` (owner only, `ended` is written by the module) and `Challenge` (owner only, `token` is unique per owner).
fn guard_kinds() -> Vec<KindSource> {
    let mut decision = kind(
        "Decision",
        vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional("ended", FieldType::Int),
        ],
    );
    decision.word_written = vec!["ended".into()];
    let mut challenge = kind(
        "Challenge",
        vec![
            FieldData::required("title", FieldType::Text),
            FieldData::optional("token", FieldType::Text),
        ],
    );
    challenge.unique = vec!["token".into()];
    let mut notice = kind(
        "Notice",
        vec![FieldData::required("title", FieldType::Text)],
    );
    notice.sees = Sees::Shared;
    vec![decision, challenge, notice]
}

async fn setup() -> (ObjectHost, ModuleKey) {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let key = h
        .register_module("guarding", &guard_kinds(), &[], &[], 0)
        .await
        .unwrap();
    (h, key)
}

fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
        .collect()
}

fn decision(title: &str) -> ModuleWrite {
    ModuleWrite::Create {
        kind: "Decision".into(),
        fields: fields(&[("title", title)]),
    }
}

fn challenge(token: &str) -> ModuleWrite {
    ModuleWrite::Create {
        kind: "Challenge".into(),
        fields: fields(&[("title", "c"), ("token", token)]),
    }
}

async fn count(h: &ObjectHost, kind: &str) -> usize {
    h.list_as(kind, 8, None, 50).await.unwrap().records.len()
}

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
        .module_list_owned("Decision", &key, &seat, None, 10)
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
    h.module_unit(&key, &[challenge("mine")], &mine.write().unwrap(), T0)
        .await
        .unwrap();
    h.create_as(
        "Challenge",
        &fields(&[("title", "c"), ("token", "theirs")]),
        9,
        T0 + 1,
    )
    .await
    .unwrap();
    let page = h
        .module_list_owned("Notice", &key, &mine, None, 10)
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
    let r = h.module_list_owned("Notice", &wrong, &mine, None, 10).await;
    assert_eq!(r.unwrap_err().code(), "module-key-wrong");
}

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
    let mut limits = fs_core_object_host::Limits::default();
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

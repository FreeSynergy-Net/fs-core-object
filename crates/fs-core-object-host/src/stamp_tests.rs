//! The stamp of a data write: the log of a run's write names the run (its caller as the way; the principal is the actor), a person's own
//! write names none.
//!
//! Pattern: Test over the real activity table.

use fs_core_contract::Acting;
use fs_objects::spec::Logical::{Ref, Text};
use fs_objects::{Col, Domain, Step, Store, Table};

use crate::support::{me, run_call};
use crate::{KindData, ObjectHost};

const T0: i64 = 1_794_823_200_000;
const NOTE: Table = Table {
    name: "stamps_note",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const DOMAIN: Domain = Domain::new("stamps", "stamps", &[NOTE], &[Step::Create(&[NOTE])]);

async fn contexts(h: &ObjectHost) -> Vec<Option<String>> {
    let c = h.store.read().await;
    c.query("SELECT context FROM activity ORDER BY id", vec![])
        .await
        .unwrap()
        .iter()
        .map(|r| fs_objects::codec::get_opt_text(r, 0).unwrap())
        .collect()
}

#[tokio::test]
async fn the_log_of_a_run_write_names_the_run_and_a_persons_own_write_names_none() {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let h = ObjectHost::new(store, vec![KindData::new("Note", &NOTE, "title")]).unwrap();
    let given = |t: &str| vec![("title".to_owned(), t.to_owned())];
    let run = run_call(3, Acting::Person, 1);
    h.create("Note", &given("by a run"), &run.write().unwrap(), T0)
        .await
        .unwrap();
    let mine = me(1);
    h.create("Note", &given("by hand"), &mine.write().unwrap(), T0 + 1)
        .await
        .unwrap();
    let logged = contexts(&h).await;
    assert_eq!(logged.len(), 2);
    assert!(logged[0].as_deref().is_some_and(|c| c.starts_with("run:")));
    assert_eq!(logged[1], None);
}

async fn changes(h: &ObjectHost, field: &str) -> Vec<Option<String>> {
    let c = h.store.read().await;
    c.query(
        "SELECT new_text FROM activity_change WHERE field = ? ORDER BY activity, seq",
        vec![fs_objects::codec::text(field)],
    )
    .await
    .unwrap()
    .iter()
    .map(|r| fs_objects::codec::get_opt_text(r, 0).unwrap())
    .collect()
}

#[tokio::test]
async fn a_runs_update_carries_the_run_in_its_stamp() {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let h = ObjectHost::new(store, vec![KindData::new("Note", &NOTE, "title")]).unwrap();
    let given = |t: &str| vec![("title".to_owned(), t.to_owned())];
    let mine = me(1);
    let made = h
        .create("Note", &given("a"), &mine.write().unwrap(), T0)
        .await
        .unwrap();
    let run = run_call(3, Acting::Person, 1);
    h.update(
        "Note",
        made.id,
        1,
        &given("b"),
        &run.write().unwrap(),
        T0 + 1,
    )
    .await
    .unwrap();
    let logged = contexts(&h).await;
    assert_eq!(logged.len(), 2);
    assert_eq!(logged[0], None);
    assert!(logged[1].as_deref().is_some_and(|c| c.starts_with("run:")));
}

fn module_kind() -> fs_format_fsp::KindSource {
    use fs_format_fsp::{AiAccess, FieldData, FieldType, KindSource, Sees, WordSet};
    KindSource {
        kind: "Entry".into(),
        key: String::new(),
        version: 1,
        title: "title".into(),
        label: None,
        fields: vec![FieldData::required("title", FieldType::Text)],
        parts: vec![],
        refs: vec![],
        read_only: vec![],
        sees: Sees::Owner,
        sets: vec![WordSet::Records],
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

#[tokio::test]
async fn the_module_create_log_names_the_module_the_seat_and_the_origin() {
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    let key = h
        .register_module("programs", &[module_kind()], &[], &[], 0)
        .await
        .unwrap();
    let seat = crate::support::call(3, Acting::Machine, None, true);
    h.module_create(
        "Entry",
        &key,
        &[("title".to_owned(), "pushed".to_owned())],
        &seat.write().unwrap(),
        T0,
    )
    .await
    .unwrap();
    assert_eq!(
        changes(&h, "module-word").await,
        vec![Some("programs".to_owned())]
    );
    let logged = contexts(&h).await;
    let line = logged[0].as_deref().unwrap();
    assert!(line.starts_with("module:programs seat:"), "{line}");
    assert!(line.contains("acting:Machine origin:Machine"), "{line}");
}

#[test]
fn a_seat_that_is_its_own_principal_is_refused_by_the_host_itself() {
    use fs_core_contract::{Stamp, StampParts};
    let who = |n: u8| {
        fs_core_value::Reference::parse(&format!("urn:uuid:01927f00-0000-7000-8000-0000000000a{n}"))
            .unwrap()
    };
    let mut parts: StampParts = crate::support::call(3, Acting::Machine, None, true)
        .stamp()
        .parts()
        .clone();
    // The door never mints this; a forged stamp is only a value here: the host answers the same.
    parts.principal = parts.caller.clone();
    assert_eq!(
        crate::caller::seat_of(&Stamp::from_parts(parts.clone()))
            .unwrap_err()
            .code(),
        "principal-not-person"
    );
    parts.principal = who(1);
    assert!(crate::caller::seat_of(&Stamp::from_parts(parts)).is_ok());
}

#[tokio::test]
async fn a_run_create_of_a_layered_kind_carries_the_run_and_a_persons_own_create_names_none() {
    let h = crate::layer_tests::host().await;
    let run = run_call(3, Acting::Person, 1);
    h.create(
        "Slot",
        &crate::layer_tests::title("by-a-run"),
        &run.write().unwrap(),
        T0,
    )
    .await
    .unwrap();
    let mine = me(1);
    h.create(
        "Slot",
        &crate::layer_tests::title("by-hand"),
        &mine.write().unwrap(),
        T0 + 1,
    )
    .await
    .unwrap();
    let logged = contexts(&h).await;
    assert_eq!(logged.len(), 2);
    assert!(logged[0].as_deref().is_some_and(|c| c.starts_with("run:")));
    assert_eq!(logged[1], None);
}

#[tokio::test]
async fn the_log_of_an_ai_write_names_the_ai_and_its_way() {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let mut note = KindData::new("Note", &NOTE, "title");
    note.ai_access = fs_format_fsp::AiAccess::Write;
    let h = ObjectHost::new(store, vec![note]).unwrap();
    let ai = crate::support::call(3, Acting::Ai, None, true);
    h.create(
        "Note",
        &[("title".to_owned(), "by an ai".to_owned())],
        &ai.write().unwrap(),
        T0,
    )
    .await
    .unwrap();
    let logged = contexts(&h).await;
    assert_eq!(logged.len(), 1);
    assert!(
        logged[0].as_deref().is_some_and(|c| c.starts_with("ai:")),
        "{logged:?}"
    );
}

#[tokio::test]
async fn the_log_of_a_run_that_an_ai_started_names_the_ai_and_the_run() {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let mut note = KindData::new("Note", &NOTE, "title");
    note.ai_access = fs_format_fsp::AiAccess::Write;
    let h = ObjectHost::new(store, vec![note]).unwrap();
    let run = run_call(3, Acting::Ai, 8);
    h.create(
        "Note",
        &[("title".to_owned(), "by an ai run".to_owned())],
        &run.write().unwrap(),
        T0,
    )
    .await
    .unwrap();
    let logged = contexts(&h).await;
    assert_eq!(logged.len(), 1);
    let context = logged[0].as_deref().unwrap_or_default();
    assert!(
        context.starts_with("ai:") && context.contains(" run:"),
        "{logged:?}"
    );
}

#[test]
fn a_person_stamp_whose_origin_is_an_ai_or_a_machine_is_no_person_for_the_host_itself() {
    use fs_core_contract::{Stamp, StampParts};
    let mut parts: StampParts = me(1).stamp().parts().clone();
    assert!(crate::caller::person_of(&Stamp::from_parts(parts.clone())).is_ok());
    // The door client never lets this through (origin must equal acting for a call that is no run); the host answers the same.
    for origin in [Acting::Ai, Acting::Machine, Acting::Run] {
        parts.origin_acting = origin;
        assert_eq!(
            crate::caller::person_of(&Stamp::from_parts(parts.clone()))
                .unwrap_err()
                .code(),
            "actor-not-a-person",
            "{origin:?}"
        );
    }
}

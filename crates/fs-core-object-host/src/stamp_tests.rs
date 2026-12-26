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

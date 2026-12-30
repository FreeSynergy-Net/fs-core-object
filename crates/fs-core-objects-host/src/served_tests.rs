//! The last check of a table-less kind's name, under the locks: a code kind registered after the first check takes the name first.
//!
//! Pattern: Check under the lock - the last test of a name and its entry happen while both registries are held.

use fs_core_objects_store::spec::Logical::{Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};
use fs_format_fsp::ServedBy;

use crate::served::{ServedKind, note};
use crate::{KindData, ObjectHost};

const NOTE: Table = Table {
    name: "servedt_note",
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
const DOMAIN: Domain = Domain::new("servedt", "servedt", &[NOTE], &[Step::Create(&[NOTE])]);

fn is_served(h: &ObjectHost, kind: &str) -> bool {
    h.served.lock().unwrap().iter().any(|s| s.kind == kind)
}

fn served(kind: &str) -> ServedKind {
    ServedKind {
        module: "feedmod".to_owned(),
        kind: kind.to_owned(),
        by: ServedBy::PersonFeed,
    }
}

#[tokio::test]
async fn a_name_taken_after_the_first_check_is_refused_and_a_free_one_is_noted() {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let h = ObjectHost::new(store, vec![KindData::new("Note", &NOTE, "title")]).unwrap();
    let taken = note(&h, vec![served("Note")]).unwrap_err();
    assert_eq!(taken.code(), "kind-exists");
    assert!(!is_served(&h, "Note"));
    note(&h, vec![served("activity")]).unwrap();
    assert!(is_served(&h, "activity"));
    let twice = note(&h, vec![served("activity")]).unwrap_err();
    assert_eq!(twice.code(), "kind-exists");
}

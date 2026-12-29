//! `one_per_owner`: one record per owner in the same transaction, the slot stays while the record is in the trash, the owner column is the
//! host's.
//!
//! Pattern: Test over the real store and its unique index.

use fs_core_objects_store::spec::Logical::{Iri, Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};

use crate::support::me;
use crate::{KindData, ObjectHost};

const T0: i64 = 1_794_823_200_000;
const PRIMARY: Table = Table {
    name: "opo_primary",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::req("owner", Iri),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &["CREATE UNIQUE INDEX opo_primary_owner ON opo_primary (owner)"],
};
const LOOSE: Table = Table {
    name: "opo_loose",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::req("owner", Iri),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const DOMAIN: Domain = Domain::new(
    "opo",
    "opo",
    &[PRIMARY, LOOSE],
    &[Step::Create(&[PRIMARY, LOOSE])],
);

fn row(title: &str) -> Vec<(String, String)> {
    vec![("title".to_owned(), title.to_owned())]
}

async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let kind = KindData::new("Primary", &PRIMARY, "title").one_per_owner("owner");
    ObjectHost::new(store, vec![kind]).unwrap()
}

#[tokio::test]
async fn a_second_record_of_one_owner_is_refused_and_another_owner_is_independent() {
    let h = host().await;
    let (one, two) = (me(1), me(2));
    h.create("Primary", &row("a"), &one.write().unwrap(), T0)
        .await
        .unwrap();
    let r = h
        .create("Primary", &row("b"), &one.write().unwrap(), T0 + 1)
        .await;
    assert_eq!(r.unwrap_err().code(), "one-per-owner-taken");
    h.create("Primary", &row("c"), &two.write().unwrap(), T0 + 2)
        .await
        .unwrap();
}

#[tokio::test]
async fn two_creates_at_once_give_one_record_and_one_taken() {
    let h = host().await;
    let one = me(1);
    let g = one.write().unwrap();
    let (first, second) = (row("a"), row("b"));
    let (a, b) = tokio::join!(
        h.create("Primary", &first, &g, T0),
        h.create("Primary", &second, &g, T0 + 1)
    );
    let mut codes: Vec<&str> = [a, b]
        .into_iter()
        .map(|r| r.map_or_else(|e| e.code(), |_| "ok"))
        .collect();
    codes.sort_unstable();
    assert_eq!(codes, ["ok", "one-per-owner-taken"]);
}

#[tokio::test]
async fn a_trashed_record_keeps_the_slot_and_the_owner_column_is_never_given() {
    let h = host().await;
    let one = me(1);
    let g = one.write().unwrap();
    let made = h.create("Primary", &row("a"), &g, T0).await.unwrap();
    h.delete("Primary", made.id, made.revision, &g, T0 + 1)
        .await
        .unwrap();
    let r = h.create("Primary", &row("b"), &g, T0 + 2).await;
    assert_eq!(r.unwrap_err().code(), "one-per-owner-taken");
    let given = vec![
        ("title".to_owned(), "c".to_owned()),
        ("owner".to_owned(), "someone-else".to_owned()),
    ];
    let r = h
        .create("Primary", &given, &me(2).write().unwrap(), T0 + 3)
        .await;
    assert_eq!(r.unwrap_err().code(), "computed-column-given");
}

#[tokio::test]
async fn a_kind_without_the_unique_index_or_a_read_only_column_is_refused_when_the_host_is_built() {
    for kind in [
        KindData::new("Loose", &LOOSE, "title").one_per_owner("owner"),
        KindData::new("Loose", &LOOSE, "title").one_per_owner("title"),
    ] {
        let store = Store::open(":memory:", 0).await.unwrap();
        store.register_domain(&DOMAIN, 0).await.unwrap();
        match ObjectHost::new(store, vec![kind]) {
            Err(e) => assert_eq!(e.code(), "one-per-owner-wrong"),
            Ok(_) => panic!("a kind without a unique owner index was accepted"),
        }
    }
}

#[tokio::test]
async fn an_update_naming_the_owner_column_is_refused_and_it_may_not_be_word_written() {
    let h = host().await;
    let one = me(1);
    let g = one.write().unwrap();
    let made = h.create("Primary", &row("a"), &g, T0).await.unwrap();
    let to_other = vec![("owner".to_owned(), me(2).stamp().caller().canonical())];
    let r = h
        .update("Primary", made.id, made.revision, &to_other, &g, T0 + 1)
        .await;
    assert_eq!(r.unwrap_err().code(), "computed-column-given");
    // A kind that lists the owner column as written by the module's word would let a trusted path move the slot: refused when built.
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let kind = KindData::new("Primary", &PRIMARY, "title")
        .one_per_owner("owner")
        .word_written(&["owner"]);
    match ObjectHost::new(store, vec![kind]) {
        Err(e) => assert_eq!(e.code(), "one-per-owner-wrong"),
        Ok(_) => panic!("an owner column that a module word may write was accepted"),
    }
}

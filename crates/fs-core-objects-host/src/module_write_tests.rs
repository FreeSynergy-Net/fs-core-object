//! `module_write_create` and `module_write_update`: a person's own hand writes the `word_written` columns, the host fills the computed
//! column from the stamp, and every other caller is refused.
//!
//! Pattern: Test over the real store with a kind that is a module's own (the sheet key for the computed column comes with the format).

use fs_connection_local_contract::Acting;
use fs_core_objects_store::spec::Logical::{Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};

use crate::module_key::ModuleKey;
use crate::support::{call, me, run_call};
use crate::{KindData, ObjectHost};

pub(crate) const T0: i64 = 1_794_823_200_000;
pub(crate) const PROFILE: Table = Table {
    name: "mw_profile",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::opt("describes", Text),
        Col::opt("published", Text),
        Col::opt("other", Text),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
pub(crate) const DOMAIN: Domain = Domain::new("mw", "mw", &[PROFILE], &[Step::Create(&[PROFILE])]);

pub(crate) fn given(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

async fn setup() -> (ObjectHost, ModuleKey) {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let mut kind = KindData::new("Profile", &PROFILE, "title")
        .read_only(&["describes", "published"])
        .word_written(&["describes", "published"])
        .computed_actor(&["describes"]);
    kind.module = Some("people".to_owned());
    let h = ObjectHost::new(store, vec![kind]).unwrap();
    (h, ModuleKey::new("people"))
}

async fn values(h: &ObjectHost, who: u8) -> Vec<(String, String)> {
    h.list("Profile", &me(who), None, 10).await.unwrap().records[0]
        .values
        .clone()
}

#[tokio::test]
async fn a_persons_hand_creates_with_the_actor_from_the_stamp_and_updates_a_listed_column() {
    let (h, key) = setup().await;
    let mine = me(1);
    let g = mine.write().unwrap();
    let made = h
        .module_write_create(
            "Profile",
            &key,
            &given(&[("title", "me"), ("published", "no")]),
            &g,
            T0,
        )
        .await
        .unwrap();
    let who = mine.stamp().caller().canonical();
    assert!(values(&h, 1).await.contains(&("describes".to_owned(), who)));
    h.module_write_update(
        "Profile",
        made.id,
        &key,
        made.revision,
        &given(&[("published", "yes")]),
        &g,
        T0 + 1,
    )
    .await
    .unwrap();
    assert!(
        values(&h, 1)
            .await
            .contains(&("published".to_owned(), "yes".to_owned()))
    );
}

#[tokio::test]
async fn a_computed_column_is_never_given_and_never_changed() {
    let (h, key) = setup().await;
    let mine = me(1);
    let g = mine.write().unwrap();
    let r = h
        .module_write_create(
            "Profile",
            &key,
            &given(&[("title", "x"), ("describes", "someone-else")]),
            &g,
            T0,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "computed-column-given");
    let made = h
        .module_write_create("Profile", &key, &given(&[("title", "x")]), &g, T0)
        .await
        .unwrap();
    let r = h
        .module_write_update(
            "Profile",
            made.id,
            &key,
            made.revision,
            &given(&[("describes", "someone-else")]),
            &g,
            T0 + 1,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "computed-column-set");
}

#[tokio::test]
async fn only_a_persons_own_hand_writes_and_the_key_comes_first() {
    let (h, key) = setup().await;
    let row = given(&[("title", "x")]);
    let run = run_call(3, Acting::Person, 1);
    let ai = call(3, Acting::Ai, None, true);
    let machine = call(3, Acting::Machine, None, true);
    let delegated = call(3, Acting::Ai, Some(1), true);
    for (who, code) in [
        (&run, "actor-not-a-person"),
        (&ai, "actor-not-a-person"),
        (&machine, "actor-not-a-person"),
        (&delegated, "delegated-not-served"),
    ] {
        let g = who.write().unwrap();
        let r = h.module_write_create("Profile", &key, &row, &g, T0).await;
        assert_eq!(r.unwrap_err().code(), code);
    }
    let mine = me(1);
    let g = mine.write().unwrap();
    for wrong in [ModuleKey::new("other"), ModuleKey::new("people")] {
        let r = h.module_write_create("Nothing", &wrong, &row, &g, T0).await;
        assert_eq!(r.unwrap_err().code(), "module-key-wrong");
    }
    let r = h
        .module_write_create("Profile", &ModuleKey::new("other"), &row, &g, T0)
        .await;
    assert_eq!(r.unwrap_err().code(), "module-key-wrong");
}

#[tokio::test]
async fn another_persons_record_is_unseen_and_a_stale_revision_is_changed() {
    let (h, key) = setup().await;
    let mine = me(1);
    let g = mine.write().unwrap();
    let made = h
        .module_write_create("Profile", &key, &given(&[("title", "x")]), &g, T0)
        .await
        .unwrap();
    let other = me(2);
    let go = other.write().unwrap();
    let r = h
        .module_write_update(
            "Profile",
            made.id,
            &key,
            made.revision,
            &given(&[("published", "y")]),
            &go,
            T0 + 1,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
    let r = h
        .module_write_update(
            "Profile",
            made.id,
            &key,
            made.revision + 5,
            &given(&[("published", "y")]),
            &g,
            T0 + 1,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "changed");
}

#[tokio::test]
async fn no_other_trusted_path_writes_a_computed_column_and_a_computed_column_must_be_word_written()
{
    let (h, key) = setup().await;
    // The machine seat of `module_create` is trusted for every `word_written` column, but never for a computed one.
    let seat = call(3, Acting::Machine, None, true);
    let g = seat.write().unwrap();
    let r = h
        .module_create(
            "Profile",
            &key,
            &given(&[("title", "x"), ("describes", "someone-else")]),
            &g,
            T0,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "computed-column-given");
    h.module_create("Profile", &key, &given(&[("title", "y")]), &g, T0)
        .await
        .unwrap();
    // The generic create names the column read-only or given: refused too.
    let mine = me(1);
    let r = h
        .create(
            "Profile",
            &given(&[("title", "z"), ("describes", "me")]),
            &mine.write().unwrap(),
            T0,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "computed-column-given");
    // The generic update naming a computed column is refused too.
    let made = h
        .create(
            "Profile",
            &given(&[("title", "u")]),
            &mine.write().unwrap(),
            T0,
        )
        .await
        .unwrap();
    let r = h
        .update(
            "Profile",
            made.id,
            made.revision,
            &given(&[("describes", "me")]),
            &mine.write().unwrap(),
            T0 + 1,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "computed-column-given");
    // A computed column that is not `word_written` is refused when the host is built.
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let bad = KindData::new("Profile", &PROFILE, "title")
        .read_only(&["describes"])
        .computed_actor(&["describes"]);
    match ObjectHost::new(store, vec![bad]) {
        Err(e) => assert_eq!(e.code(), "computed-invalid"),
        Ok(_) => panic!("a computed column that is not word_written was accepted"),
    }
}

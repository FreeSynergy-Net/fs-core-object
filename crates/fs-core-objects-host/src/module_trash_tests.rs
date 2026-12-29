//! `module_write_trash`: the module's own trash where the generic delete is absent; only the owner's own hand, the key first, restore stays.
//!
//! Pattern: Test over the real store with a kind that is a module's own.

use fs_connection_local_contract::Acting;
use fs_core_objects_store::Store;

use crate::module_key::ModuleKey;
use crate::module_write_tests::{DOMAIN, PROFILE, T0, given};
use crate::support::{me, run_call};
use crate::{KindData, ObjectHost};

#[tokio::test]
async fn the_module_trash_works_where_the_generic_delete_is_absent_and_restore_stays() {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let mut kind = KindData::new("Profile", &PROFILE, "title");
    kind.module = Some("people".to_owned());
    kind.absent = vec!["delete"];
    let h = ObjectHost::new(store, vec![kind]).unwrap();
    let key = ModuleKey::new("people");
    let mine = me(1);
    let g = mine.write().unwrap();
    let made = h
        .create("Profile", &given(&[("title", "x")]), &g, T0)
        .await
        .unwrap();
    let r = h
        .delete("Profile", made.id, made.revision, &g, T0 + 1)
        .await;
    assert_eq!(r.unwrap_err().code(), "word-not-offered");
    // Only the module's word, only the owner's own hand, the key first.
    let other = me(2);
    let r = h
        .module_write_trash(
            "Profile",
            made.id,
            &key,
            made.revision,
            &other.write().unwrap(),
            T0 + 1,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "record-unseen");
    let run = run_call(3, Acting::Person, 1);
    let r = h
        .module_write_trash(
            "Profile",
            made.id,
            &key,
            made.revision,
            &run.write().unwrap(),
            T0 + 1,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "actor-not-a-person");
    let r = h
        .module_write_trash(
            "Profile",
            made.id,
            &ModuleKey::new("other"),
            made.revision,
            &g,
            T0 + 1,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "module-key-wrong");
    let r = h
        .module_write_trash("Profile", made.id, &key, made.revision + 5, &g, T0 + 2)
        .await;
    assert_eq!(r.unwrap_err().code(), "changed");
    h.module_write_trash("Profile", made.id, &key, made.revision, &g, T0 + 2)
        .await
        .unwrap();
    assert_eq!(
        h.list("Profile", &mine, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        0
    );
    // `restore` is still the generic word.
    h.restore("Profile", made.id, &g, T0 + 3).await.unwrap();
    assert_eq!(
        h.list("Profile", &mine, None, 10)
            .await
            .unwrap()
            .records
            .len(),
        1
    );
}

#[tokio::test]
async fn a_kind_without_the_trash_set_has_no_module_trash() {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    let mut kind = KindData::new("Profile", &PROFILE, "title");
    kind.module = Some("people".to_owned());
    kind.sets = vec![fs_format_fsp::WordSet::Records];
    let h = ObjectHost::new(store, vec![kind]).unwrap();
    let mine = me(1);
    let g = mine.write().unwrap();
    let made = h
        .create("Profile", &given(&[("title", "x")]), &g, T0)
        .await
        .unwrap();
    let r = h
        .module_write_trash(
            "Profile",
            made.id,
            &ModuleKey::new("people"),
            made.revision,
            &g,
            T0 + 1,
        )
        .await;
    assert_eq!(r.unwrap_err().code(), "word-not-offered");
}

//! The activity kinds (the thirteen AS2 names): a word table filled by a step, the log pointing at it, and the store's own steps.

mod common;

use common::{actor, count, id, store};
use fs_core_objects_store::envelope::insert;
use fs_core_objects_store::log::{Kind, log};
use fs_core_objects_store::own::steps;
use fs_core_objects_store::tables_kind::ACTIVITY_KINDS;

const T0: i64 = 1_794_823_200_000;
const ORPHANS: &str = "SELECT name FROM sqlite_schema WHERE type='index' AND sql IS NULL \
    AND name NOT LIKE 'sqlite_autoindex_' || tbl_name || '_%'";

const AS2: [Kind; 5] = [Kind::Add, Kind::Remove, Kind::Join, Kind::Leave, Kind::Move];

#[test]
fn the_kind_words_are_the_thirteen_as2_names_and_round_trip() {
    assert_eq!(ACTIVITY_KINDS.len(), 13);
    for (w, k) in ["Add", "Remove", "Join", "Leave", "Move"].iter().zip(AS2) {
        assert_eq!(k.word(), *w);
        assert_eq!(Kind::from_word(w).unwrap(), k);
    }
    for w in ACTIVITY_KINDS {
        assert_eq!(Kind::from_word(w).unwrap().word(), w);
    }
    assert!(Kind::from_word("Like").is_err());
}

#[tokio::test]
async fn every_kind_is_written_and_read_back_and_the_word_table_is_filled() {
    let s = store(&[]).await;
    let c = s.begin().await.unwrap();
    let o = id(T0);
    insert(&c, o, "Note", "n", &actor(), T0).await.unwrap();
    for (i, k) in AS2.into_iter().enumerate() {
        log(&c, o, k, &actor(), T0 + i64::try_from(i).unwrap(), &[])
            .await
            .unwrap();
    }
    c.finish(Ok(())).await.unwrap();
    assert_eq!(count(&s, "fs_word").await, 13);
    let r = s.read().await;
    let rows = r
        .query("SELECT kind FROM activity ORDER BY id", Vec::new())
        .await
        .unwrap();
    let got: Vec<String> = rows
        .iter()
        .map(|x| fs_core_objects_store::codec::get_text(x, 0).unwrap())
        .collect();
    assert_eq!(got, ["Add", "Remove", "Join", "Leave", "Move"]);
}

#[tokio::test]
async fn a_word_that_is_none_is_refused_by_the_foreign_key() {
    let s = store(&[]).await;
    let c = s.begin().await.unwrap();
    insert(&c, id(T0), "Note", "n", &actor(), T0).await.unwrap();
    let bad = c
        .run(
            "INSERT INTO activity (id,kind,object,actor_id,actor_kind,at,synced,redacted,explained,kind_set) \
             VALUES ('a','Like','x','urn:uuid:01927f00-0000-7000-8000-0000000000a1','person',1,0,0,1,'activity_kind')",
        )
        .await;
    assert!(bad.is_err());
}

#[tokio::test]
async fn every_autoindex_belongs_to_its_table() {
    let s = store(&[]).await;
    assert_eq!(
        s.read()
            .await
            .query(ORPHANS, Vec::new())
            .await
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn the_own_domain_has_one_step_for_the_tables_and_two_for_data() {
    let prints: Vec<String> = steps()
        .iter()
        .map(fs_core_objects_store::Step::fingerprint)
        .collect();
    assert_eq!(
        prints.len(),
        3,
        "the tables, the immutable original, the kind words"
    );
    let mut sorted = prints.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 3, "no two steps are the same");
}

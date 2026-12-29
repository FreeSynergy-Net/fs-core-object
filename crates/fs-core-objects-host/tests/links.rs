//! A link: a reference field whose target is not checked when it is written. A read shows the target only to an asker who sees a live one;
//! an absent and an unseen target are ONE state with ONE word, byte-equal, and a link never shows anything of its target.

mod support;

use fs_core_objects_host::{DANGLING, KindData, ObjectHost};
use fs_core_objects_store::spec::Logical::{Ref, Text};
use fs_core_objects_store::{Col, Domain, Step, Store, Table};
use support::{As, me};

const T0: i64 = 1_794_823_200_000;

const NOTE: Table = Table {
    name: "links_note",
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
const LINK: Table = Table {
    name: "links_link",
    cols: &[
        Col::req("id", Ref),
        Col::req("object", Ref),
        Col::req("title", Text),
        Col::opt("target", Ref),
    ],
    constraints: &[
        "PRIMARY KEY (id)",
        "FOREIGN KEY (object) REFERENCES objects(id) ON DELETE CASCADE",
    ],
    indexes: &[],
};
const DOMAIN: Domain = Domain::new(
    "links",
    "links",
    &[NOTE, LINK],
    &[Step::Create(&[NOTE, LINK])],
);

async fn host() -> ObjectHost {
    let store = Store::open(":memory:", 0).await.unwrap();
    store.register_domain(&DOMAIN, 0).await.unwrap();
    ObjectHost::new(
        store,
        vec![
            KindData::new("Note", &NOTE, "title"),
            KindData::new("Link", &LINK, "title").link("target", "Note"),
        ],
    )
    .unwrap()
}

fn fields(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

async fn target_of(h: &ObjectHost, who: u8, id: fs_core_value::ObjectId) -> String {
    let row = h.get("Link", id, &me(who)).await.unwrap();
    row.values
        .iter()
        .find(|(name, _)| name == "target")
        .map(|(_, v)| v.clone())
        .unwrap()
}

#[tokio::test]
async fn l1_a_link_to_nothing_is_written_and_says_dangling() {
    let h = host().await;
    let gone = fs_core_objects_store::new_id(T0).unwrap().to_string();
    let made = h
        .create_as("Link", &fields(&[("title", "l"), ("target", &gone)]), 1, T0)
        .await
        .unwrap();
    assert_eq!(target_of(&h, 1, made.id).await, DANGLING);
}

#[tokio::test]
async fn l2_a_target_the_asker_sees_is_resolved_and_a_trashed_one_is_dangling_until_restored() {
    let h = host().await;
    let note = h
        .create_as("Note", &fields(&[("title", "n")]), 1, T0)
        .await
        .unwrap();
    let id_text = note.id.to_string();
    let link = h
        .create_as(
            "Link",
            &fields(&[("title", "l"), ("target", &id_text)]),
            1,
            T0,
        )
        .await
        .unwrap();
    assert_eq!(target_of(&h, 1, link.id).await, id_text);
    let v = me(1);
    let grant = v.write().unwrap();
    h.delete("Note", note.id, note.revision, &grant, T0)
        .await
        .unwrap();
    assert_eq!(target_of(&h, 1, link.id).await, DANGLING);
    h.restore("Note", note.id, &grant, T0).await.unwrap();
    assert_eq!(target_of(&h, 1, link.id).await, id_text);
}

#[tokio::test]
async fn l3_an_absent_and_an_unseen_target_answer_byte_equal() {
    let h = host().await;
    // person 1 owns a note; person 2 links to it (unseen) and to an id that never existed (absent)
    let note = h
        .create_as("Note", &fields(&[("title", "secret")]), 1, T0)
        .await
        .unwrap();
    let absent = fs_core_objects_store::new_id(T0).unwrap().to_string();
    let unseen = h
        .create_as(
            "Link",
            &fields(&[("title", "same"), ("target", &note.id.to_string())]),
            2,
            T0,
        )
        .await
        .unwrap();
    let nothing = h
        .create_as(
            "Link",
            &fields(&[("title", "same"), ("target", &absent)]),
            2,
            T0,
        )
        .await
        .unwrap();
    let a = h.get("Link", unseen.id, &me(2)).await.unwrap();
    let b = h.get("Link", nothing.id, &me(2)).await.unwrap();
    assert_eq!(a.values, b.values);
    assert_eq!(target_of(&h, 2, unseen.id).await, DANGLING);
}

#[tokio::test]
async fn l4_a_list_shows_the_same_words_and_a_malformed_id_is_still_refused() {
    let h = host().await;
    let absent = fs_core_objects_store::new_id(T0).unwrap().to_string();
    h.create_as(
        "Link",
        &fields(&[("title", "l"), ("target", &absent)]),
        1,
        T0,
    )
    .await
    .unwrap();
    let page = h.list_as("Link", 1, None, 10).await.unwrap();
    let shown: Vec<_> = page.records[0]
        .values
        .iter()
        .filter(|(n, _)| n == "target")
        .collect();
    assert_eq!(shown, vec![&("target".to_owned(), DANGLING.to_owned())]);
    let err = h
        .create_as(
            "Link",
            &fields(&[("title", "x"), ("target", "not an id")]),
            1,
            T0,
        )
        .await
        .unwrap_err();
    assert_eq!(err.code(), "reference-unseen");
}

#[tokio::test]
async fn l5_a_hidden_object_never_changes_what_the_asker_counts() {
    let h = host().await;
    for i in 0..3 {
        h.create_as("Note", &fields(&[("title", &format!("mine {i}"))]), 1, T0)
            .await
            .unwrap();
    }
    let before = h.list_as("Note", 1, None, 2).await.unwrap();
    // a page of two never shows a hidden row, and a hidden row added by another person changes nothing the asker sees
    for i in 0..5 {
        h.create_as("Note", &fields(&[("title", &format!("theirs {i}"))]), 2, T0)
            .await
            .unwrap();
    }
    let after = h.list_as("Note", 1, None, 2).await.unwrap();
    assert_eq!(before.records.len(), after.records.len());
    let all = h.list_as("Note", 1, None, 100).await.unwrap();
    assert_eq!(all.records.len(), 3);
    assert!(all.records.iter().all(|r| r.name.starts_with("mine")));
}

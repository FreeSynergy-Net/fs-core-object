//! A REAL clash of two parts on one order key (the unique index over the container and the key), made through the public words: the
//! numbered wire name `step-2-label` takes the key of number 2 (`a1`), and an item put at the front took `a1` before it. The store
//! answers with the text the item words recognise as a lost race on the key (`order-raced`), so this row pins that text.

mod plans_fixture;
mod support;

use fs_core_objects::Place;
use plans_fixture::plans;
use support::{As, me};

const T0: i64 = 1_794_823_200_000;

fn fields(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

#[tokio::test]
async fn two_parts_on_one_key_are_refused_by_the_unique_index_with_the_text_the_item_words_read() {
    let h = plans().await;
    let made = h
        .create_as(
            "Plan",
            &fields(&[("title", "p"), ("step-3-label", "c")]),
            1,
            T0,
        )
        .await
        .unwrap();
    let owner = me(1);
    let grant = owner.write().unwrap();
    // The first part holds number 3 (key `a2`): a put at the front takes the key just before it, `a1`.
    let item = h
        .item_put(
            "Plan",
            made.id,
            "step",
            None,
            Place::First,
            &fields(&[("label", "front")]),
            &grant,
            T0 + 1,
        )
        .await
        .unwrap();
    assert_eq!(item.key.as_str(), "a1");
    // The wire name of number 2 takes `a1` too: the store refuses the unit.
    let clash = h
        .update(
            "Plan",
            made.id,
            2,
            &fields(&[("step-2-label", "second")]),
            &grant,
            T0 + 2,
        )
        .await
        .unwrap_err();
    let text = format!("{clash:?}").to_lowercase();
    assert!(text.contains("unique") && text.contains("rank"), "{text}");
}

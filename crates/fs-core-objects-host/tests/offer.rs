//! The offer resolver: needs and optional items of a component against what a kind offers, derived from its sheet.

mod items_fixture;
mod support;

use fs_core_objects_host::offer::{Aliases, Missing, Resolved, Why, resolve};
use fs_format_fsp::offers_of;
use items_fixture::document;
use std::collections::BTreeSet;
use support::As;

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|i| (*i).to_owned()).collect()
}

/// The aliases the catalog's role registry would give (the test states them as data; the host holds no table).
fn aliases() -> Aliases {
    let word = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    let kinds = |a: &str, list: &[&str]| {
        (
            a.to_owned(),
            list.iter()
                .map(|k| (*k).to_owned())
                .collect::<BTreeSet<_>>(),
        )
    };
    Aliases {
        words: [
            word("page", "list"),
            word("item-put", "item.put"),
            word("item-move", "item.move"),
            word("items-apply", "items_apply"),
        ]
        .into(),
        fields: [
            kinds("number", &["int", "real"]),
            kinds("long-text", &["free-text"]),
        ]
        .into(),
    }
}

fn gone(item: &str, why: Why) -> Missing {
    Missing {
        item: item.to_owned(),
        why,
    }
}

#[test]
fn a_component_with_every_need_and_optional_item_met_is_offered() {
    let offers = offers_of(&document(10));
    let r = resolve(
        &offers,
        &aliases(),
        &list(&["word:page", "word:get", "field:text"]),
        &list(&["word:item-move", "word:item-put"]),
    );
    assert_eq!(r, Resolved::Offered);
}

#[test]
fn only_a_missing_need_makes_a_component_not_offered_for_the_renderer_walk() {
    let offers = offers_of(&document(10));
    let walk = |needs: &[&str], optional: &[&str]| {
        resolve(&offers, &aliases(), &list(needs), &list(optional)).is_offered()
    };
    assert!(walk(&["word:page"], &[]));
    assert!(walk(&["word:page"], &["word:no-such-word"]));
    assert!(!walk(&["word:no-such-word"], &[]));
}

#[test]
fn a_missing_need_is_not_offered_and_is_named_with_its_reason() {
    let offers = offers_of(&document(10));
    let r = resolve(
        &offers,
        &aliases(),
        &list(&[
            "word:page",
            "word:count",
            "role:name",
            "nonsense",
            "field:picture",
        ]),
        &[],
    );
    assert_eq!(
        r,
        Resolved::NotOffered(vec![
            gone("word:count", Why::WordNotOffered),
            gone("role:name", Why::ViewHintMissing),
            gone("nonsense", Why::ItemUnknown),
            gone("field:picture", Why::FieldKindMissing),
        ])
    );
    assert_eq!(Why::ItemUnknown.code(), "item-unknown");
}

#[test]
fn a_missing_optional_item_gives_the_reduced_mode_and_names_it() {
    let offers = offers_of(&document(10));
    let r = resolve(
        &offers,
        &aliases(),
        &list(&["word:page"]),
        &list(&["word:purge", "shape:grouping", "word:item-move"]),
    );
    assert_eq!(
        r,
        Resolved::Reduced(vec![
            gone("word:purge", Why::WordNotOffered),
            gone("shape:grouping", Why::ViewHintMissing),
        ])
    );
}

#[test]
fn a_narrowed_kind_loses_the_word_and_the_registry_names_map_to_the_host_words() {
    let mut offers = offers_of(&document(10));
    assert_eq!(
        resolve(
            &offers,
            &aliases(),
            &list(&["word:item-put", "word:items-apply"]),
            &[]
        ),
        Resolved::Offered
    );
    offers.words.remove("item.put");
    assert_eq!(
        resolve(&offers, &aliases(), &list(&["word:item-put"]), &[]),
        Resolved::NotOffered(vec![gone("word:item-put", Why::WordNotOffered)])
    );
}

#[test]
fn without_an_alias_the_registry_name_stands_for_itself() {
    let offers = offers_of(&document(10));
    // `page` is the host's `list` only when the registry data says so.
    let r = resolve(&offers, &Aliases::default(), &list(&["word:page"]), &[]);
    assert_eq!(
        r,
        Resolved::NotOffered(vec![gone("word:page", Why::WordNotOffered)])
    );
}

#[tokio::test]
async fn a_word_is_offered_only_by_a_set_that_holds_it() {
    use fs_core_objects_host::{KindData, ObjectHost};
    use fs_core_objects_store::Store;
    use fs_format_fsp::WordSet;
    let mut source = document(10);
    source.sets = vec![WordSet::Versions];
    let h = ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap();
    h.register_module("writing", &[source], &[], &[], 0)
        .await
        .unwrap();
    // `versions` alone offers no create, no list and no read of the parts.
    let made = h
        .create_as("Document", &items_fixture::given(&[("title", "d")]), 1, 1)
        .await;
    assert_eq!(made.unwrap_err().code(), "word-not-offered");
    assert_eq!(
        h.list_as("Document", 1, None, 10).await.unwrap_err().code(),
        "word-not-offered"
    );
}

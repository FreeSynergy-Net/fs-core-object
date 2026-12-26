//! The offer resolver: needs and optional items of a component against what a kind offers, derived from its sheet.

mod items_fixture;
mod support;

use fs_core_object_host::offer::{Missing, Resolved, Why, resolve};
use fs_format_fsp::offers_of;
use items_fixture::document;

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|i| (*i).to_owned()).collect()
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
        &list(&["word:page", "word:get", "field:text"]),
        &list(&["word:item-move", "word:item-put"]),
    );
    assert_eq!(r, Resolved::Offered);
}

#[test]
fn a_missing_need_is_not_offered_and_is_named_with_its_reason() {
    let offers = offers_of(&document(10));
    let r = resolve(
        &offers,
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
    assert_eq!(Why::ItemUnknown.code(), "need-unknown");
}

#[test]
fn a_missing_optional_item_gives_the_reduced_mode_and_names_it() {
    let offers = offers_of(&document(10));
    let r = resolve(
        &offers,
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
        resolve(&offers, &list(&["word:item-put", "word:items-apply"]), &[]),
        Resolved::Offered
    );
    offers.words.remove("item.put");
    assert_eq!(
        resolve(&offers, &list(&["word:item-put"]), &[]),
        Resolved::NotOffered(vec![gone("word:item-put", Why::WordNotOffered)])
    );
}

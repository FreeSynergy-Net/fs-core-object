//! One single `MessageFormat` 2 message as `Words` (feature `compile`).

use fs_core_object_text::{Args, TextId, Words};
use fs_core_object_text_icu::{MessageRefused, Mf2Texts};
use fs_object_language_tag::Language;

const FILES: &str = ".input {$n :number} .match $n one {{{$n} Datei}} * {{{$n} Dateien}}";

fn id() -> TextId {
    TextId::new("files.deleted")
}

#[test]
fn one_message_is_filled_with_its_values_and_the_plural_of_its_language() {
    let de = Language::parse("de").unwrap();
    let words = Mf2Texts::message(&de, &id(), FILES).unwrap();
    assert_eq!(
        words.say(&id(), &Args::new().count("n", 1)).text(),
        "1 Datei"
    );
    assert_eq!(
        words.say(&id(), &Args::new().count("n", 2)).text(),
        "2 Dateien"
    );
}

#[test]
fn another_id_is_not_answered_by_a_one_message_texts() {
    let de = Language::parse("de").unwrap();
    let words = Mf2Texts::message(&de, &id(), FILES).unwrap();
    assert!(!words.say(&TextId::new("other.id"), &Args::new()).is_found());
}

#[test]
fn a_blank_or_broken_message_is_refused() {
    let de = Language::parse("de").unwrap();
    assert!(matches!(
        Mf2Texts::message(&de, &id(), "  "),
        Err(MessageRefused)
    ));
    let broken = FILES.replace("{{{$n} Datei}}", "{{{$n} Datei");
    assert!(matches!(
        Mf2Texts::message(&de, &id(), &broken),
        Err(MessageRefused)
    ));
}

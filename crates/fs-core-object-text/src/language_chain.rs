//! The language tag of the texts: English as the last stage, the chain from the long tag to the language, and the tag out of the
//! environment (`LANG`). The tag itself is `Language` of `fs-object-language-tag`: the ONE BCP 47 parse.
//!
//! Pattern: none (plain functions over the value `Language`).

use fs_object_language_tag::Language;

/// English, the last stage of every chain.
///
/// # Panics
/// Never: `en` is a well-formed tag.
#[must_use]
pub fn english() -> Language {
    Language::parse("en").expect("`en` is a well-formed language tag")
}

/// The tag and its shorter forms, longest first: `zh-Hans-CN`, `zh-Hans`, `zh`. The extensions (`-u-`, `-t-`, `-x-` and every other
/// singleton with what follows) are not part of a language and are cut first, so `de-u-co-phonebk` gives `de`, never a half
/// extension. English is not added; the caller ends every chain with it. A shorter form that is no tag by itself is left out.
#[must_use]
pub fn chain(language: &Language) -> Vec<Language> {
    let parts: Vec<&str> = language
        .as_str()
        .split('-')
        .take_while(|part| part.len() != 1)
        .collect();
    (1..=parts.len())
        .rev()
        .filter_map(|n| Language::parse(&parts[..n].join("-")).ok())
        .collect()
}

/// From the value of `LANG`, `LC_ALL` and the like (`de_DE.UTF-8@euro`): the code set and modifier are dropped, `_` becomes `-`.
/// `None` for an empty value, `C`, `POSIX` (no language) or anything that is no tag.
#[must_use]
pub fn from_posix(value: &str) -> Option<Language> {
    let value = value.trim();
    let base = value.split(['.', '@']).next().unwrap_or_default();
    if base.is_empty() || base == "C" || base == "POSIX" {
        return None;
    }
    Language::parse(&base.replace('_', "-")).ok()
}

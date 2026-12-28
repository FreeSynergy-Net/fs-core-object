//! Pattern: none (test). The level row: the words crates never depend on the text objects crates (`fs-core-object-text`, `fs-core-object-text-icu`):
//! the text objects sit ABOVE the words, never below them.

use std::fs;
use std::path::Path;

#[test]
fn the_words_crates_do_not_depend_on_the_text_objects_crates() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for name in ["fs-core-object-text", "fs-format-mf2"] {
        let manifest = fs::read_to_string(crates.join(name).join("Cargo.toml")).unwrap();
        for line in manifest.lines() {
            let key = line.split('=').next().unwrap_or_default().trim();
            assert!(
                key != "fs-core-object-text" && key != "fs-core-object-text-icu",
                "{name} must not depend on {key}"
            );
        }
    }
}

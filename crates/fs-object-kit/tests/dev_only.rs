//! The kit holds a fixed signing key and is test use only: no crate of this workspace lists it as a normal or build dependency.

use std::fs;
use std::path::Path;

#[test]
fn no_crate_lists_the_kit_outside_its_dev_dependencies() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for entry in fs::read_dir(&crates).unwrap() {
        let manifest = entry.unwrap().path().join("Cargo.toml");
        let Ok(text) = fs::read_to_string(&manifest) else {
            continue;
        };
        let mut in_normal_dependencies = false;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_normal_dependencies = (line.ends_with("dependencies]")
                    && !line.contains("dev-dependencies"))
                    || line.contains("build-dependencies");
            } else if in_normal_dependencies && line.starts_with("fs-object-kit") {
                panic!(
                    "{} lists the kit outside dev-dependencies",
                    manifest.display()
                );
            }
        }
    }
}

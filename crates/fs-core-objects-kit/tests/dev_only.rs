//! The kit holds a fixed, published test key and is test use only: no crate of this workspace lists it as a normal or build dependency,
//! in the inline form, in the table form (`[dependencies.fs-core-objects-kit]`) or in `[workspace.dependencies]`.

use std::fs;
use std::path::Path;

/// Whether the header line opens a section that is NOT a dev-dependencies section but may list the kit.
fn is_normal_section(header: &str) -> bool {
    let dev = header.contains("dev-dependencies");
    !dev && (header.contains("dependencies]") || header.contains("dependencies."))
}

fn offences(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut in_normal = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            // The table form names the kit in the header itself.
            if is_normal_section(line) && line.contains("fs-core-objects-kit") {
                found.push(line.to_owned());
            }
            in_normal = is_normal_section(line);
        } else if in_normal && line.starts_with("fs-core-objects-kit") {
            found.push(line.to_owned());
        }
    }
    found
}

#[test]
fn no_crate_lists_the_kit_outside_its_dev_dependencies() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut manifests = vec![root.join("Cargo.toml")];
    for entry in fs::read_dir(root.join("crates")).unwrap() {
        manifests.push(entry.unwrap().path().join("Cargo.toml"));
    }
    for manifest in manifests {
        let Ok(text) = fs::read_to_string(&manifest) else {
            continue;
        };
        let found = offences(&text);
        assert!(
            found.is_empty(),
            "{} lists the kit outside dev-dependencies: {found:?}",
            manifest.display()
        );
    }
}

#[test]
fn the_check_sees_the_three_forms() {
    assert_eq!(
        offences("[dependencies]\nfs-core-objects-kit = \"1\"\n").len(),
        1
    );
    assert_eq!(
        offences("[dependencies.fs-core-objects-kit]\nversion = \"1\"\n").len(),
        1
    );
    assert_eq!(
        offences("[workspace.dependencies]\nfs-core-objects-kit = \"1\"\n").len(),
        1
    );
    assert_eq!(
        offences("[build-dependencies]\nfs-core-objects-kit = \"1\"\n").len(),
        1
    );
    assert_eq!(
        offences("[dev-dependencies]\nfs-core-objects-kit = \"1\"\n").len(),
        0
    );
    assert_eq!(
        offences("[dev-dependencies.fs-core-objects-kit]\nversion = \"1\"\n").len(),
        0
    );
}

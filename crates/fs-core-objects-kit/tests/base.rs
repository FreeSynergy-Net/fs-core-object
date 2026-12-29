//! A sheet that references a kind of a base sheet registers only when the base is registered first (`Rig::open_with`).

use std::path::{Path, PathBuf};

use fs_core_objects_kit::{Rig, RigFault};

const T0: i64 = 1_794_823_200_000;

fn folder(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(name)
}

#[tokio::test]
async fn a_reference_to_a_base_kind_registers_with_the_base_and_is_refused_without_it() {
    let sheet = folder("notes_by_place");
    let base = folder("base_places");
    let alone = Rig::open(&sheet, 1_000_000, T0).await.err();
    assert!(matches!(alone, Some(RigFault::Host(code)) if code == "reference-target-unknown"));
    let with = Rig::open_with(&sheet, &[base.as_path()], 1_000_000, T0).await;
    assert!(with.is_ok());
}

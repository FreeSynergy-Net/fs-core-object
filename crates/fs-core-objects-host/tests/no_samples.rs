//! A normal build has no sample start: the feature `samples` is off, so nothing writes a record without a door grant.

#![cfg(not(feature = "samples"))]

#[test]
fn a_build_without_the_feature_has_no_sample_start() {
    const { assert!(!fs_core_objects_host::HAS_SAMPLES) };
}

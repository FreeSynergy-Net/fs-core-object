//! The module key at compile time (trybuild): no literal, no constructor, no clone, no default. Every compile-fail row keeps its
//! `.stderr`; a toolchain bump regenerates them (`TRYBUILD=overwrite`) and reviews them in the same head.

#[test]
fn the_module_key_cannot_be_made_or_copied_outside_the_host() {
    let rows = trybuild::TestCases::new();
    rows.compile_fail("tests/ui/module_key_literal.rs");
    rows.compile_fail("tests/ui/module_key_new.rs");
    rows.compile_fail("tests/ui/module_key_clone.rs");
    rows.compile_fail("tests/ui/module_key_default.rs");
}

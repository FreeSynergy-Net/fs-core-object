//! The name format of a tree: what a name may be and what makes two names one.

use fs_object::{NAME_MAX_BYTES, NameFormat, NameRefusal};

#[test]
fn the_portable_key_folds_case_and_the_linux_key_does_not() {
    assert_eq!(
        NameFormat::Portable.compare_key("Readme"),
        NameFormat::Portable.compare_key("README")
    );
    assert_ne!(
        NameFormat::Linux.compare_key("Readme"),
        NameFormat::Linux.compare_key("README")
    );
}

#[test]
fn no_format_takes_a_separator_a_nul_a_dot_name_or_an_empty_name() {
    for f in [NameFormat::Portable, NameFormat::Linux] {
        assert_eq!(f.check(""), Err(NameRefusal::Reserved));
        assert_eq!(f.check("."), Err(NameRefusal::Reserved));
        assert_eq!(f.check(".."), Err(NameRefusal::Reserved));
        assert_eq!(f.check("a/b"), Err(NameRefusal::Character));
        assert_eq!(f.check("a\0b"), Err(NameRefusal::Character));
        assert_eq!(
            f.check(&"x".repeat(NAME_MAX_BYTES + 1)),
            Err(NameRefusal::TooLong)
        );
        assert_eq!(f.check(&"x".repeat(NAME_MAX_BYTES)), Ok(()));
    }
}

#[test]
fn only_the_portable_format_refuses_windows_names() {
    for name in ["a:b", "what?", "dot.", "space ", "pipe|"] {
        assert_eq!(
            NameFormat::Portable.check(name),
            Err(NameRefusal::NotPortable),
            "{name}"
        );
        assert_eq!(NameFormat::Linux.check(name), Ok(()), "{name}");
    }
}

#[test]
fn a_format_is_stored_as_its_word_and_read_back() {
    for f in [NameFormat::Portable, NameFormat::Linux] {
        assert_eq!(NameFormat::from_word(f.word()), Some(f));
    }
    assert_eq!(NameFormat::from_word("Portable"), None);
}

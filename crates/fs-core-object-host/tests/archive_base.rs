//! The base kinds `Archive` and `ArchiveEntry`: a package kind that extends them takes the name and the source; its entries are members of its own
//! archive kind, ordered, with a name that is unique within one archive.

mod extends_fixture;
mod support;

use extends_fixture::{given, kind};
use fs_core_object_host::{KindData, ObjectHost};
use fs_format_fsp::{CompareKey, FieldData, FieldType, Member};
use fs_object_kit::{ArchiveFault, check_archive_package};
use fs_objects::Store;
use support::me;

const T0: i64 = 1_794_823_200_000;

async fn host() -> ObjectHost {
    ObjectHost::new(
        Store::open(":memory:", 0).await.unwrap(),
        Vec::<KindData>::new(),
    )
    .unwrap()
}

fn entry_kind() -> fs_format_fsp::KindSource {
    let mut entry = kind("ZipEntry", &["ArchiveEntry"], &[]);
    entry.title = "name".into();
    entry
        .fields
        .push(FieldData::required("archive", FieldType::Ref));
    entry.refs.push(("archive".into(), "ZipArchive".into()));
    entry.read_only.push("archive".into());
    entry.member = Some(Member {
        of: "ZipArchive".into(),
        parent: "archive".into(),
        name_role: "name".into(),
        order_role: None,
        format_role: None,
        compare_key: CompareKey::Exact,
        unique_in_parent: vec!["name".into()],
        name_space: None,
    });
    entry
}

fn archive_kind() -> fs_format_fsp::KindSource {
    let mut archive = kind("ZipArchive", &["Archive"], &[]);
    archive.title = "name".into();
    archive
}

#[tokio::test]
async fn a_package_archive_takes_the_name_and_the_source_of_the_base() {
    let h = host().await;
    h.register_module("zip", &[archive_kind()], &[], &[], T0)
        .await
        .expect("the package kind extends the base archive");
    let owner = me(1);
    let grant = owner.write().unwrap();
    let made = h
        .create(
            "ZipArchive",
            &given(&[("name", "photos"), ("source", "holiday folder")]),
            &grant,
            T0 + 1,
        )
        .await
        .expect("an archive with a source name");
    let row = h.get("ZipArchive", made.id, &owner).await.unwrap();
    let shown: Vec<String> = row.values.iter().map(|(n, v)| format!("{n}={v}")).collect();
    assert!(
        shown.contains(&"source=holiday folder".to_owned()),
        "{shown:?}"
    );
}

#[tokio::test]
async fn the_base_has_no_method_field_and_no_words_of_its_own() {
    let h = host().await;
    h.register_module("zip", &[archive_kind()], &[], &[], T0)
        .await
        .unwrap();
    let owner = me(1);
    let grant = owner.write().unwrap();
    let refused = h
        .create(
            "ZipArchive",
            &given(&[("name", "a"), ("method", "deflate")]),
            &grant,
            T0 + 1,
        )
        .await;
    assert!(
        refused.is_err(),
        "a method belongs to the package, not to the base"
    );
}

#[tokio::test]
async fn a_package_entry_is_a_member_of_its_archive_with_a_name_unique_in_it() {
    let h = host().await;
    h.register_module("zip", &[archive_kind(), entry_kind()], &[], &[], T0)
        .await
        .expect("the entry kind extends the base entry and is a member of the package archive");
}

#[test]
fn the_kit_row_passes_a_package_sheet_and_names_the_drift_of_a_repeated_key() {
    assert_eq!(
        check_archive_package(&[archive_kind(), entry_kind()]),
        Ok(())
    );
    assert_eq!(
        check_archive_package(&[entry_kind()]),
        Err(ArchiveFault::NoArchive)
    );
    assert_eq!(
        check_archive_package(&[archive_kind()]),
        Err(ArchiveFault::NoEntry)
    );
    let mut other = entry_kind();
    other.member.as_mut().unwrap().of = "Elsewhere".into();
    assert_eq!(
        check_archive_package(&[archive_kind(), other]),
        Err(ArchiveFault::EntryOfNoArchive("ZipEntry".into()))
    );
    let mut loose = entry_kind();
    loose.member = None;
    assert_eq!(
        check_archive_package(&[archive_kind(), loose]),
        Err(ArchiveFault::EntryNotMember("ZipEntry".into()))
    );
}

#[test]
fn the_kit_row_names_a_parent_field_a_name_that_is_not_unique_and_a_compare_key_that_is_not_exact()
{
    let mut open_parent = entry_kind();
    open_parent.read_only.clear();
    assert_eq!(
        check_archive_package(&[archive_kind(), open_parent]),
        Err(ArchiveFault::ParentField("ZipEntry".into()))
    );
    let mut wrong_target = entry_kind();
    wrong_target.refs = vec![("archive".into(), "Elsewhere".into())];
    assert_eq!(
        check_archive_package(&[archive_kind(), wrong_target]),
        Err(ArchiveFault::ParentField("ZipEntry".into()))
    );
    let mut optional_parent = entry_kind();
    optional_parent.fields.retain(|f| f.name != "archive");
    optional_parent
        .fields
        .push(FieldData::optional("archive", FieldType::Ref));
    assert_eq!(
        check_archive_package(&[archive_kind(), optional_parent]),
        Err(ArchiveFault::ParentField("ZipEntry".into()))
    );
    let mut repeated = entry_kind();
    repeated.member.as_mut().unwrap().unique_in_parent.clear();
    assert_eq!(
        check_archive_package(&[archive_kind(), repeated]),
        Err(ArchiveFault::NameNotUnique("ZipEntry".into()))
    );
    let mut folded = entry_kind();
    folded.member.as_mut().unwrap().compare_key = CompareKey::Case;
    assert_eq!(
        check_archive_package(&[archive_kind(), folded]),
        Err(ArchiveFault::CompareKey("ZipEntry".into()))
    );
}

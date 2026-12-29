//! The disk store: bytes under their digest, atomic publish, one file for equal bytes, nothing left staged, nothing outside the private root.
#![cfg(unix)]

use std::io::{Read, Seek, SeekFrom, Write};

use fs_core_objects_content_disk::{DiskContent, OpenRefusal};
use fs_core_objects_host::{ContentFault, ContentStore};
use fs_core_value::{DIGEST_LEN, Digest};
use sha2::{Digest as _, Sha256};

/// A private root (a temporary folder is made private to its maker), below the target folder of cargo, never in the system temp folder.
fn root() -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix("disk-")
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .unwrap();
    // a folder made below a group-inherited parent may carry the group bit: the OS part wants exactly 0700 (no mode code in this crate)
    let status = std::process::Command::new("chmod")
        .args(["0700"])
        .arg(dir.path())
        .status()
        .unwrap();
    assert!(status.success());
    dir
}

fn open(dir: &tempfile::TempDir) -> DiskContent {
    DiskContent::open(dir.path(), fs_os_unix_peer::this_node()).unwrap()
}

fn sha(bytes: &[u8]) -> Digest {
    let found: [u8; DIGEST_LEN] = Sha256::digest(bytes).into();
    Digest::from_bytes(found)
}

fn put(store: &DiskContent, bytes: &[u8]) -> Digest {
    let digest = sha(bytes);
    let mut writer = store.begin().unwrap();
    writer.write(bytes).unwrap();
    writer.finish(&digest).unwrap();
    digest
}

fn staged(store: &DiskContent) -> usize {
    std::fs::read_dir(store.root().join("stage"))
        .unwrap()
        .count()
}

fn blob_file(store: &DiskContent, digest: &Digest) -> std::path::PathBuf {
    let hex = digest.to_string();
    store
        .root()
        .join("blobs")
        .join(&hex[0..2])
        .join(&hex[2..4])
        .join(&hex)
}

#[test]
fn d1_bytes_are_read_back_whole_and_the_handle_can_rewind() {
    let dir = root();
    let store = open(&dir);
    let digest = put(&store, b"hello content");
    let mut handle = store.open(&digest).unwrap();
    let mut first = Vec::new();
    handle.read_to_end(&mut first).unwrap();
    handle.seek(SeekFrom::Start(0)).unwrap();
    let mut second = Vec::new();
    handle.read_to_end(&mut second).unwrap();
    assert_eq!(first, b"hello content");
    assert_eq!(second, first);
}

#[test]
fn d2_equal_bytes_are_one_file_and_nothing_stays_staged() {
    let dir = root();
    let store = open(&dir);
    let a = put(&store, b"same bytes");
    let b = put(&store, b"same bytes");
    assert_eq!(a, b);
    assert_eq!(staged(&store), 0);
    assert!(blob_file(&store, &a).is_file());
}

#[test]
fn d3_an_abort_and_a_dropped_writer_leave_nothing() {
    let dir = root();
    let store = open(&dir);
    let mut writer = store.begin().unwrap();
    writer.write(b"half").unwrap();
    writer.abort();
    let mut dropped = store.begin().unwrap();
    dropped.write(b"half").unwrap();
    drop(dropped);
    assert_eq!(staged(&store), 0);
    assert_eq!(
        std::fs::read_dir(store.root().join("blobs"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn d4_a_missing_digest_is_missing_and_delete_is_quiet_about_it() {
    let dir = root();
    let store = open(&dir);
    let digest = sha(b"never stored");
    assert!(matches!(store.open(&digest), Err(ContentFault::Missing)));
    store.delete(&digest).unwrap();
    let kept = put(&store, b"kept for a moment");
    store.delete(&kept).unwrap();
    assert!(matches!(store.open(&kept), Err(ContentFault::Missing)));
}

#[test]
fn d5_opening_clears_what_an_earlier_run_left_staged() {
    let dir = root();
    std::fs::create_dir_all(dir.path().join("stage")).unwrap();
    std::fs::File::create(dir.path().join("stage").join("1-1"))
        .unwrap()
        .write_all(b"left over")
        .unwrap();
    let store = open(&dir);
    assert_eq!(staged(&store), 0);
}

#[test]
fn d6_a_root_that_is_no_private_folder_is_refused() {
    let dir = root();
    let file = dir.path().join("plain-file");
    std::fs::File::create(&file).unwrap();
    assert!(matches!(
        DiskContent::open(&file, fs_os_unix_peer::this_node()),
        Err(OpenRefusal::Root(_))
    ));
    let gone = dir.path().join("not-made");
    assert!(matches!(
        DiskContent::open(&gone, fs_os_unix_peer::this_node()),
        Err(OpenRefusal::Root(_))
    ));
}

#[test]
fn d7_a_damaged_blob_is_repaired_by_the_next_store_and_only_a_regular_file_is_opened() {
    let dir = root();
    let store = open(&dir);
    let digest = put(&store, b"the good bytes");
    std::fs::write(blob_file(&store, &digest), b"damaged!").unwrap();
    // the same bytes again replace the damaged blob
    put(&store, b"the good bytes");
    let mut found = Vec::new();
    store
        .open(&digest)
        .unwrap()
        .read_to_end(&mut found)
        .unwrap();
    assert_eq!(found, b"the good bytes");
    // a folder where a blob should be is never opened
    let other = sha(b"planted");
    let planted = blob_file(&store, &other);
    std::fs::create_dir_all(&planted).unwrap();
    assert!(matches!(store.open(&other), Err(ContentFault::Failed)));
}

#[test]
fn d8_a_private_root_below_a_folder_others_can_write_is_refused() {
    // the way to the root is judged too: a folder on the way that others can write could be used to swap the root after the check
    let outer = tempfile::Builder::new()
        .prefix("disk-way-")
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .unwrap();
    let root = outer.path().join("root");
    std::fs::create_dir(&root).unwrap();
    for (mode, path) in [("0700", &root), ("0777", &outer.path().to_path_buf())] {
        let status = std::process::Command::new("chmod")
            .arg(mode)
            .arg(path)
            .status()
            .unwrap();
        assert!(status.success());
    }
    assert!(matches!(
        DiskContent::open(&root, fs_os_unix_peer::this_node()),
        Err(OpenRefusal::Root(_))
    ));
}

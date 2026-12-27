//! The disk store: bytes under their digest, atomic publish, one file for equal bytes, nothing left staged, nothing outside the root.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

use fs_core_object_content_disk::DiskContent;
use fs_core_object_host::{ContentFault, ContentStore};
use fs_core_value::{DIGEST_LEN, Digest};
use sha2::{Digest as _, Sha256};

fn root(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&path);
    path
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

#[test]
fn d1_bytes_are_read_back_whole_and_the_handle_can_rewind() {
    let store = DiskContent::open(root("d1")).unwrap();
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
    let store = DiskContent::open(root("d2")).unwrap();
    let a = put(&store, b"same bytes");
    let b = put(&store, b"same bytes");
    assert_eq!(a, b);
    assert_eq!(staged(&store), 0);
    let hex = a.to_string();
    let path = store
        .root()
        .join("blobs")
        .join(&hex[0..2])
        .join(&hex[2..4])
        .join(&hex);
    assert!(path.is_file());
}

#[test]
fn d3_an_abort_and_a_dropped_writer_leave_nothing() {
    let store = DiskContent::open(root("d3")).unwrap();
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
    let store = DiskContent::open(root("d4")).unwrap();
    let digest = sha(b"never stored");
    assert!(matches!(store.open(&digest), Err(ContentFault::Missing)));
    store.delete(&digest).unwrap();
    let kept = put(&store, b"kept for a moment");
    store.delete(&kept).unwrap();
    assert!(matches!(store.open(&kept), Err(ContentFault::Missing)));
}

#[test]
fn d5_opening_clears_what_an_earlier_run_left_staged() {
    let path = root("d5");
    std::fs::create_dir_all(path.join("stage")).unwrap();
    std::fs::File::create(path.join("stage").join("1-1"))
        .unwrap()
        .write_all(b"left over")
        .unwrap();
    let store = DiskContent::open(&path).unwrap();
    assert_eq!(staged(&store), 0);
}

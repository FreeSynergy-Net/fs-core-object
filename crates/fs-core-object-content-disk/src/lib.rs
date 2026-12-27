//! The content-addressed disk store of the object host: an adapter of the host's `ContentStore` port.
//!
//! Layout: `<root>/blobs/<hh>/<hh>/<digest hex>` (the first two byte pairs of the digest as folders) and `<root>/stage/` for the writes in
//! flight. A path is made ONLY from a digest (64 lower-case hex characters), never from a name a person wrote, so no name can leave the root.
//! A write streams into `stage`, is synced, and is renamed into place when the host seals it under the digest it measured; an abort or a
//! drop removes what was staged. The same bytes twice are one file. The host re-verifies the digest on every read, so this store never has
//! to be trusted for the bytes it hands back.
//!
//! Pattern: Adapter (the host's port over the file system); atomic publish by rename.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use fs_core_object_host::{ContentFault, ContentRead, ContentStore, ContentWriter};
use fs_core_value::Digest;

/// The store: one root folder, owned by the process that serves the host.
pub struct DiskContent {
    root: PathBuf,
    counter: AtomicU64,
}

impl DiskContent {
    /// Opens the store under `root`: makes `blobs` and `stage`, and clears what an earlier run left in `stage`.
    ///
    /// # Errors
    /// The folders cannot be made.
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        fs::create_dir_all(root.join("blobs"))?;
        let stage = root.join("stage");
        if stage.exists() {
            fs::remove_dir_all(&stage)?;
        }
        fs::create_dir_all(&stage)?;
        Ok(Self {
            root,
            counter: AtomicU64::new(0),
        })
    }

    fn stage_path(&self) -> PathBuf {
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        self.root
            .join("stage")
            .join(format!("{}-{n}", std::process::id()))
    }
}

struct Staged {
    root: PathBuf,
    path: PathBuf,
    file: Option<File>,
}

impl ContentWriter for Staged {
    fn write(&mut self, chunk: &[u8]) -> Result<(), ContentFault> {
        let file = self.file.as_mut().ok_or(ContentFault::Failed)?;
        file.write_all(chunk).map_err(|_| ContentFault::Failed)
    }

    fn finish(mut self: Box<Self>, digest: &Digest) -> Result<(), ContentFault> {
        let target = blob_path(&self.root, digest).ok_or(ContentFault::Failed)?;
        let file = self.file.take().ok_or(ContentFault::Failed)?;
        file.sync_all().map_err(|_| ContentFault::Failed)?;
        drop(file);
        if target.exists() {
            // the same bytes are held already: keep them as they are
            return Ok(());
        }
        let parent = target.parent().ok_or(ContentFault::Failed)?;
        fs::create_dir_all(parent).map_err(|_| ContentFault::Failed)?;
        fs::rename(&self.path, &target).map_err(|_| ContentFault::Failed)?;
        // the staged file is gone (renamed); `Drop` finds nothing to remove
        Ok(())
    }

    fn abort(self: Box<Self>) {}
}

impl Drop for Staged {
    fn drop(&mut self) {
        self.file.take();
        let _ = fs::remove_file(&self.path);
    }
}

impl ContentStore for DiskContent {
    fn begin(&self) -> Result<Box<dyn ContentWriter>, ContentFault> {
        let path = self.stage_path();
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| ContentFault::Failed)?;
        Ok(Box::new(Staged {
            root: self.root.clone(),
            path,
            file: Some(file),
        }))
    }

    fn open(&self, digest: &Digest) -> Result<Box<dyn ContentRead>, ContentFault> {
        let path = blob_path(&self.root, digest).ok_or(ContentFault::Missing)?;
        match File::open(path) {
            Ok(file) => Ok(Box::new(file)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Err(ContentFault::Missing),
            Err(_) => Err(ContentFault::Failed),
        }
    }

    fn delete(&self, digest: &Digest) -> Result<(), ContentFault> {
        let Some(path) = blob_path(&self.root, digest) else {
            return Ok(());
        };
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(ContentFault::Failed),
        }
    }
}

/// The path of the content under `digest` below `root`, or `None` when the digest does not spell as 64 lower-case hex characters (nothing
/// else is ever turned into a path).
fn blob_path(root: &Path, digest: &Digest) -> Option<PathBuf> {
    let hex = digest.to_string();
    let plain = hex.len() == 64
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    plain.then(|| {
        root.join("blobs")
            .join(&hex[0..2])
            .join(&hex[2..4])
            .join(&hex)
    })
}

/// The folder the store works in (for the person who runs it).
impl DiskContent {
    /// The root folder.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }
}

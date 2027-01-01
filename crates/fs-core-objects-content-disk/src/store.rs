//! The disk store: the root, the staged writer and the port implementation (see the crate documentation).
//!
//! Pattern: Adapter (the host's port over the file system).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use fs_core_objects_host::{ContentFault, ContentRead, ContentStore, ContentWriter};
use fs_core_os::{FolderOwner, OsNode, PathFloor, PathTarget, PrivateFolder, Refusal};
use fs_core_value::Digest;

/// Why a root could not be opened.
#[derive(Debug)]
pub enum OpenRefusal {
    /// The OS part refused the root (not private, not ours, a link, or the family has no such part): the stable code of the reason.
    Root(&'static str),
    /// The folders below the root could not be made.
    Io(io::ErrorKind),
}

/// The store: one private root folder, owned by the process that serves the host.
pub struct DiskContent {
    root: PathBuf,
    counter: AtomicU64,
    // the judged handle of the root, kept open for as long as the store lives
    _private: PrivateFolder,
}

impl DiskContent {
    /// Opens the store under `root`: the OS part must judge it private, then `blobs` and `stage` are made, and what an earlier run left in
    /// `stage` is cleared.
    ///
    /// # Errors
    /// [`OpenRefusal::Root`] when the root is not a private folder of this person; [`OpenRefusal::Io`] when the folders cannot be made.
    pub fn open(root: impl Into<PathBuf>, node: &dyn OsNode) -> Result<Self, OpenRefusal> {
        let root = root.into();
        let private = node
            .private_folder()
            .open_private(&root, &FolderOwner::ThisUser)
            .map_err(|refusal: Refusal| OpenRefusal::Root(refusal.code()))?;
        // the root itself is private; the WAY to it is judged too (no link, nobody else can write a folder on the way), so no ancestor can
        // be used to swap the root after the check: every later operation names the root by its path
        node.trusted_path()
            .judge(&root, &PathFloor::Person, PathTarget::Folder)
            .map_err(|refusal: Refusal| OpenRefusal::Root(refusal.code()))?;
        let io = |error: io::Error| OpenRefusal::Io(error.kind());
        fs::create_dir_all(root.join("blobs")).map_err(io)?;
        let stage = root.join("stage");
        if stage.exists() {
            fs::remove_dir_all(&stage).map_err(io)?;
        }
        fs::create_dir_all(&stage).map_err(io)?;
        sync_folder(&root).map_err(io)?;
        Ok(Self {
            root,
            counter: AtomicU64::new(0),
            _private: private,
        })
    }

    /// The root folder.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn stage_path(&self) -> PathBuf {
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        self.root
            .join("stage")
            .join(format!("{}-{n}", std::process::id()))
    }
}

/// Makes the entries of `folder` durable. On unix a folder that cannot be opened or synced is an error (the entry is not durable then);
/// a family without folder handles has nothing to sync.
#[cfg(unix)]
fn sync_folder(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)] // the same signature as the unix function, which can fail
fn sync_folder(_folder: &Path) -> io::Result<()> {
    Ok(())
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
        let parent = target.parent().ok_or(ContentFault::Failed)?;
        let made = !parent.exists();
        fs::create_dir_all(parent).map_err(|_| ContentFault::Failed)?;
        // A rename over an existing blob replaces it (a damaged one is repaired). Where a family refuses to rename onto an existing file,
        // the bytes are held already: the staged copy is dropped.
        if fs::rename(&self.path, &target).is_err() && !target.is_file() {
            return Err(ContentFault::Failed);
        }
        sync_folder(parent).map_err(|_| ContentFault::Failed)?;
        if made {
            // a new `hh` folder: its own parent must hold the entry too
            if let Some(up) = parent.parent() {
                sync_folder(up).map_err(|_| ContentFault::Failed)?;
                if let Some(top) = up.parent() {
                    sync_folder(top).map_err(|_| ContentFault::Failed)?;
                }
            }
        }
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
        // judged WITHOUT following a link: only a regular file is ever opened (opening a pipe would hang the host's re-verify)
        match fs::symlink_metadata(&path) {
            Ok(found) if found.is_file() => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(ContentFault::Missing);
            }
            Ok(_) | Err(_) => return Err(ContentFault::Failed),
        }
        let file = File::open(&path).map_err(|_| ContentFault::Failed)?;
        // the opened handle is judged again: what was opened is a regular file
        let opened = file.metadata().map_err(|_| ContentFault::Failed)?;
        if opened.is_file() {
            Ok(Box::new(file))
        } else {
            Err(ContentFault::Failed)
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

//! The content-addressed disk store of the object host: an adapter of the host's `ContentStore` port.
//!
//! Layout: `<root>/blobs/<hh>/<hh>/<digest hex>` (the first two byte pairs of the digest as folders) and `<root>/stage/` for the writes in
//! flight. A path is made ONLY from a digest (64 lower-case hex characters), never from a name a person wrote, so no name can leave the root.
//!
//! The ROOT must be a private folder of the process that serves the host: [`DiskContent::open`] asks the OS part (`PrivateFolderPart`) to open
//! it without following a link and to judge owner and mode (0700) on the handle, and refuses anything else. Everything below the root is then
//! out of any other user's reach whatever the umask makes of the files, and this crate holds no permission code of its own (the family code
//! lives in the OS crate).
//!
//! A write streams into `stage`, is synced, and is renamed into place when the host seals it under the digest it measured (a rename over an
//! existing blob replaces it, so a damaged blob is repaired by the next store of the same bytes); the folder that holds the new entry is
//! synced before the seal returns. An abort or a drop removes what was staged. The host re-verifies the digest on every read, so this store
//! never has to be trusted for the bytes it hands back; a blob is opened only when it is a regular file (never a link, a pipe or a device).
//!
//! One process per root: `open` clears `stage`, which would break the write of a second process.
//!
//! Pattern: Adapter (the host's port over the file system); atomic publish by rename.

mod store;

pub use store::{DiskContent, OpenRefusal};

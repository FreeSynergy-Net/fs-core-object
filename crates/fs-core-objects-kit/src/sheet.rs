//! A module's sheet from a folder, and the rig that runs it: a host with the sheet's kinds registered and an in-memory content store.
//!
//! Pattern: Rig (assembles a host from a sheet for the rows of a module).

use std::path::Path;
use std::sync::Arc;

use fs_core_objects_host::{KindData, ModuleKey, ObjectHost, Refusal};
use fs_core_objects_store::Store;
use fs_core_value::CheckedName;
use fs_format_fsp::{ModuleSheet, PolicyRule};

use crate::memory::{HeadFinder, Memory, MemoryStore};

/// Why a sheet did not load or register.
#[derive(Debug)]
pub enum RigFault {
    /// `commands.toml` could not be read from the folder.
    Unreadable(String),
    /// The sheet is not a valid module sheet (the text of the reader's fault).
    Sheet(String),
    /// The host refused the kinds.
    Host(String),
}

/// Reads and checks `commands.toml` of the module folder `dir`.
///
/// # Errors
/// [`RigFault::Unreadable`] or [`RigFault::Sheet`].
pub fn load_sheet(dir: &Path) -> Result<ModuleSheet, RigFault> {
    let path = dir.join("commands.toml");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| RigFault::Unreadable(format!("{}: {e}", path.display())))?;
    fs_format_fsp::parse_module(&text).map_err(|e| RigFault::Sheet(e.to_string()))
}

/// The word policy `absent` of the sheet as the host takes it: (kind, function), the sheet key of a policy turned into the kind it names.
fn absent_of(sheet: &ModuleSheet) -> Vec<(&str, &str)> {
    sheet
        .policies
        .iter()
        .filter_map(|p| match &p.rule {
            // A key that names no kind is passed on as it is: the host answers `absent-unknown`, nothing is ignored.
            PolicyRule::Absent { word, .. } => Some((
                sheet
                    .kinds
                    .iter()
                    .find(|k| k.key == p.kind)
                    .map_or(p.kind.as_str(), |k| k.kind.as_str()),
                word.as_str(),
            )),
            PolicyRule::Word { .. } => None,
        })
        .collect()
}

/// A host that runs one module sheet: the kinds are registered, the content goes to `memory`.
pub struct Rig {
    /// The host, with the sheet's kinds.
    pub host: ObjectHost,
    /// The content store behind it.
    pub memory: Arc<Memory>,
    /// The key of the registered module (its own seat).
    pub key: ModuleKey,
    /// The sheet that was loaded.
    pub sheet: ModuleSheet,
}

impl Rig {
    /// Loads the sheet of the folder `dir`, builds an empty in-memory host with a content ceiling of `ceiling` bytes and registers the
    /// kinds of the sheet as its module at time `now`.
    ///
    /// # Errors
    /// [`RigFault`] for a sheet that does not load, a store that does not open, or kinds the host refuses.
    pub async fn open(dir: &Path, ceiling: u64, now: i64) -> Result<Self, RigFault> {
        Self::open_with(dir, &[], ceiling, now).await
    }

    /// Like [`Rig::open`], but registers the sheets of the `bases` folders first, in the order given (each folder holds its own
    /// `commands.toml`), so a kind of the module may reference a kind a base sheet holds (for example the actor kinds). A base is
    /// registered as a module of its own, exactly as the real host does it; nothing is ignored.
    ///
    /// # Errors
    /// [`RigFault`] as [`Rig::open`], for a base folder as well.
    pub async fn open_with(
        dir: &Path,
        bases: &[&Path],
        ceiling: u64,
        now: i64,
    ) -> Result<Self, RigFault> {
        Self::open_at(dir, bases, ":memory:", ceiling, now).await
    }

    /// Like [`Rig::open_with`], but the store is the file `store_path` (created when missing), so a second start with the same path
    /// reads back what the first one wrote. For a local test program only.
    ///
    /// # Errors
    /// [`RigFault`] as [`Rig::open`], and when the file cannot be opened.
    pub async fn open_at(
        dir: &Path,
        bases: &[&Path],
        store_path: &str,
        ceiling: u64,
        now: i64,
    ) -> Result<Self, RigFault> {
        let sheet = load_sheet(dir)?;
        let base_sheets = bases
            .iter()
            .map(|b| load_sheet(b))
            .collect::<Result<Vec<_>, _>>()?;
        let memory = Arc::new(Memory::default());
        let store = Store::open(store_path, 0)
            .await
            .map_err(|e| RigFault::Host(format!("{e:?}")))?;
        let host = ObjectHost::new(store, Vec::<KindData>::new())
            .map_err(|e: Refusal| RigFault::Host(e.code().to_owned()))?
            .with_content(
                Arc::new(MemoryStore(Arc::clone(&memory))),
                Arc::new(HeadFinder),
                ceiling,
            );
        for base in &base_sheets {
            host.register_module(
                base.module.as_str(),
                &base.kinds,
                &[],
                &absent_of(base),
                now,
            )
            .await
            .map_err(|e| RigFault::Host(e.code().to_owned()))?;
        }
        let key = host
            .register_module(
                sheet.module.as_str(),
                &sheet.kinds,
                &[],
                &absent_of(&sheet),
                now,
            )
            .await
            .map_err(|e| RigFault::Host(e.code().to_owned()))?;
        Ok(Self {
            host,
            memory,
            key,
            sheet,
        })
    }
}

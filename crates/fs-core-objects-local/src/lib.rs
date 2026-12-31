//! TEST ONLY (never landed, never published): the object host of ONE module sheet on a FILE, so a program started twice sees what the
//! first start saved. Plain async `list`, `get`, `create`, `update`, `delete`; the caller is one fixed local person of the rig's test door.
//!
//! This is the first step of the first local people window (a build by `.fs/ci-patch.toml`, no install). It is NOT the real door:
//! the stamp key is the rig's fixed test key, so nothing here may ever run on a server.
//!
//! Pattern: Facade (one small API over the host and the rig; no logic of its own beyond naming the two create ways).

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use fs_core_objects_host::{Created, RecordRow, Refusal};
use fs_core_objects_kit::{Rig, RigFault, me};
use fs_core_value::ObjectId;
use fs_door_client::Verified;

/// One record as the window shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The id as text (a UUID).
    pub id: String,
    /// The name the host shows.
    pub name: String,
    /// The revision to hand back on `update` and `delete`.
    pub revision: u64,
    /// The fields in column order.
    pub values: Vec<(String, String)>,
}

impl From<RecordRow> for Row {
    fn from(r: RecordRow) -> Self {
        Self {
            id: r.id.to_string(),
            name: r.name,
            revision: r.revision,
            values: r.values,
        }
    }
}

/// The host of one sheet on a file, called as local person `n`.
pub struct Local {
    rig: Rig,
    caller: Verified,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn say(e: &Refusal) -> String {
    e.code().to_owned()
}

/// Reads an id written as a UUID.
fn parse_id(text: &str) -> Result<ObjectId, String> {
    let hex: String = text.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return Err("id-malformed".to_owned());
    }
    let mut bytes = [0_u8; 16];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| "id-malformed".to_owned())?;
    }
    ObjectId::from_bytes(bytes).map_err(|_| "id-malformed".to_owned())
}

fn pairs(given: &[(&str, &str)]) -> Vec<(String, String)> {
    given
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

impl Local {
    /// Opens the folder `sheet_dir` (its `commands.toml`), registers its kinds on the store file `store_file` (created when missing,
    /// read back when it exists) and calls as local person `person` (1..=9).
    ///
    /// # Errors
    /// The fault of the rig as text.
    pub async fn open(sheet_dir: &Path, store_file: &str, person: u8) -> Result<Self, String> {
        let rig = Rig::open_at(sheet_dir, &[], store_file, 64 * 1024 * 1024, now())
            .await
            .map_err(|e: RigFault| format!("{e:?}"))?;
        Ok(Self {
            rig,
            caller: me(person),
        })
    }

    /// Every record of `kind` the person sees, page by page, in name order.
    ///
    /// # Errors
    /// The refusal code.
    pub async fn list(&self, kind: &str) -> Result<Vec<Row>, String> {
        let mut rows = Vec::new();
        let mut after = None;
        loop {
            let page = self
                .rig
                .host
                .list(kind, &self.caller, after.as_ref(), 200)
                .await
                .map_err(|e| say(&e))?;
            rows.extend(page.records.into_iter().map(Row::from));
            match page.next {
                Some(next) => after = Some(next),
                None => return Ok(rows),
            }
        }
    }

    /// One record.
    ///
    /// # Errors
    /// The refusal code (`record-unseen` for a record the person may not see).
    pub async fn get(&self, kind: &str, id: &str) -> Result<Row, String> {
        self.rig
            .host
            .get(kind, parse_id(id)?, &self.caller)
            .await
            .map(Row::from)
            .map_err(|e| say(&e))
    }

    /// `me.create`: the anchor of the person (kind `Person`, human) and the profile that describes it, with the fields `given`.
    /// A second call refuses with `one-per-owner-taken`.
    ///
    /// # Errors
    /// The refusal code.
    pub async fn create_me(&self, given: &[(&str, &str)]) -> Result<Row, String> {
        let grant = self.caller.write().map_err(|e| format!("{e:?}"))?;
        let anchor = self
            .rig
            .host
            .module_write_create(
                "Person",
                &self.rig.key,
                &pairs(&[("actor-kind", "human")]),
                &grant,
                now(),
            )
            .await
            .map_err(|e| say(&e))?;
        let mut fields = pairs(given);
        fields.push(("describes".to_owned(), anchor.id.to_string()));
        fields.push(("actor-kind".to_owned(), "human".to_owned()));
        let made = self
            .rig
            .host
            .module_write_create("ContactProfile", &self.rig.key, &fields, &grant, now())
            .await
            .map_err(|e| say(&e))?;
        self.get("ContactProfile", &made.id.to_string()).await
    }

    /// A contact: a profile that describes nobody (the host's generic create).
    ///
    /// # Errors
    /// The refusal code.
    pub async fn create_contact(&self, given: &[(&str, &str)]) -> Result<Row, String> {
        let grant = self.caller.write().map_err(|e| format!("{e:?}"))?;
        let made: Created = self
            .rig
            .host
            .create("ContactProfile", &pairs(given), &grant, now())
            .await
            .map_err(|e| say(&e))?;
        self.get("ContactProfile", &made.id.to_string()).await
    }

    /// Changes fields of a record under the revision the caller saw (`changed` when it moved meanwhile).
    ///
    /// # Errors
    /// The refusal code.
    pub async fn update(&self, kind: &str, id: &str, revision: u64, given: &[(&str, &str)]) -> Result<Row, String> {
        let grant = self.caller.write().map_err(|e| format!("{e:?}"))?;
        let done = self
            .rig
            .host
            .update(kind, parse_id(id)?, revision, &pairs(given), &grant, now())
            .await
            .map_err(|e| say(&e))?;
        self.get(kind, &done.id.to_string()).await
    }

    /// Moves a record to the trash (it leaves every list): the module's own trash word, because the sheet makes the generic `delete`
    /// absent (the module's `person.delete` is the one way).
    ///
    /// # Errors
    /// The refusal code.
    pub async fn delete(&self, kind: &str, id: &str, revision: u64) -> Result<(), String> {
        let grant = self.caller.write().map_err(|e| format!("{e:?}"))?;
        self.rig
            .host
            .module_write_trash(kind, parse_id(id)?, &self.rig.key, revision, &grant, now())
            .await
            .map(|_| ())
            .map_err(|e| say(&e))
    }
}

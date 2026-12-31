//! TEST ONLY (never landed, never published): the object host of ONE module sheet on a FILE, so a program started twice sees what the
//! first start saved. Plain async `list`, `get`, `create`, `update`, `delete`; the caller is one fixed local person of the rig's test door.
//!
//! This is the first step of the first local people window (a build by `.fs/ci-patch.toml`, no install). It is NOT the real door:
//! the stamp key is the rig's fixed test key, so nothing here may ever run on a server.
//!
//! Pattern: Facade (one small API over the host and the rig; no logic of its own beyond naming the two create ways).

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use fs_core_objects::{PageLimit, Place};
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
    /// The fields the sheet marks `multiple` (a part of the record, for example `emails`): the name and the values in order.
    pub lists: Vec<(String, Vec<String>)>,
}

impl From<RecordRow> for Row {
    fn from(r: RecordRow) -> Self {
        Self {
            id: r.id.to_string(),
            name: r.name,
            revision: r.revision,
            values: r.values,
            lists: Vec::new(),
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
            for record in page.records {
                let mut row = Row::from(record);
                row.lists = self.lists_of(kind, &row.id).await?;
                rows.push(row);
            }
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
        let mut row: Row = self
            .rig
            .host
            .get(kind, parse_id(id)?, &self.caller)
            .await
            .map(Row::from)
            .map_err(|e| say(&e))?;
        row.lists = self.lists_of(kind, id).await?;
        Ok(row)
    }

    /// The names of the parts (the `multiple` fields) of `kind`.
    pub fn parts_of(&self, kind: &str) -> Vec<String> {
        self.rig
            .sheet
            .kinds
            .iter()
            .find(|k| k.kind == kind)
            .map(|k| k.parts.iter().map(|p| p.name.clone()).collect())
            .unwrap_or_default()
    }

    /// The values of every part of the record, in order.
    async fn lists_of(&self, kind: &str, id: &str) -> Result<Vec<(String, Vec<String>)>, String> {
        let container = parse_id(id)?;
        let mut lists = Vec::new();
        for part in self.parts_of(kind) {
            let items = self.items_of(kind, container, &part).await?;
            lists.push((
                part,
                items
                    .into_iter()
                    .filter_map(|i| i.values.into_iter().next().map(|(_, v)| v))
                    .collect(),
            ));
        }
        Ok(lists)
    }

    async fn items_of(
        &self,
        kind: &str,
        container: ObjectId,
        part: &str,
    ) -> Result<Vec<fs_core_objects_host::Item>, String> {
        let limit = PageLimit::cut(200, 200).map_err(|e| format!("{e:?}"))?;
        let mut all = Vec::new();
        let mut after = None;
        loop {
            let page = self
                .rig
                .host
                .items(kind, container, part, &self.caller, after.as_ref(), limit)
                .await
                .map_err(|e| say(&e))?;
            all.extend(page.items);
            match page.next {
                Some(next) => after = Some(next),
                None => return Ok(all),
            }
        }
    }

    /// Replaces the values of the part `part` (a `multiple` field) of a record by `values`, in order.
    ///
    /// # Errors
    /// The refusal code (`part-unknown`, `part-full`, `value-invalid`, ...).
    pub async fn set_list(&self, kind: &str, id: &str, part: &str, values: &[&str]) -> Result<(), String> {
        let container = parse_id(id)?;
        let grant = self.caller.write().map_err(|e| format!("{e:?}"))?;
        for old in self.items_of(kind, container, part).await? {
            self.rig
                .host
                .item_remove(kind, container, part, (old.id, old.etag.as_str()), &grant, now())
                .await
                .map_err(|e| say(&e))?;
        }
        let column = self
            .rig
            .sheet
            .kinds
            .iter()
            .find(|k| k.kind == kind)
            .and_then(|k| k.parts.iter().find(|p| p.name == part))
            .and_then(|p| p.fields.first())
            .map(|f| f.name.clone())
            .ok_or_else(|| "part-unknown".to_owned())?;
        for value in values {
            self.rig
                .host
                .item_put(
                    kind,
                    container,
                    part,
                    None,
                    Place::Last,
                    &[(column.clone(), (*value).to_owned())],
                    &grant,
                    now(),
                )
                .await
                .map_err(|e| say(&e))?;
        }
        Ok(())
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

    /// The module's own update (the words that write the `word_written` columns, for example `actor.kind.change`: `actor-kind` and
    /// `actor-kind-reason`): the person's own hand, under the revision the caller saw.
    ///
    /// # Errors
    /// The refusal code (`field-read-only` for a column the module does not write, `changed` for a stale revision).
    pub async fn module_update(&self, kind: &str, id: &str, revision: u64, given: &[(&str, &str)]) -> Result<Row, String> {
        let grant = self.caller.write().map_err(|e| format!("{e:?}"))?;
        let done = self
            .rig
            .host
            .module_write_update(kind, parse_id(id)?, &self.rig.key, revision, &pairs(given), &grant, now())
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

    /// Fills an EMPTY store with the sample people of `text` (the `samples.toml` of the people module: `[[profile]]` tables; the first one
    /// is the person of this installation, made with `create_me`, the others are contacts). A store that already holds a profile is left as
    /// it is. Names of the sheet in camelCase are read as they are; only the fields of the profile kind are used (ids are ignored).
    ///
    /// # Errors
    /// The refusal code, or `samples-unreadable`.
    pub async fn seed_samples(&self, text: &str) -> Result<usize, String> {
        if !self.list("ContactProfile").await?.is_empty() {
            return Ok(0);
        }
        let doc: toml::Table = text.parse().map_err(|_| "samples-unreadable".to_owned())?;
        let profiles = doc
            .get("profile")
            .and_then(toml::Value::as_array)
            .ok_or_else(|| "samples-unreadable".to_owned())?;
        let lists = self.parts_of("ContactProfile");
        let mut made = 0;
        for (n, profile) in profiles.iter().filter_map(toml::Value::as_table).enumerate() {
            let mut fields: Vec<(String, String)> = Vec::new();
            let mut parts: Vec<(String, Vec<String>)> = Vec::new();
            for (key, value) in profile {
                let kebab = kebab(key);
                if lists.contains(&kebab) {
                    let items = value
                        .as_array()
                        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                        .unwrap_or_default();
                    parts.push((kebab, items));
                } else if (kebab == "name" || kebab == "notes")
                    && let Some(text) = value.as_str()
                {
                    fields.push((kebab, text.to_owned()));
                }
            }
            let given: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let row = if n == 0 {
                self.create_me(&given).await?
            } else {
                self.create_contact(&given).await?
            };
            for (part, values) in &parts {
                let refs: Vec<&str> = values.iter().map(String::as_str).collect();
                self.set_list("ContactProfile", &row.id, part, &refs).await?;
            }
            made += 1;
        }
        Ok(made)
    }
}

/// `actorKind` -> `actor-kind`.
fn kebab(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 2);
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

//! TEST ONLY (never landed, never published): the two ports of the compositor over the file-backed local people store, so the first people
//! window shows saved people and saves what the person changes.
//!
//! - [`LocalLink`] is a `ModuleLink`: it admits the one module of the store for every window and answers a form as pages of
//!   `[[record]]` TOML (`id` as `urn:uuid:<uuid>`, then every field of the record by the name the sheet gives it). The form names the KIND:
//!   the last path segment of the form reference after `#` or `/` (`Person`, `ContactProfile`), default `ContactProfile`.
//! - [`LocalSink`] is an `ActionSink`: the command word `people.add` creates a contact from the parameters, `people.save` changes the record
//!   the press was aimed at (the parameters are the fields to change), `people.delete` moves it to the trash. Any other word is refused.
//!
//! The ports are sync, the store is async: each call runs on a runtime of its own on a helper thread, so a caller inside a runtime is safe.
//!
//! Pattern: Adapter (the two ports over one facade).

use std::fmt::Write as _;
use std::sync::Arc;

use fs_core_compositor::windows::{
    ActionAnswer, ActionParam, ActionRequest, ActionSink, Actor, ParamValue,
};
use fs_core_compositor_contract::{EngineCode, EngineRefusal, refuse as refuse_engine};
use fs_core_compositor_sources::{
    Admitted, Caller, FormData, Limits, ModuleLink, ModuleName, ModuleRead, Need, SourcesCode,
    SourcesRefusal, WindowId, refuse,
};
use fs_core_objects_local::{Local, Row};
use fs_core_value::{PersonRef, Reference};

/// The kind a form without a kind name shows.
const DEFAULT_KIND: &str = "ContactProfile";

/// Runs `future` to its end on a runtime of its own, on a helper thread (safe inside and outside a runtime).
fn block<F, T>(future: F) -> T
where
    F: std::future::Future<Output = T> + Send,
    T: Send,
{
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("a runtime")
                    .block_on(future)
            })
            .join()
            .expect("the helper thread")
    })
}

/// Escapes a text for a TOML basic string.
fn toml_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// One page of `[[record]]` TOML for `rows`.
fn page_of(rows: &[Row]) -> Vec<u8> {
    let mut out = String::new();
    for row in rows {
        out.push_str("[[record]]\n");
        let _ = writeln!(out, "id = {}", toml_text(&format!("urn:uuid:{}", row.id)));
        let _ = writeln!(out, "name = {}", toml_text(&row.name));
        for (field, value) in &row.values {
            if field == "name" || field == "id" {
                continue;
            }
            // a field name that is not a bare TOML key is quoted
            let bare = !field.is_empty()
                && field
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            let key = if bare { field.clone() } else { toml_text(field) };
            let _ = writeln!(out, "{key} = {}", toml_text(value));
        }
        for (part, values) in &row.lists {
            // the page reader of the compositor takes text, a whole number, a flag or a picture table per field: a list is ONE text
            let _ = writeln!(out, "{part} = {}", toml_text(&values.join(", ")));
        }
        out.push('\n');
    }
    out.into_bytes()
}

/// The kind a form reference names: the text after the last `#` or `/`.
fn kind_of(form: &Reference) -> &str {
    let text = form.as_str();
    let tail = text.rsplit(['#', '/']).next().unwrap_or("");
    if tail == "Person" || tail == "ContactProfile" {
        tail
    } else {
        DEFAULT_KIND
    }
}

/// The id of a record reference (`urn:uuid:<uuid>`) as the store writes it.
fn id_of(record: &Reference) -> &str {
    record
        .as_str()
        .strip_prefix("urn:uuid:")
        .unwrap_or_else(|| record.as_str())
}

/// The `ModuleLink` of the store.
#[derive(Clone)]
pub struct LocalLink {
    local: Arc<Local>,
    module: ModuleName,
    level: u32,
}

impl LocalLink {
    /// A link that admits `module` (the name the description's contract names, for example `people`) at `level`.
    ///
    /// # Errors
    /// The refusal when `module` is not a module name.
    pub fn new(local: Arc<Local>, module: &str, level: u32) -> Result<Self, SourcesRefusal> {
        Ok(Self {
            local,
            module: ModuleName::parse(module)?,
            level,
        })
    }
}

impl ModuleLink for LocalLink {
    fn admitted(&self, _window: &WindowId, _caller: &Caller) -> Vec<Admitted> {
        vec![Admitted {
            module: self.module.clone(),
            need: Need::at_least(self.level),
        }]
    }

    fn connect(
        &self,
        window: &WindowId,
        caller: &Caller,
        module: &ModuleName,
        _limits: &Limits,
    ) -> Result<Box<dyn ModuleRead>, SourcesRefusal> {
        if module != &self.module {
            return Err(refuse(SourcesCode::NotAdmitted).with_text("module", module.as_str()));
        }
        Ok(Box::new(LocalRead {
            local: Arc::clone(&self.local),
            window: *window,
            caller: caller.clone(),
            level: self.level,
        }))
    }
}

struct LocalRead {
    local: Arc<Local>,
    window: WindowId,
    caller: Caller,
    level: u32,
}

impl ModuleRead for LocalRead {
    fn window(&self) -> &WindowId {
        &self.window
    }

    fn caller(&self) -> &Caller {
        &self.caller
    }

    fn level(&self) -> u32 {
        self.level
    }

    fn read_bound(&self, forms: &[Reference]) -> Result<Vec<FormData>, SourcesRefusal> {
        let mut answered = Vec::with_capacity(forms.len());
        for form in forms {
            let kind = kind_of(form);
            let rows = block(self.local.list(kind))
                .map_err(|code| refuse(SourcesCode::Unreachable).with_text("module", code))?;
            answered.push(FormData {
                form: form.clone(),
                pages: vec![page_of(&rows)],
            });
        }
        Ok(answered)
    }

    fn beat(&self) -> Result<(), SourcesRefusal> {
        Ok(())
    }
}

/// The `ActionSink` of the store.
#[derive(Clone)]
pub struct LocalSink {
    local: Arc<Local>,
}

impl LocalSink {
    /// A sink over `local`.
    #[must_use]
    pub fn new(local: Arc<Local>) -> Self {
        Self { local }
    }

    fn fields(params: &[ActionParam]) -> Vec<(String, String)> {
        params
            .iter()
            .filter_map(|p| match &p.value {
                ParamValue::Text(text) => Some((p.name.as_str().to_owned(), text.clone())),
                ParamValue::Number(n) => Some((p.name.as_str().to_owned(), n.to_string())),
                ParamValue::Flag(f) => Some((p.name.as_str().to_owned(), f.to_string())),
                _ => None,
            })
            .collect()
    }
}

impl ActionSink for LocalSink {
    fn hand_off(
        &self,
        _subject: &PersonRef,
        _actor: &Actor,
        request: ActionRequest,
    ) -> Result<ActionAnswer, EngineRefusal> {
        let all = Self::fields(&request.params);
        let parts = self.local.parts_of(DEFAULT_KIND);
        let (lists, fields): (Vec<_>, Vec<_>) = all.into_iter().partition(|(k, _)| parts.contains(k));
        let given: Vec<(&str, &str)> = fields
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        // a list parameter is its values separated by a new line, or by a comma when the text has no new line (the text of the form field, "a@x, b@y"; a value that holds a comma itself, like an address, needs the new line form)
        let lists: Vec<(String, Vec<String>)> = lists
            .into_iter()
            .map(|(k, v)| {
                let separators: &[char] = if v.contains('\n') { &['\n'] } else { &['\n', ','] };
                let items = v.split(separators).map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect();
                (k, items)
            })
            .collect();
        let set_lists = |id: String| {
            let lists = lists.clone();
            async move {
                for (part, values) in &lists {
                    let refs: Vec<&str> = values.iter().map(String::as_str).collect();
                    self.local.set_list(DEFAULT_KIND, &id, part, &refs).await?;
                }
                Ok::<(), String>(())
            }
        };
        let refused = |_code: String| refuse_engine(EngineCode::SampleUnroutable);
        match request.word().as_str() {
            "people.add" => block(async {
                let row = self.local.create_contact(&given).await?;
                set_lists(row.id).await
            })
            .map(|()| ActionAnswer::Done)
            .map_err(refused),
            "people.save" | "people.delete" => {
                let Some(record) = &request.record else {
                    return Err(refuse_engine(EngineCode::SampleUnroutable));
                };
                let id = id_of(record).to_owned();
                let delete = request.word().as_str() == "people.delete";
                block(async {
                    let row = self.local.get(DEFAULT_KIND, &id).await?;
                    if delete {
                        self.local.delete(DEFAULT_KIND, &id, row.revision).await
                    } else {
                        if !given.is_empty() {
                            self.local
                                .update(DEFAULT_KIND, &id, row.revision, &given)
                                .await?;
                        }
                        set_lists(id.clone()).await
                    }
                })
                .map(|()| ActionAnswer::Done)
                .map_err(refused)
            }
            _ => Err(refuse_engine(EngineCode::SampleUnroutable)),
        }
    }
}

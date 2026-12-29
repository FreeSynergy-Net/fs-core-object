//! The words `update`, `delete` and `restore`: a record named by `id`, changed under the `expect`ed revision.
//!
//! `id` and `expect` are reserved parameter names; every other parameter of an `update` is a field (same names as `create`, a part row
//! is named `<part>-<n>-<field>` and removed with `<part>-<n>-remove = true`). `delete` and `restore` take no field.
//!
//! Pattern: Adapter - the parameters of a change word become the host call.

use fs_core_command::{Command, Mode};
use fs_core_objects_host::Refusal;
use fs_core_objects_store::codec::parse_id;
use fs_door_client::Verified;

use crate::encode;
use crate::param_text::text;
use crate::serving::{Served, Serving, now_millis};

impl Serving {
    /// The answer of one of the three words from the verified `caller`; a refusal is a stable code.
    pub(crate) fn change(
        &self,
        word: &str,
        caller: &Verified,
        served: &Served,
        command: &Command,
    ) -> Result<Vec<u8>, &'static str> {
        // A text that only SHOWS a command (a link rendered in place) is a `Render`: it never writes.
        if command.mode() != Mode::Act {
            return Err("mode-not-act");
        }
        let grant = caller.write().map_err(|_| "writes-stopped")?;
        self.allowed(caller, served, word)?;
        let (mut id, mut expect, mut fields) = (None, None, Vec::new());
        for (name, value) in command.params() {
            match name.as_str() {
                "id" => id = Some(parse_id(text(value)?).ok_or("id-invalid")?),
                "expect" => {
                    expect = Some(text(value)?.parse::<u64>().map_err(|_| "expect-invalid")?);
                }
                other => {
                    fields.push((other.to_owned(), text(value)?.to_owned()));
                }
            }
        }
        let id = id.ok_or("id-missing")?;
        let now = now_millis().ok_or("clock-unavailable")?;
        let host = &self.host;
        let done = match word {
            "update" => {
                let expect = expect.ok_or("expect-missing")?;
                self.runtime
                    .block_on(host.update(served.kind, id, expect, &fields, &grant, now))
            }
            "delete" if fields.is_empty() => {
                let expect = expect.ok_or("expect-missing")?;
                self.runtime
                    .block_on(host.delete(served.kind, id, expect, &grant, now))
            }
            "restore" if fields.is_empty() && expect.is_none() => self
                .runtime
                .block_on(host.restore(served.kind, id, &grant, now)),
            _ => return Err("field-unknown"),
        };
        encode::created(&done.map_err(|r: Refusal| r.code())?)
    }
}

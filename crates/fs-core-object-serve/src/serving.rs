//! The dispatch: a call of a module word to the host, and the answer back.

use fs_core_command::{Command, Mode, Target, decode};
use fs_core_connector::{Answer, Handler};
use fs_core_door_client::Verified;
use fs_core_object_host::{ObjectHost, Refusal};
use fs_core_value::PersonRef;
use fs_objects::read::{Cursor, MAX_PAGE, Sight};
use tokio::runtime::Handle;

use crate::call::{Call, Grant};
use crate::encode;

/// A module whose words `create` and `list` this host serves, and the kind they work on.
#[derive(Clone, Copy, Debug)]
pub struct Served {
    /// The module (`tasks`).
    pub module: &'static str,
    /// The kind of its records (`Task`).
    pub kind: &'static str,
}

/// The call-level decision "may this caller use this word on this kind at all" (A4 rights 1.2). The door owns it; until the door client
/// carries it, the one who builds the serving layer supplies it. A missing answer is a refusal: nothing is allowed by default.
pub trait Decide: Send + Sync {
    /// `true` only when `actor` may use `word` of `module` on records of `kind`.
    fn may(&self, actor: &fs_core_value::Reference, module: &str, word: &str, kind: &str) -> bool;
}

/// The serving layer: the host, the modules it serves and the runtime it waits on.
///
/// `answer` and the `Handler` impl wait for the store with `Handle::block_on`, which panics on a thread that is itself driven by that
/// runtime. The serve loop of the connector runs on a plain thread per connection, so a call is always on such a thread; never call
/// from inside an async task of the same runtime.
pub struct Serving {
    host: ObjectHost,
    runtime: Handle,
    served: Vec<Served>,
    pub(crate) decide: Box<dyn Decide>,
}

const LIST_DEFAULT: usize = 50;

impl Serving {
    /// A serving layer over `host` for `served` modules; `runtime` runs the store's async calls; `decide` says who may use which word.
    #[must_use]
    pub fn new(
        host: ObjectHost,
        runtime: Handle,
        served: Vec<Served>,
        decide: Box<dyn Decide>,
    ) -> Self {
        Self {
            host,
            runtime,
            served,
            decide,
        }
    }

    /// The answer to the canonical bytes of a command from the verified `caller`. A refusal is a stable code.
    pub(crate) fn answer(&self, caller: &dyn Call, body: &[u8]) -> Answer {
        match self.run(caller, body) {
            Ok(bytes) => Answer::Body(bytes),
            Err(code) => Answer::Refused(code),
        }
    }

    fn run(&self, caller: &dyn Call, body: &[u8]) -> Result<Vec<u8>, &'static str> {
        if Handle::try_current().is_ok() {
            return Err("runtime-busy");
        }
        let command = decode(body).map_err(|_| "command-malformed")?;
        let Target::Word { module, word } = command.target() else {
            return Err("word-unknown");
        };
        let served = self
            .served
            .iter()
            .find(|s| s.module == module.to_string())
            .ok_or("word-unknown")?;
        match word.to_string().as_str() {
            "create" => self.create(caller, served, &command),
            "list" => self.list(caller, served, &command),
            _ => Err("word-unknown"),
        }
    }

    /// The person behind the call, after the three gates: not delegated, a person, allowed to use this word on this kind.
    fn person_allowed(
        &self,
        caller: &dyn Call,
        served: &Served,
        word: &str,
    ) -> Result<PersonRef, &'static str> {
        if caller.delegated() {
            return Err("delegated-not-served");
        }
        let person = caller.person().ok_or("actor-not-a-person")?;
        if !self
            .decide
            .may(caller.actor(), served.module, word, served.kind)
        {
            return Err("word-not-allowed");
        }
        Ok(person)
    }

    fn create(
        &self,
        caller: &dyn Call,
        served: &Served,
        command: &Command,
    ) -> Result<Vec<u8>, &'static str> {
        // A text that only SHOWS a command (a link rendered in place) is a `Render`: it never writes.
        if command.mode() != Mode::Act {
            return Err("mode-not-act");
        }
        let _grant: Grant = caller.write().ok_or("writes-stopped")?;
        let person = self.person_allowed(caller, served, "create")?;
        let fields: Vec<(String, String)> = command
            .params()
            .iter()
            .map(|(name, value)| (name.as_str().to_owned(), value.clone()))
            .collect();
        let now = now_millis().ok_or("clock-unavailable")?;
        let made = self
            .runtime
            .block_on(self.host.create(served.kind, &fields, &person, now))
            .map_err(|r: Refusal| r.code())?;
        encode::created(&made)
    }

    fn list(
        &self,
        caller: &dyn Call,
        served: &Served,
        command: &Command,
    ) -> Result<Vec<u8>, &'static str> {
        let person = self.person_allowed(caller, served, "list")?;
        let mut limit = LIST_DEFAULT;
        let mut after = None;
        for (name, value) in command.params() {
            match name.as_str() {
                "limit" => {
                    limit = value
                        .parse::<usize>()
                        .ok()
                        .filter(|n| (1..=MAX_PAGE).contains(n))
                        .ok_or("limit-invalid")?;
                }
                "after" => {
                    after = Some(Cursor::from_bytes(value.as_bytes()).ok_or("cursor-invalid")?);
                }
                _ => return Err("field-unknown"),
            }
        }
        let shown = self
            .runtime
            .block_on(self.host.list(
                served.kind,
                &Sight::Owners(vec![person]),
                after.as_ref(),
                limit,
            ))
            .map_err(|r: Refusal| r.code())?;
        encode::page_of(served.kind, &shown)
    }
}

impl Handler<Verified> for Serving {
    fn handle(&self, call: &Verified, body: &[u8]) -> Answer {
        self.answer(call, body)
    }
}

/// The time of the write; `None` when the clock cannot say (a write at a made-up time is refused, never stamped with 0).
fn now_millis() -> Option<i64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
}

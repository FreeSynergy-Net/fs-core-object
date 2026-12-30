//! The word `changes`: the change feed of one container, as the `ChangesPage` of the contract.
//!
//! Parameters: `scope` (the container record id, required), `after` (the cursor of the page before), `limit` (1 to the page bound; a bigger
//! one is refused, never cut), and `run` (only the empty text: a filter by run is not served yet and is refused, never ignored). The
//! sight is the caller's, decided inside the host query: an entry of a record the caller may not see is not in the page. A kind of change
//! with no word in `ChangeKind` (a move, an invite, ...) is shown as `update`; the revision numbers wait for the host feed to carry them.
//!
//! A parameter given twice never reaches this word: the command itself refuses it (`DuplicateParam`, answered `command-malformed`).
//!
//! A malformed activity id in the host's page fails the whole page (`answer-unencodable`): closed on purpose, a page is never cut or
//! shown with a hole.
//!
//! Pattern: Adapter - the parameters of the word become the host feed call and its page becomes the contract's shape.

use fs_connection_local_contract::change_capnp::{ChangeKind, changes_page};
use fs_core_command::Command;
use fs_core_objects_host::{FeedCursor, FeedEntry, FeedPage, Refusal};
use fs_core_objects_store::codec::parse_id;
use fs_door_client::Verified;

use crate::param_text::text;
use crate::serving::{Served, Serving};

/// The most entries one page of `changes` holds (the bound of the host feed).
const PAGE_MAX: usize = 200;

impl Serving {
    /// The answer of the word `changes` from the verified `caller`; a refusal is a stable code.
    pub(crate) fn changes(
        &self,
        caller: &Verified,
        served: &Served,
        command: &Command,
    ) -> Result<Vec<u8>, &'static str> {
        self.allowed(caller, served, "changes")?;
        let mut scope = None;
        let mut after = None;
        let mut limit = PAGE_MAX;
        for (name, value) in command.params() {
            match name.as_str() {
                "scope" => scope = Some(parse_id(text(value)?).ok_or("scope-invalid")?),
                "after" => {
                    after = Some(
                        FeedCursor::from_bytes(text(value)?.as_bytes()).ok_or("cursor-invalid")?,
                    );
                }
                "limit" => {
                    limit = text(value)?
                        .parse::<usize>()
                        .ok()
                        .filter(|n| (1..=PAGE_MAX).contains(n))
                        .ok_or("limit-invalid")?;
                }
                "run" if text(value)?.is_empty() => {}
                "run" => return Err("run-unsupported"),
                _ => return Err("field-unknown"),
            }
        }
        let scope = scope.ok_or("scope-missing")?;
        let page = self
            .runtime
            .block_on(self.host.feed(scope, caller, after.as_ref(), limit))
            .map_err(|r: Refusal| r.code())?;
        page_bytes(&page)
    }
}

/// The `ChangesPage` of a feed page: one `ChangeRef` per entry, and the cursor of the next page (empty on the last).
fn page_bytes(page: &FeedPage) -> Result<Vec<u8>, &'static str> {
    let mut message = capnp::message::Builder::new_default();
    {
        let mut root = message.init_root::<changes_page::Builder>();
        let mut items = root
            .reborrow()
            .init_items(u32::try_from(page.entries.len()).unwrap_or(u32::MAX));
        for (i, entry) in (0_u32..).zip(&page.entries) {
            fill(items.reborrow().get(i), entry)?;
        }
        if let Some(next) = &page.next {
            root.init_next().set_opaque(&next.to_bytes());
        }
    }
    let mut out = Vec::new();
    capnp::serialize::write_message(&mut out, &message).map_err(|_| "answer-unencodable")?;
    Ok(out)
}

fn fill(
    mut item: fs_connection_local_contract::change_capnp::change_ref::Builder<'_>,
    entry: &FeedEntry,
) -> Result<(), &'static str> {
    let (hi, lo) = halves(&entry.activity).ok_or("answer-unencodable")?;
    let mut id = item.reborrow().init_activity();
    id.set_hi(hi);
    id.set_lo(lo);
    item.set_object(entry.object.to_string());
    item.set_kind(match entry.kind.as_str() {
        "Create" => ChangeKind::Create,
        "Delete" => ChangeKind::Delete,
        "Undo" => ChangeKind::Undo,
        _ => ChangeKind::Update,
    });
    item.reborrow().init_at().set_unix_millis(entry.at);
    item.init_origin().set_person(&entry.actor);
    Ok(())
}

/// The two 64-bit halves of an id written as 36 characters.
fn halves(id: &str) -> Option<(u64, u64)> {
    let hex: String = id.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    Some((
        u64::from_str_radix(&hex[..16], 16).ok()?,
        u64::from_str_radix(&hex[16..], 16).ok()?,
    ))
}

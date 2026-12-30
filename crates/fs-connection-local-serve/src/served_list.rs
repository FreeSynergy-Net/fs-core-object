//! The word `list` on a kind with no table: the page of the host word that serves it (`person_feed`), shaped as a records page.
//!
//! Parameters: `limit` (1 to the page bound; a bigger one is refused, never cut) and `after` (the cursor of the page before). One entry of
//! the feed is one record: its id is the activity, its values are `at` (milliseconds), `verb` and `ofRecord` (the record it is about). The
//! kind of that record (`ofKind`) waits for the host feed to carry it.
//!
//! Pattern: Adapter - the parameters of the word become the host read call and its page becomes the contract's `Page`.

use fs_connection_local_contract::common_capnp::cursor;
use fs_connection_local_contract::records_capnp::page;
use fs_core_command::Command;
use fs_core_objects_host::{FeedCursor, FeedPage, Refusal};
use fs_door_client::Verified;

use crate::param_text::text;
use crate::serving::{Served, Serving};

/// The most entries one page holds (the bound of the host feed).
const PAGE_MAX: usize = 200;

impl Serving {
    /// The answer of `list` on a table-less kind from the verified `caller`; a refusal is a stable code.
    pub(crate) fn served_list(
        &self,
        caller: &Verified,
        served: &Served,
        command: &Command,
    ) -> Result<Vec<u8>, &'static str> {
        let mut limit = 50;
        let mut after = None;
        let mut seen: Vec<&str> = Vec::new();
        for (name, value) in command.params() {
            if seen.contains(&name.as_str()) {
                return Err("field-repeated");
            }
            seen.push(name.as_str());
            match name.as_str() {
                "limit" => {
                    limit = text(value)?
                        .parse::<usize>()
                        .ok()
                        .filter(|n| (1..=PAGE_MAX).contains(n))
                        .ok_or("limit-invalid")?;
                }
                "after" => {
                    after = Some(
                        FeedCursor::from_bytes(text(value)?.as_bytes()).ok_or("cursor-invalid")?,
                    );
                }
                _ => return Err("field-unknown"),
            }
        }
        let shown = self
            .runtime
            .block_on(self.host.served_read(
                served.module,
                served.kind,
                caller,
                after.as_ref(),
                limit,
            ))
            .map_err(|r: Refusal| r.code())?;
        page_bytes(served.kind, &shown)
    }
}

fn page_bytes(kind: &str, shown: &FeedPage) -> Result<Vec<u8>, &'static str> {
    let mut message = capnp::message::Builder::new_default();
    {
        let mut root = message.init_root::<page::Builder>();
        let mut records = root
            .reborrow()
            .init_records(u32::try_from(shown.entries.len()).unwrap_or(u32::MAX));
        for (i, entry) in (0_u32..).zip(&shown.entries) {
            let mut view = records.reborrow().get(i);
            view.set_id(&entry.activity);
            view.set_revision("1");
            view.set_kind(kind);
            let mut values = view.init_values(3);
            for (j, (path, value)) in (0_u32..).zip([
                ("at", entry.at.to_string()),
                ("verb", entry.kind.to_lowercase()),
                ("ofRecord", entry.object.to_string()),
            ]) {
                let mut item = values.reborrow().get(j);
                item.set_path(path);
                item.set_text(&value);
            }
        }
        root.reborrow()
            .init_count()
            .set_exact(shown.entries.len() as u64);
        if let Some(next) = &shown.next {
            let mut c: cursor::Builder = root.init_next();
            c.set_opaque(&next.to_bytes());
        }
    }
    let mut out = Vec::new();
    capnp::serialize::write_message(&mut out, &message).map_err(|_| "answer-unencodable")?;
    Ok(out)
}

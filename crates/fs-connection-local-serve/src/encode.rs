//! The answers in the shapes of the contract.
//!
//! Pattern: Adapter - the host answers become the shapes of the contract.

use fs_connection_local_contract::common_capnp::cursor;
use fs_connection_local_contract::records_capnp::{page, write_result};
use fs_core_objects_host::{Created, RecordsPage};
use fs_core_value::ObjectId;

fn bytes(
    message: &capnp::message::Builder<capnp::message::HeapAllocator>,
) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::new();
    capnp::serialize::write_message(&mut out, message).map_err(|_| "answer-unencodable")?;
    Ok(out)
}

/// The `WriteResult` of a created record: its id and the change reference (object and the revision after the create; the rest of the
/// reference waits for the origin of the change).
pub(crate) fn created(made: &Created) -> Result<Vec<u8>, &'static str> {
    let mut message = capnp::message::Builder::new_default();
    {
        let mut result = message.init_root::<write_result::Builder>();
        result.set_record(made.id.to_string());
        let mut change = result.init_change();
        change.set_object(made.id.to_string());
        change.set_revision(made.revision.to_string());
    }
    bytes(&message)
}

/// The `Page` of a list: every record with its fields, the count of the shown ones, and the cursor of the next page.
pub(crate) fn page_of(kind: &str, shown: &RecordsPage) -> Result<Vec<u8>, &'static str> {
    let mut message = capnp::message::Builder::new_default();
    {
        let mut root = message.init_root::<page::Builder>();
        let mut records = root
            .reborrow()
            .init_records(u32::try_from(shown.records.len()).unwrap_or(u32::MAX));
        for (i, r) in (0_u32..).zip(&shown.records) {
            let mut view = records.reborrow().get(i);
            view.set_id(id_text(r.id));
            view.set_revision(r.revision.to_string());
            view.set_kind(kind);
            let mut values = view.init_values(u32::try_from(r.values.len()).unwrap_or(u32::MAX));
            for (j, (path, text)) in (0_u32..).zip(&r.values) {
                let mut value = values.reborrow().get(j);
                value.set_path(path);
                value.set_text(text);
            }
        }
        root.reborrow()
            .init_count()
            .set_exact(shown.records.len() as u64);
        if let Some(next) = &shown.next {
            let mut c: cursor::Builder = root.init_next();
            c.set_opaque(&next.to_bytes());
        }
    }
    bytes(&message)
}

fn id_text(id: ObjectId) -> String {
    id.to_string()
}

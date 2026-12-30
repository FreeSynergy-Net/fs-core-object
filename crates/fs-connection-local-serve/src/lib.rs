//! The serving layer of the object host: the words `create` and `list` of a module, over the connector and the door.
//!
//! A call arrives as the door client's `Verified` and the canonical bytes of a command; that is the only way in (`Handler<Verified>`). This layer reads the command, takes the
//! actor from the stamp (never from the body), lets only a person write, hands the word to the [`ObjectHost`] and answers in the
//! shapes of the contract (`WriteResult`, `Page`). A refusal is a stable code for the audit; the caller gets the one equal refusal.
//!
//! The connector's handler is synchronous and the store is async: the layer holds a runtime handle and waits for the host per call.
//! A call runs on its own connection thread, so the wait blocks only that connection.
//!
//! Pattern: Adapter (the wire to the host), Command dispatch by module and word.

#![deny(missing_docs)]
#![warn(clippy::pedantic)]
#![allow(clippy::missing_errors_doc, clippy::must_use_candidate)]

mod changes_word;
mod changing;
mod encode;
mod param_text;
mod served_list;
mod serving;

pub use serving::{Decide, Served, Serving};

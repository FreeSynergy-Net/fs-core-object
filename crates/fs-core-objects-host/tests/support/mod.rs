//! The real door client's `Verified` for the tests of the host, plus two helpers that make and list AS person `n`.

#![allow(dead_code, unused_imports)]

#[path = "../../../fs-connection-local-serve/tests/support/mod.rs"]
mod door;

use fs_core_objects_host::{Created, ObjectHost, RecordsPage, Refusal};
use fs_core_objects_store::read::Cursor;

pub use door::{call, call_as, me, person, run_call, run_call_as};

pub trait As {
    /// `register_module` of a sheet without run logs and without absent functions.
    async fn register_plain(
        &self,
        module: &str,
        kinds: &[fs_format_fsp::KindSource],
        now: i64,
    ) -> Result<fs_core_objects_host::ModuleKey, Refusal>;
    async fn create_as(
        &self,
        kind: &str,
        given: &[(String, String)],
        n: u8,
        now: i64,
    ) -> Result<Created, Refusal>;
    async fn list_as(
        &self,
        kind: &str,
        n: u8,
        after: Option<&Cursor>,
        limit: usize,
    ) -> Result<RecordsPage, Refusal>;
}

impl As for ObjectHost {
    async fn register_plain(
        &self,
        module: &str,
        kinds: &[fs_format_fsp::KindSource],
        now: i64,
    ) -> Result<fs_core_objects_host::ModuleKey, Refusal> {
        self.register_module(module, kinds, &[], &[], now).await
    }

    async fn create_as(
        &self,
        kind: &str,
        given: &[(String, String)],
        n: u8,
        now: i64,
    ) -> Result<Created, Refusal> {
        let verified = me(n);
        let grant = verified.write().unwrap();
        self.create(kind, given, &grant, now).await
    }

    async fn list_as(
        &self,
        kind: &str,
        n: u8,
        after: Option<&Cursor>,
        limit: usize,
    ) -> Result<RecordsPage, Refusal> {
        self.list(kind, &me(n), after, limit).await
    }
}

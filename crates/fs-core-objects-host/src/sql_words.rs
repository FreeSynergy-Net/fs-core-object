//! The words the storage engine refuses as a bare column name. A column name from a sheet is written into SQL as it is, so a sheet that names
//! a column `default` or `on` would fail at registration with a store error that says nothing; the host refuses these names first, with a
//! code of its own (`column-name-invalid`).
//!
//! The list is what the engine (turso 0.8) really refuses: it was found by trying every keyword of the SQLite list as a column, and the test
//! `tests/column_words.rs` repeats that try, so a change of the engine shows up there. Words the engine accepts (`key`, `end`, `match`, `of`,
//! `value`, ...) stay allowed.
//!
//! Pattern: Closed set as data (sorted, searched by binary search).

/// The refused words, sorted.
pub(crate) const REFUSED: &[&str] = &[
    "add",
    "all",
    "alter",
    "and",
    "as",
    "autoincrement",
    "between",
    "case",
    "cast",
    "check",
    "collate",
    "commit",
    "constraint",
    "create",
    "default",
    "deferrable",
    "delete",
    "distinct",
    "drop",
    "else",
    "escape",
    "exists",
    "foreign",
    "from",
    "group",
    "having",
    "in",
    "index",
    "insert",
    "into",
    "is",
    "isnull",
    "join",
    "limit",
    "not",
    "nothing",
    "notnull",
    "null",
    "on",
    "or",
    "order",
    "primary",
    "raise",
    "references",
    "returning",
    "select",
    "set",
    "table",
    "then",
    "to",
    "transaction",
    "unique",
    "update",
    "using",
    "values",
    "when",
    "where",
    "without",
];

/// Whether `name` (a snake-case column name) is a word the engine refuses.
pub(crate) fn refused(name: &str) -> bool {
    REFUSED.binary_search(&name).is_ok()
}

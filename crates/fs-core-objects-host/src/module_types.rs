//! The bounds of what a sheet may ask for. The sheet's own types (`KindSource`, `FieldType`, ...) belong to the format crate
//! `fs-format-fsp`; the host takes those values and reads no sheet.
//!
//! Pattern: Value Object - plain data of the bounds a sheet is held to.

/// The bounds of what a sheet may ask for, as data. Not exhaustive: a new bound is a new field, so a caller starts from `Limits::default()`
/// and sets the fields it changes.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Limits {
    /// How many modules a host may register (each leaks its tables once).
    pub max_modules: usize,
    /// How many tables (kinds and parts) one module may have.
    pub max_tables: usize,
    /// How many fields one table may have.
    pub max_fields: usize,
    /// The longest name, in bytes.
    pub max_name: usize,
    /// How many times an item word retries when a racing writer moved the container's revision between its read and its write.
    pub max_retries: usize,
    /// The most records one principal's machine seats may make of one kind through `module_create` in one hour (a runaway or stolen seat cannot
    /// fill a person's store); the count lives in the host and starts again with it.
    pub max_module_creates_per_hour: usize,
    /// The most rows one `module_create_many` call writes (more is `create-many-too-big`, nothing is written).
    pub max_create_many_rows: usize,
    /// The most rows one principal's machine seats may make of one kind through `module_create_many` in one hour (the diagnostics of runs).
    pub max_create_many_per_hour: usize,
    /// The most bytes of values one `module_create_many` call carries (more is `create-many-too-big`, nothing is written).
    pub max_create_many_bytes: usize,
    /// The most writes one `module_unit` call carries (more, or none, is `unit-too-big`, nothing is written).
    pub max_unit_writes: usize,
    /// The longest order key of a part row, in characters (at most [`fs_core_objects::OrderKey::MAX_LEN`]); a longer key is `rank-too-long`.
    pub max_key_len: usize,
    /// The most items one page of `items` holds, whatever the caller asked for.
    pub max_page: usize,
    /// The most rows one owned part may be declared with (`max` of a part); the sheet format has the same ceiling.
    pub max_part_rows: usize,
    /// The most groups one walk of the nests may meet (the compiled ceiling is 4096); more is `nest-too-wide`.
    pub max_nest_nodes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_modules: 64,
            max_tables: 64,
            max_fields: 64,
            max_name: 48,
            max_retries: 3,
            max_module_creates_per_hour: 600,
            max_create_many_rows: 500,
            max_create_many_bytes: 1_048_576,
            max_create_many_per_hour: 20_000,
            max_unit_writes: 50,
            max_key_len: fs_core_objects::OrderKey::MAX_LEN,
            max_page: 100,
            max_part_rows: fs_format_fsp::MAX_PART_ROWS as usize,
            max_nest_nodes: 4096,
        }
    }
}

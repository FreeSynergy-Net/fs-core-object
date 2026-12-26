//! The data a module's sheet hands to the host: field types, fields, parts, kinds and the bounds of what a sheet may ask for.
//!
//! Pattern: Value Object - plain data of the bounds a sheet is held to.

/// The closed set of field types a sheet may name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldType {
    /// Text.
    Text,
    /// Text that a person wrote.
    FreeText,
    /// A whole number.
    Int,
    /// 0 or 1.
    Bool,
    /// Milliseconds since 1970-01-01T00:00:00Z.
    Utc,
    /// A finite floating-point number.
    Real,
    /// An absolute IRI.
    Iri,
    /// The id of another object.
    Ref,
    /// One of a fixed list of words.
    Enum(Vec<String>),
}

/// One field of a kind or part, as the sheet says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldData {
    /// The field name, lower-case words joined by `-` (or `_`).
    pub name: String,
    /// The type.
    pub field_type: FieldType,
    /// A required field must be given at create.
    pub required: bool,
}

impl FieldData {
    /// A required field.
    #[must_use]
    pub fn required(name: &str, field_type: FieldType) -> Self {
        Self {
            name: name.to_owned(),
            field_type,
            required: true,
        }
    }

    /// An optional field.
    #[must_use]
    pub fn optional(name: &str, field_type: FieldType) -> Self {
        Self {
            name: name.to_owned(),
            field_type,
            required: false,
        }
    }
}

/// An owned part of a kind in a sheet: its fields and how many rows one record may hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartSource {
    /// The part name (kebab).
    pub name: String,
    /// The most rows per record.
    pub max: u32,
    /// The fields of one row (the host adds `id`, `object` and `position`).
    pub fields: Vec<FieldData>,
}

/// One kind in a sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindSource {
    /// The kind key (`Task`).
    pub kind: String,
    /// The version of this description.
    pub version: u32,
    /// The text field that names a record.
    pub title: String,
    /// The fields (the host adds `id` and `object`).
    pub fields: Vec<FieldData>,
    /// The owned parts.
    pub parts: Vec<PartSource>,
    /// Reference fields and the kind each points at.
    pub refs: Vec<(String, String)>,
    /// Fields only the module's own words write.
    pub read_only: Vec<String>,
    /// Every person may refer to and read the records of this kind.
    pub shared: bool,
}

/// The bounds of what a sheet may ask for, as data.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// How many modules a host may register (each leaks its tables once).
    pub max_modules: usize,
    /// How many tables (kinds and parts) one module may have.
    pub max_tables: usize,
    /// How many fields one table may have.
    pub max_fields: usize,
    /// The longest name, in bytes.
    pub max_name: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_modules: 64,
            max_tables: 64,
            max_fields: 64,
            max_name: 48,
        }
    }
}

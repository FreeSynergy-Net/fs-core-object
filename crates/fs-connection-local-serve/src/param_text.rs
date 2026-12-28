//! A parameter of a command as the host takes it: a TEXT. A list parameter names no field of a record, so it is refused.
//!
//! Pattern: Adapter - a checked `Param` becomes the text the host words take.

use fs_core_command::Param;

/// The text of `param`, or `value-invalid` for a list.
pub(crate) fn text(param: &Param) -> Result<&str, &'static str> {
    match param {
        Param::Text(t) => Ok(t),
        Param::List(_) => Err("value-invalid"),
    }
}

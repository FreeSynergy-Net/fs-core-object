//! The rows of one part of a record as plain rows: the ONE place that splits the flat `<part>-<n>-<field>` values of a read, so no
//! reader splits names by hand.
//!
//! Pattern: Pure function over the values of a read (no store, no sight: the read that made the values decided who sees them).

use crate::host::RecordRow;

/// The rows of the part `part` in `values` (names `<part>-<n>-<field>`, as a read gives them), in the order the rows stand: each row is
/// its fields, names without the prefix. A value of another part, of the record itself or with a part number that is no number is
/// skipped; a part that has no row gives an empty list.
#[must_use]
pub fn part_rows_of(values: &[(String, String)], part: &str) -> Vec<Vec<(String, String)>> {
    let prefix = format!("{part}-");
    let mut rows: Vec<(&str, Vec<(String, String)>)> = Vec::new();
    for (name, value) in values {
        let Some(rest) = name.strip_prefix(&prefix) else {
            continue;
        };
        let Some((number, field)) = rest.split_once('-') else {
            continue;
        };
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        match rows.last_mut() {
            Some((last, fields)) if *last == number => {
                fields.push((field.to_owned(), value.clone()));
            }
            _ => rows.push((number, vec![(field.to_owned(), value.clone())])),
        }
    }
    rows.into_iter().map(|(_, fields)| fields).collect()
}

impl RecordRow {
    /// The rows of the part `part` of this record as plain rows (see [`part_rows_of`]).
    #[must_use]
    pub fn part_rows(&self, part: &str) -> Vec<Vec<(String, String)>> {
        part_rows_of(&self.values, part)
    }
}

#[cfg(test)]
mod tests {
    use super::part_rows_of;

    fn v(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(n, x)| ((*n).to_owned(), (*x).to_owned()))
            .collect()
    }

    #[test]
    fn rows_come_in_order_with_field_names_without_the_prefix() {
        let values = v(&[
            ("name", "w"),
            ("step-1-step-id", "a"),
            ("step-1-task", "call"),
            ("step-2-step-id", "b"),
            ("step-2-task", "do"),
        ]);
        let rows = part_rows_of(&values, "step");
        assert_eq!(
            rows,
            vec![
                v(&[("step-id", "a"), ("task", "call")]),
                v(&[("step-id", "b"), ("task", "do")]),
            ]
        );
    }

    #[test]
    fn a_part_whose_name_holds_a_dash_and_a_sibling_with_the_same_start_do_not_mix() {
        let values = v(&[
            ("run-step-1-answer", "x"),
            ("run-step-extra-1-answer", "y"),
            ("run-1-answer", "z"),
        ]);
        assert_eq!(
            part_rows_of(&values, "run-step"),
            vec![v(&[("answer", "x")])]
        );
        assert_eq!(part_rows_of(&values, "run"), vec![v(&[("answer", "z")])]);
        assert!(part_rows_of(&values, "none").is_empty());
    }
}

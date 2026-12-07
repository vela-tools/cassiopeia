use cassiopeia_time_point::instant_text::instant_text;
use chrono::{DateTime, Utc};
use std::iter;
use tabular::{Row, Table};

/// The space between two columns.
const GAP: &str = "  ";

/// What a table shows for a value a row does not hold, such as an instant a cursor does not hold.
pub(crate) const UNSET: &str = "-";

/// Renders a table of `N` columns: a heading row of `headings`, then `rows` in the order given, each
/// cell left-aligned and padded to the width of its column, so the columns align in a terminal.
///
/// No line ends with space, and the table ends without a line break, as a command prints it with
/// one.
pub(crate) fn render_table<const N: usize>(headings: [&str; N], rows: impl IntoIterator<Item = [String; N]>) -> String {
    let mut table = Table::new(&iter::repeat_n("{:<}", N).collect::<Vec<_>>().join(GAP));
    table.add_row(headings.into_iter().fold(Row::new(), Row::with_cell));
    for row in rows {
        table.add_row(row.into_iter().fold(Row::new(), Row::with_cell));
    }
    table.to_string().lines().map(str::trim_end).collect::<Vec<_>>().join("\n")
}

/// `instant` as every instant is written, or [`UNSET`] when there is none.
pub(crate) fn instant_or_unset(instant: Option<DateTime<Utc>>) -> String {
    instant.map_or_else(|| UNSET.to_owned(), instant_text)
}

#[cfg(test)]
mod tests {
    use crate::text_table::{instant_or_unset, render_table};
    use chrono::DateTime;
    use pretty_assertions::assert_eq;

    #[test]
    fn each_column_is_padded_to_its_widest_cell() {
        let rows = [
            ["a".to_owned(), "bb".to_owned(), "c".to_owned()],
            ["dddd".to_owned(), "e".to_owned(), "ffffff".to_owned()],
        ];

        assert_eq!(render_table(["one", "two", "three"], rows), "one   two  three\na     bb   c\ndddd  e    ffffff");
    }

    #[test]
    fn an_empty_last_cell_leaves_no_trailing_space() {
        assert_eq!(render_table(["one", "two"], [["a".to_owned(), String::new()]]), "one  two\na");
    }

    #[test]
    fn a_table_without_rows_is_its_heading_row() {
        assert_eq!(render_table(["one", "two"], []), "one  two");
    }

    #[test]
    fn an_instant_is_written_in_utc_and_an_absent_one_is_unset() {
        let instant = DateTime::parse_from_rfc3339("2026-12-02T10:59:41.512+01:00").unwrap().to_utc();

        assert_eq!(instant_or_unset(Some(instant)), "2026-12-02T09:59:41.512Z");
        assert_eq!(instant_or_unset(None), "-");
    }
}

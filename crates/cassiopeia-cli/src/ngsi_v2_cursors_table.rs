use crate::{
    ngsi_v2_cursors::NgsiV2CursorContents,
    text_table::{UNSET, instant_or_unset, render_table},
};
use cassiopeia_ngsi_v2_cursor::position::Position;
use std::fmt::Display;

/// The headings of the NGSI-v2 cursor listing, in column order.
const LIST_HEADINGS: [&str; 5] = ["cursor", "api root", "tenant", "high-water mark", "seen"];

/// Renders `cursors` as a table: a heading row, then one row per cursor in the order given, with its
/// name, the API root and the tenant its position was read from, its high-water mark, and how many
/// entities it holds as seen; `-` for the default tenant and for a cursor without a position.
#[must_use]
pub fn render_ngsi_v2_cursor_list(cursors: &[NgsiV2CursorContents]) -> String {
    render_table(
        LIST_HEADINGS,
        cursors.iter().map(|cursor| {
            [
                cursor.cursor().to_string(),
                cursor.broker().root().to_string(),
                text_or_unset(cursor.broker().tenant()),
                high_water(cursor),
                seen(cursor),
            ]
        }),
    )
}

/// Renders `cursor` as one `label: value` line each for the API root and the tenant its position was
/// read from, the selection it recorded, its high-water mark and how many entities it holds as seen;
/// `-` for the default tenant, for a selection not recorded yet and for a cursor without a position.
#[must_use]
pub fn render_ngsi_v2_cursor(cursor: &NgsiV2CursorContents) -> String {
    [
        ("api root", cursor.broker().root().to_string()),
        ("tenant", text_or_unset(cursor.broker().tenant())),
        ("selection", text_or_unset(cursor.committed().selection())),
        ("high-water mark", high_water(cursor)),
        ("seen", seen(cursor)),
    ]
    .map(|(label, value)| format!("{label}: {value}"))
    .join("\n")
}

/// The high-water mark of `cursor`, or [`UNSET`] when it holds no position.
fn high_water(cursor: &NgsiV2CursorContents) -> String {
    instant_or_unset(cursor.committed().position().map(Position::high_water))
}

/// How many entities `cursor` holds as seen, none without a position.
fn seen(cursor: &NgsiV2CursorContents) -> String {
    cursor.committed().position().map_or(0, |position| position.seen().len()).to_string()
}

/// `value` as it is written, or [`UNSET`] when there is none.
fn text_or_unset(value: Option<impl Display>) -> String {
    value.map_or_else(|| UNSET.to_owned(), |value| value.to_string())
}

#[cfg(test)]
mod tests {
    use crate::{ngsi_v2_cursors::list_ngsi_v2_cursors, ngsi_v2_cursors_table::render_ngsi_v2_cursor_list, test_ngsi_v2_cursors::open_ngsi_v2};
    use pretty_assertions::assert_eq;
    use tempfile::TempDir;

    #[test]
    fn a_cursor_without_a_tenant_or_a_position_lists_dashes_and_nothing_seen() {
        let folder = TempDir::new().unwrap();
        drop(open_ngsi_v2(folder.path(), "lisbon-air", None));

        assert_eq!(
            render_ngsi_v2_cursor_list(&list_ngsi_v2_cursors(folder.path()).unwrap()),
            [
                "cursor      api root                      tenant  high-water mark  seen",
                "lisbon-air  https://orion.example.org/v2  -       -                0",
            ]
            .join("\n")
        );
    }

    #[test]
    fn an_empty_or_absent_cursors_folder_lists_the_headings_alone() {
        let folder = TempDir::new().unwrap();

        for listed in [list_ngsi_v2_cursors(folder.path()), list_ngsi_v2_cursors(&folder.path().join("cursors"))] {
            assert_eq!(render_ngsi_v2_cursor_list(&listed.unwrap()), "cursor  api root  tenant  high-water mark  seen");
        }
    }
}

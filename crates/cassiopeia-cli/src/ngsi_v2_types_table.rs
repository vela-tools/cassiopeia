use crate::text_table::{UNSET, render_table};
use cassiopeia_ngsi_v2::{attribute_type::AttributeType, types_listing::listed_type::ListedType};

/// The number of columns of the types table.
const COLUMNS: usize = 4;

/// The headings of the types table, in column order.
const HEADINGS: [&str; COLUMNS] = ["type", "entities", "attribute", "attribute types"];

/// The column of the entity type.
const TYPE: usize = 0;

/// The column of the attribute's name.
const ATTRIBUTE: usize = 2;

/// Renders the entity types a broker listed as a table: a heading row, then one row per type and
/// attribute, sorted by type, then by attribute, with every column as wide as its widest cell, so
/// the columns align in a terminal.
///
/// A row names the type, the number of its entities the broker counts, the attribute, and every type
/// the broker found for the attribute, in the broker's order, joined by `, `. A type without
/// attributes is one row whose last two cells are unset.
#[must_use]
pub fn render_types(types: &[ListedType]) -> String {
    let mut rows: Vec<[String; COLUMNS]> = types.iter().flat_map(rows_of).collect();
    // A stable sort, so the rows of a type the broker listed twice keep the order it served them in.
    rows.sort_by(|left, right| (&left[TYPE], &left[ATTRIBUTE]).cmp(&(&right[TYPE], &right[ATTRIBUTE])));
    render_table(HEADINGS, rows)
}

/// The rows of `listed`: one per attribute, or one with its last two cells unset when it has none.
fn rows_of(listed: &ListedType) -> Vec<[String; COLUMNS]> {
    let entity_type = listed.entity_type().to_string();
    let entities = listed.count().to_string();
    if listed.attributes().is_empty() {
        return vec![[entity_type, entities, UNSET.to_owned(), UNSET.to_owned()]];
    }
    listed
        .attributes()
        .iter()
        .map(|attribute| {
            // Each row owns its cells, so every row of the type holds its own copy of the first two.
            [
                entity_type.clone(),
                entities.clone(),
                attribute.name().to_string(),
                attribute_types(attribute.types()),
            ]
        })
        .collect()
}

/// `types` joined by `, `, or unset when the broker found none.
fn attribute_types(types: &[AttributeType]) -> String {
    if types.is_empty() {
        UNSET.to_owned()
    } else {
        types.iter().map(AttributeType::as_str).collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2_types_table::render_types;
    use cassiopeia_ngsi_v2::types_listing::listed_type::ListedType;
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    /// The types `entries` list, each as a broker serves it.
    fn listed(entries: Value) -> Vec<ListedType> {
        serde_json::from_value(entries).unwrap()
    }

    #[test]
    fn the_rows_are_sorted_by_type_then_attribute_whatever_the_broker_s_order() {
        let types = listed(json!([
            {"type": "Device", "attrs": {"name": {"types": ["Text"]}, "batteryLevel": {"types": ["Number"]}}, "count": 2},
            {"type": "AirQualityObserved", "attrs": {"location": {"types": ["geo:json", "geo:point"]}}, "count": 2},
        ]));

        assert_eq!(
            render_types(&types),
            "type                entities  attribute     attribute types\n\
             AirQualityObserved  2         location      geo:json, geo:point\n\
             Device              2         batteryLevel  Number\n\
             Device              2         name          Text"
        );
    }

    #[test]
    fn the_types_of_an_attribute_keep_the_broker_s_order() {
        let types = listed(json!([{"type": "T", "attrs": {"a": {"types": ["geo:point", "geo:json"]}}, "count": 1}]));

        assert_eq!(render_types(&types).lines().nth(1), Some("T     1         a          geo:point, geo:json"));
    }

    #[test]
    fn a_type_without_attributes_is_one_row_with_its_last_two_cells_unset() {
        let types = listed(json!([{"type": "Marker", "attrs": {}, "count": 1}]));

        assert_eq!(
            render_types(&types),
            "type    entities  attribute  attribute types\nMarker  1         -          -"
        );
    }

    #[test]
    fn an_attribute_without_types_has_its_types_unset() {
        let types = listed(json!([{"type": "T", "attrs": {"a": {"types": []}}, "count": 3}]));

        assert_eq!(render_types(&types).lines().nth(1), Some("T     3         a          -"));
    }

    #[test]
    fn a_broker_without_types_lists_the_headings_alone() {
        assert_eq!(render_types(&[]), "type  entities  attribute  attribute types");
    }
}

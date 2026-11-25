use crate::{document::entity_label::EntityLabel, template::produced_identifiers::ProducedIdentifiers};
use serde_json::{Map, Value as JsonValue};

/// The identifiers of the entities one record produces, keyed by the label of the entity template
/// that produced each: what a template reads as `{{ ids.<label> }}`.
///
/// An entity template that produces one entity per item of a list gives the list of their
/// identifiers, in the order of the items. An entity the record does not produce has no entry, so a
/// link to it resolves to nothing. The identifiers are held as the JSON object a template reads,
/// built once per record and read by every template of it.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityIds(JsonValue);

impl EntityIds {
    /// The identifiers each labelled entity template produced, in the order given.
    pub fn new<'a>(produced: impl IntoIterator<Item = (&'a EntityLabel, ProducedIdentifiers<'a>)>) -> EntityIds {
        let entries = produced
            .into_iter()
            .map(|(label, identifiers)| (label.to_string(), identifiers.to_json()))
            .collect::<Map<String, JsonValue>>();
        EntityIds(JsonValue::Object(entries))
    }

    /// No identifiers at all, for a record whose templates read none.
    #[must_use]
    pub fn none() -> EntityIds {
        EntityIds(JsonValue::Object(Map::new()))
    }

    /// The identifiers as one JSON object, which `{{ ids }}` reads whole.
    #[must_use]
    pub const fn as_value(&self) -> &JsonValue {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        document::entity_label::EntityLabel,
        template::{entity_ids::EntityIds, produced_identifiers::ProducedIdentifiers},
    };
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn each_label_reads_the_identifier_or_the_identifiers_its_template_produced() {
        let (owner, countries) = (EntityLabel::new("owner").unwrap(), EntityLabel::new("countries").unwrap());
        let owner_id: NgsiLdUri = "urn:ngsi-ld:Organization:O1".parse().unwrap();
        let country_ids: Vec<NgsiLdUri> = ["urn:ngsi-ld:Country:SI", "urn:ngsi-ld:Country:AT"].map(|id| id.parse().unwrap()).to_vec();
        let countries_produced = country_ids.iter().collect();

        let ids = EntityIds::new([
            (&owner, ProducedIdentifiers::One(&owner_id)),
            (&countries, ProducedIdentifiers::Each(countries_produced)),
        ]);

        assert_eq!(
            ids.as_value(),
            &json!({"owner": "urn:ngsi-ld:Organization:O1", "countries": ["urn:ngsi-ld:Country:SI", "urn:ngsi-ld:Country:AT"]})
        );
        assert_eq!(EntityIds::none().as_value(), &json!({}));
    }
}

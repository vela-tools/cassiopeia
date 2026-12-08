use crate::{
    error::{CliError, Result},
    ngsi_v2_scaffold::{ScaffoldOutcome, ScaffoldTarget, write_scaffold},
};
use cassiopeia_collector::ngsi_v2::{broker_requests::BrokerRequests, type_samples::sample_types, types_listing::list_types};
use cassiopeia_ngsi_v2::{
    entity::entity_type::EntityType,
    selection::entity_type_name::{EntityTypeName, EntityTypeNameError},
    settings::page_size::PageSize,
    types_listing::listed_type::ListedType,
};
use cassiopeia_ngsi_v2_scaffold::{observed_types::ObservedTypes, type_request::TypeRequest};
use serde_json::{Map, Value};

/// One type the broker lists, with the name a request asks for it by, or why no request can.
struct ListedName {
    /// The type, as listed.
    listed: ListedType,
    /// The name a request asks for it by, or why no request can name it alone.
    name: Result<EntityTypeName, EntityTypeNameError>,
}

impl ListedName {
    /// The type `listed`, with the name a request asks for it by.
    fn of(listed: ListedType) -> ListedName {
        // The name a request asks for is checked apart from the type as served.
        let name = EntityTypeName::try_from(listed.entity_type().as_str().to_owned());
        ListedName { listed, name }
    }
}

/// Writes a first mapping of every entity type the broker of `requests` lists, or of each type
/// `target` names, into its output folder, with the list that routes each type to its mapping.
///
/// The broker is asked for its types, as `ngsi-v2 types` asks, then for a sample of each type
/// written, the first page of a read of the type alone, of up to `sample` of its entities, all
/// through `requests`. A type no request can ask for alone is not sampled, and is written from the
/// listing alone. The samples are folded, then the listing is added, and the whole is written as
/// [`write_scaffold`] writes what was read: every type the listing names is one a relationship may
/// point at. Every request is made before any file is checked, so a failed one writes nothing.
///
/// # Errors
/// Returns [`CliError::RemoteRead`] for a request that fails as a run's would,
/// [`CliError::TypeNotListed`] for a type the listing does not name, refused before any sample is
/// asked for, and every error [`write_scaffold`] returns.
pub fn scaffold_broker(mut requests: BrokerRequests<'_>, sample: PageSize, target: ScaffoldTarget<'_>) -> Result<ScaffoldOutcome> {
    let listed: Vec<ListedName> = list_types(&mut requests)?.into_iter().map(ListedName::of).collect();
    if let Some(missing) = target
        .types
        .iter()
        .find(|named| !listed.iter().any(|listed| listed.listed.entity_type() == *named))
    {
        return Err(CliError::TypeNotListed {
            // The refusal names the type apart from the command line it was read from.
            entity_type: missing.clone(),
        });
    }
    let to_sample = types_to_sample(&listed, target.types);
    let samples = sample_types(&mut requests, &to_sample, sample)?;
    let observed = observed_broker(listed, &to_sample, samples);
    let selected = observed
        .iter()
        .filter(|observed| target.types.is_empty() || target.types.contains(observed.entity_type()))
        .collect();
    write_scaffold(&observed, selected, target)
}

/// The types of `listed` a sample is asked for, once each, in the listing's order: each type
/// `named` names, or every type when it names none, that a request can ask for alone.
///
/// A type that holds a comma, or a character a broker refuses in a request, is never asked for: the
/// request would ask for two types, or for every type, in its place.
fn types_to_sample(listed: &[ListedName], named: &[EntityType]) -> Vec<EntityTypeName> {
    let mut to_sample: Vec<EntityTypeName> = Vec::new();
    for ListedName { name, .. } in listed.iter().filter(|listed| named.is_empty() || named.contains(listed.listed.entity_type())) {
        if let Ok(name) = name
            && !to_sample.contains(name)
        {
            // The list owns the names it asks for, while the listing keeps its own.
            to_sample.push(name.clone());
        }
    }
    to_sample
}

/// What was seen of every type `listed` names: the sample of each type of `types`, `samples` in
/// their order, folded before the listing of the type is added, so the attributes come in the order
/// the sample first shows them, then those only the listing names, in its order. Each type is added
/// with whether a request could ask for it alone.
fn observed_broker(listed: Vec<ListedName>, types: &[EntityTypeName], samples: Vec<Vec<Map<String, Value>>>) -> ObservedTypes {
    let mut observed = ObservedTypes::default();
    let mut samples = types.iter().zip(samples).peekable();
    for ListedName { listed, name } in listed {
        if let Some((_, entities)) = samples.next_if(|(asked, _)| name.as_ref().is_ok_and(|name| name == *asked)) {
            for entity in entities {
                observed.fold(entity);
            }
        }
        let request = match name {
            Ok(_) => TypeRequest::Askable,
            Err(reason) => TypeRequest::Unaskable(reason),
        };
        observed.add_listed(listed, request);
    }
    observed
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2_broker_scaffold::{ListedName, observed_broker, types_to_sample};
    use cassiopeia_ngsi_v2::{
        attribute_name::AttributeName,
        entity::entity_type::EntityType,
        selection::entity_type_name::{EntityTypeName, EntityTypeNameError},
        types_listing::listed_type::ListedType,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value, json};

    /// The types a broker lists as `json`, each with the name a request asks for it by.
    fn listing(json: Value) -> Vec<ListedName> {
        serde_json::from_value::<Vec<ListedType>>(json)
            .unwrap()
            .into_iter()
            .map(ListedName::of)
            .collect()
    }

    /// The listing of `names`, each with no attribute and one entity.
    fn types_named(names: &[&str]) -> Vec<ListedName> {
        listing(Value::Array(names.iter().map(|name| json!({"type": name, "attrs": {}, "count": 1})).collect()))
    }

    /// The text of each of `names`.
    fn texts(names: &[EntityTypeName]) -> Vec<&str> {
        names.iter().map(EntityTypeName::as_str).collect()
    }

    #[test]
    fn every_listed_type_a_request_can_ask_for_alone_is_sampled_once() {
        let listed = types_named(&["A,B", "Alert", "Device", "Device"]);

        assert_eq!(texts(&types_to_sample(&listed, &[])), ["Alert", "Device"]);
    }

    #[test]
    fn the_named_types_alone_are_sampled_in_the_listing_s_order() {
        let named = ["Device", "A,B", "Alert"].map(|name| EntityType::from(name.to_owned()));
        let listed = types_named(&["A,B", "Alert", "Device"]);

        assert_eq!(texts(&types_to_sample(&listed, &named[..1])), ["Device"]);
        assert_eq!(texts(&types_to_sample(&listed, &named)), ["Alert", "Device"]);
    }

    #[test]
    fn each_sample_is_folded_before_its_listing_and_every_listed_type_is_known() {
        let listed = listing(json!([
            {"type": "A,B", "attrs": {"n": {"types": ["Number"]}}, "count": 1},
            {"type": "Device", "attrs": {"alpha": {"types": ["Number"]}, "name": {"types": ["Text"]}}, "count": 1}
        ]));
        let to_sample = [EntityTypeName::try_from("Device".to_owned()).unwrap()];
        let Value::Object(entity) = json!({"id": "d-17", "type": "Device", "name": {"type": "Text", "value": "a"}}) else {
            panic!("expected an object");
        };

        let observed = observed_broker(listed, &to_sample, vec![vec![entity]]);

        assert_eq!(observed.entity_types().map(EntityType::as_str).collect::<Vec<_>>(), ["A,B", "Device"]);
        let device = observed.get(&EntityType::from("Device".to_owned())).unwrap();
        assert_eq!(device.attributes().keys().map(AttributeName::as_str).collect::<Vec<_>>(), ["name", "alpha"]);
        assert_eq!(device.ids().len(), 1);
        assert_eq!(device.unaskable(), None);
        assert_eq!(
            observed.get(&EntityType::from("A,B".to_owned())).unwrap().unaskable(),
            Some(&EntityTypeNameError::Comma { name: "A,B".into() })
        );
    }

    #[test]
    fn a_type_listed_twice_is_folded_once() {
        let listed = types_named(&["A,B", "Alert", "Device", "Device"]);
        let to_sample = types_to_sample(&listed, &[]);
        let samples = vec![
            Vec::new(),
            vec![Map::from_iter([("id".to_owned(), json!("d-17")), ("type".to_owned(), json!("Device"))])],
        ];

        let observed = observed_broker(listed, &to_sample, samples);

        assert_eq!(observed.get(&EntityType::from("Device".to_owned())).unwrap().ids().len(), 1);
    }
}

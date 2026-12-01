//! Expansion tests of mapping format v5 records that link their entities through `ids` and produce
//! one entity per item of a list with `each`.

use crate::{
    error::ExpanderError,
    expander_fixture::{Expanded, ExpanderUnderTest, edges, record, urn, v5_expander},
    id_error::IdError,
    scope_error::ScopeError,
};
use cassiopeia_batch_sink::batch_sink::BatchSink;
use cassiopeia_ir::mapped::Mapped;
use cassiopeia_mapping::template::item_position::ItemPosition;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// A `station` linked to its `operator`, both read from one record.
const STATION_AND_OPERATOR: &str = r#"{
    version: "v5",
    entities: {
        station: {
            id: "urn:ngsi-ld:Station:{{ station_id }}",
            type: "Station",
            operator: { type: "Relationship", object: "{{ ids.operator }}" },
        },
        operator: {
            id: "urn:ngsi-ld:Organization:{{ operator_id }}",
            type: "Organization",
            name: { value: "{{ operator_name }}" },
        },
    },
}"#;

/// A `models` template producing one entity per item `each` gives, its `id` written as `id`, and a
/// `flight` linking to every one of them.
fn models(each: &str, id: &str) -> ExpanderUnderTest {
    v5_expander(&format!(
        r#"{{
            version: "v5",
            entities: {{
                flight: {{
                    id: "urn:ngsi-ld:Flight:{{{{ flight_no }}}}",
                    type: "Flight",
                    aircraftModels: {{ type: "ListRelationship", objectList: "{{{{ ids.models }}}}" }},
                }},
                models: {{
                    each: "{each}",
                    id: "{id}",
                    type: "AircraftModel",
                    code: {{ value: "{{{{ item }}}}" }},
                }},
            }},
        }}"#
    ))
}

/// The identifiers of the `AircraftModel` entities `entities` holds, in order.
fn model_urns(entities: &Expanded) -> Vec<String> {
    entities.urns().into_iter().filter(|urn| urn.contains("AircraftModel")).collect()
}

/// The objects the flight of `entities` links its aircraft models to, in order.
fn linked_models(entities: &Expanded) -> Vec<String> {
    edges(entities.entity("urn:ngsi-ld:Flight:ZZ1")).into_iter().map(|(_, object)| object).collect()
}

/// A flight record whose `equipment` is `equipment`.
fn flight(equipment: Value) -> Value {
    let mut flight = json!({"flight_no": "ZZ1"});
    flight["equipment"] = equipment;
    flight
}

/// Whether `failure` is an absent `id` of the entity template `label`.
fn absent(failure: &ExpanderError, label: &str) -> bool {
    matches!(failure, ExpanderError::Id(IdError::Absent { label: absent, .. }) if absent.as_str() == label)
}

#[test]
fn a_relationship_reading_ids_links_the_entity_of_that_label_and_both_are_written() {
    let expander = v5_expander(STATION_AND_OPERATOR);

    let entities = expander.expand_entities(record(json!({"station_id": "S1", "operator_id": "O1", "operator_name": "ÖBB"})));

    assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S1", "urn:ngsi-ld:Organization:O1"]);
    assert_eq!(
        edges(entities.entity("urn:ngsi-ld:Station:S1")),
        [("operator".to_owned(), "urn:ngsi-ld:Organization:O1".to_owned())]
    );
    assert!(entities.failed.is_empty(), "{:?}", entities.failed);
}

#[test]
fn an_entity_whose_id_resolves_to_nothing_is_not_produced_and_no_link_names_it() {
    let expander = v5_expander(STATION_AND_OPERATOR);

    let entities = expander.expand_entities(record(json!({"station_id": "S1", "operator_name": "ÖBB"})));

    assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S1"]);
    assert_eq!(edges(entities.entity("urn:ngsi-ld:Station:S1")), []);
    assert!(
        matches!(entities.failed.as_slice(), [failure] if absent(failure, "operator")),
        "{:?}",
        entities.failed
    );
}

#[test]
fn a_linking_entity_whose_id_resolves_to_nothing_leaves_the_linked_entity_written() {
    let expander = v5_expander(STATION_AND_OPERATOR);

    let entities = expander.expand_entities(record(json!({"operator_id": "O1", "operator_name": "ÖBB"})));

    assert_eq!(entities.urns(), ["urn:ngsi-ld:Organization:O1"]);
    assert!(
        matches!(entities.failed.as_slice(), [failure] if absent(failure, "station")),
        "{:?}",
        entities.failed
    );
}

#[test]
fn an_absent_id_is_reported_by_the_label_of_its_entity_template() {
    let expander = v5_expander(STATION_AND_OPERATOR);

    let entities = expander.expand_entities(record(json!({"station_id": "S1"})));

    assert_eq!(
        entities.failed.iter().map(ToString::to_string).collect::<Vec<_>>(),
        ["The `id` of the entity template 'operator' resolved to nothing, so it names no 'Organization' entity"]
    );
}

#[test]
fn each_over_text_split_into_tokens_gives_one_entity_per_token_in_order_each_linked() {
    let expander = models("{{ equipment | tokens }}", "urn:ngsi-ld:AircraftModel:{{ item }}");

    let entities = expander.expand_entities(record(flight(json!("E95 DH4"))));

    let expected = ["urn:ngsi-ld:AircraftModel:E95", "urn:ngsi-ld:AircraftModel:DH4"];
    assert_eq!(model_urns(&entities), expected);
    assert_eq!(linked_models(&entities), expected);
    assert!(entities.failed.is_empty(), "{:?}", entities.failed);
}

#[test]
fn each_item_binds_its_value_and_its_position_for_the_templates_resolved_after_the_merge() {
    let expander = models("{{ equipment | tokens }}", "urn:ngsi-ld:AircraftModel:{{ item }}");

    let entities = expander.expand_entities(record(flight(json!("E95 DH4"))));

    let second = entities.entity("urn:ngsi-ld:AircraftModel:DH4").inner();
    assert_eq!(second.bindings().item(), Some(&json!("DH4")));
    assert_eq!(second.bindings().item_position(), Some(ItemPosition::of_index(1)));
    // The models' templates read nothing of the record beside the item, so their entities keep none
    // of it.
    assert_eq!(**second.source_data(), json!({}));
    // The flight's templates read no `ids` and no `item` once its records are merged.
    assert_eq!(entities.entity("urn:ngsi-ld:Flight:ZZ1").inner().bindings().namespaces(), &Value::Null);
}

#[test]
fn the_entities_of_an_each_share_one_record_cut_to_what_their_template_reads_and_another_entity_keeps_it_whole() {
    let expander = models("{{ equipment | tokens }}", "urn:ngsi-ld:AircraftModel:{{ item }}");

    let entities = expander.expand_entities(record(flight(json!("E95 DH4 A320"))));

    let flight_entity = entities.entity("urn:ngsi-ld:Flight:ZZ1").inner();
    assert_eq!(**flight_entity.source_data(), flight(json!("E95 DH4 A320")));
    let models = entities
        .written
        .iter()
        .map(Mapped::inner)
        .filter(|entity| entity.target_id().as_str().contains("AircraftModel"))
        .collect::<Vec<_>>();
    assert_eq!(models.len(), 3);
    assert!(models.iter().all(|model| model.source_data().address() == models[0].source_data().address()));
    assert!(models.iter().all(|model| **model.source_data() == json!({})));
}

/// A `models` template producing one entity per token of `equipment`, whose `flight` attribute reads
/// `flight`.
fn models_reading(flight: &str) -> ExpanderUnderTest {
    v5_expander(&format!(
        r#"{{
            version: "v5",
            entities: {{
                models: {{
                    each: "{{{{ equipment | tokens }}}}",
                    id: "urn:ngsi-ld:AircraftModel:{{{{ item }}}}",
                    type: "AircraftModel",
                    flight: {{ value: "{flight}" }},
                }},
            }},
        }}"#
    ))
}

#[test]
fn the_entities_of_an_each_keep_the_keys_of_the_record_their_template_reads() {
    let entities = models_reading("{{ flight_no }}").expand_entities(record(flight(json!("E95 DH4"))));

    assert_eq!(entities.written.len(), 2);
    assert!(
        entities
            .written
            .iter()
            .all(|entity| **entity.inner().source_data() == json!({"flight_no": "ZZ1"}))
    );
}

#[test]
fn the_entities_of_an_each_whose_template_reads_this_keep_the_whole_record() {
    // A template reading through `this` counts as reading every key of the record.
    let entities = models_reading("{{ this.flight_no }}").expand_entities(record(flight(json!("E95 DH4"))));

    assert_eq!(entities.written.len(), 2);
    assert!(entities.written.iter().all(|entity| **entity.inner().source_data() == flight(json!("E95 DH4"))));
}

#[test]
fn each_over_an_array_of_objects_reads_each_item_by_path() {
    let expander = models("{{ equipment }}", "urn:ngsi-ld:AircraftModel:{{ item.c }}");

    let entities = expander.expand_entities(record(flight(json!([{"c": "a"}, {"c": "b"}]))));

    assert_eq!(model_urns(&entities), ["urn:ngsi-ld:AircraftModel:a", "urn:ngsi-ld:AircraftModel:b"]);
}

#[test]
fn an_entity_produced_for_an_item_binds_only_the_members_its_templates_read_after_the_merge() {
    let expander = v5_expander(
        r#"{
            version: "v5",
            entities: {
                station: {
                    each: "{{ stations }}",
                    id: "urn:ngsi-ld:BikeStation:{{ item.station_id }}",
                    type: "BikeStation",
                    name: { value: "{{ item.name }}" },
                    capacity: { value: "{{ item.capacity }}", as: "number" },
                },
            },
        }"#,
    );

    let entities = expander.expand_entities(record(json!({
        "stations": [{ "station_id": "S1", "name": "Main", "address": "no template reads it", "capacity": 20 }],
    })));

    // The `id` read `station_id` while the record was expanded, so it travels no further.
    let station = entities.entity("urn:ngsi-ld:BikeStation:S1").inner();
    assert_eq!(station.bindings().item(), Some(&json!({ "name": "Main", "capacity": 20 })));
    assert_eq!(station.bindings().item_position(), Some(ItemPosition::of_index(0)));
}

#[test]
fn each_over_text_encoding_a_json_array_gives_its_items_and_over_other_text_one_item() {
    let expander = models("{{ equipment }}", "urn:ngsi-ld:AircraftModel:{{ item }}");

    let encoded = expander.expand_entities(record(flight(json!("[1,2]"))));
    let single = expander.expand_entities(record(flight(json!("x"))));

    assert_eq!(model_urns(&encoded), ["urn:ngsi-ld:AircraftModel:1", "urn:ngsi-ld:AircraftModel:2"]);
    assert_eq!(model_urns(&single), ["urn:ngsi-ld:AircraftModel:x"]);
}

#[test]
fn each_over_an_empty_array_or_a_missing_field_gives_no_entity_and_ids_of_its_label_names_nothing() {
    let expander = models("{{ equipment }}", "urn:ngsi-ld:AircraftModel:{{ item }}");

    for data in [flight(json!([])), json!({"flight_no": "ZZ1"}), flight(json!("")), flight(Value::Null)] {
        let entities = expander.expand_entities(record(data.clone()));

        assert_eq!(entities.urns(), ["urn:ngsi-ld:Flight:ZZ1"], "{data}");
        assert_eq!(linked_models(&entities), Vec::<String>::new(), "{data}");
        assert!(entities.failed.is_empty(), "{data}: {:?}", entities.failed);
    }
}

#[test]
fn a_null_item_is_skipped_and_the_others_keep_their_positions() {
    let expander = models("{{ equipment }}", "urn:ngsi-ld:AircraftModel:{{ item }}");

    let entities = expander.expand_entities(record(flight(json!(["a", null, "b"]))));

    assert_eq!(model_urns(&entities), ["urn:ngsi-ld:AircraftModel:a", "urn:ngsi-ld:AircraftModel:b"]);
    let positions: Vec<Option<ItemPosition>> = entities
        .written
        .iter()
        .filter(|fragment| urn(fragment).contains("AircraftModel"))
        .map(|fragment| fragment.inner().bindings().item_position())
        .collect();
    assert_eq!(positions, [Some(ItemPosition::of_index(0)), Some(ItemPosition::of_index(2))]);
}

#[test]
fn two_items_giving_one_identifier_give_two_fragments_of_one_entity_which_the_store_merges() {
    let expander = models("{{ equipment }}", "urn:ngsi-ld:AircraftModel:{{ item }}");

    let entities = expander.expand_entities(record(flight(json!(["a", "a"]))));

    assert_eq!(model_urns(&entities), ["urn:ngsi-ld:AircraftModel:a", "urn:ngsi-ld:AircraftModel:a"]);
}

#[test]
fn an_id_combines_a_field_of_the_record_with_the_item() {
    let expander = v5_expander(
        r#"{
            version: "v5",
            entities: {
                sensors: {
                    each: "{{ channels }}",
                    id: "urn:ngsi-ld:S:{{ station_id }}-{{ item.ch }}",
                    type: "Sensor",
                },
            },
        }"#,
    );

    let entities = expander.expand_entities(record(json!({"station_id": "S1", "channels": [{"ch": "t"}, {"ch": "h"}]})));

    assert_eq!(entities.urns(), ["urn:ngsi-ld:S:S1-t", "urn:ngsi-ld:S:S1-h"]);
}

#[test]
fn an_entity_template_no_relationship_reads_is_produced() {
    let expander = v5_expander(
        r#"{
            version: "v5",
            entities: {
                station: { id: "urn:ngsi-ld:Station:{{ id }}", type: "Station" },
                operator: { id: "urn:ngsi-ld:Organization:{{ operator }}", type: "Organization" },
            },
        }"#,
    );

    let entities = expander.expand_entities(record(json!({"id": "S1", "operator": "O1"})));

    assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S1", "urn:ngsi-ld:Organization:O1"]);
}

#[test]
fn an_each_that_fails_to_render_produces_no_entity_of_its_label_and_the_record_s_other_entities() {
    let expander = models("{{ equipment | split(pat=',') }}", "urn:ngsi-ld:AircraftModel:{{ item }}");

    let entities = expander.expand_entities(record(flight(json!(7))));

    assert_eq!(entities.urns(), ["urn:ngsi-ld:Flight:ZZ1"]);
    assert_eq!(linked_models(&entities), Vec::<String>::new());
    assert!(matches!(entities.failed.as_slice(), [ExpanderError::Each(_)]), "{:?}", entities.failed);
}

#[test]
fn an_item_whose_id_resolves_to_nothing_is_one_absent_id_and_the_other_items_are_produced() {
    let expander = models("{{ equipment }}", "urn:ngsi-ld:AircraftModel:{{ item }}");

    let entities = expander.expand_entities(record(flight(json!(["a", ""]))));

    assert_eq!(model_urns(&entities), ["urn:ngsi-ld:AircraftModel:a"]);
    assert_eq!(linked_models(&entities), ["urn:ngsi-ld:AircraftModel:a"]);
    assert!(
        matches!(entities.failed.as_slice(), [failure] if absent(failure, "models")),
        "{:?}",
        entities.failed
    );
}

#[test]
fn a_scope_and_an_expires_at_read_the_item_and_the_identifiers_of_the_record_s_entities() {
    let expander = v5_expander(
        r#"{
            version: "v5",
            entities: {
                owner: { id: "urn:ngsi-ld:Organization:{{ owner }}", type: "Organization" },
                parts: {
                    each: "{{ parts }}",
                    id: "urn:ngsi-ld:Part:{{ item.code }}",
                    type: "Part",
                    scope: "/{{ item.zone }}",
                    expiresAt: "{{ item.until }}",
                    ownedBy: { type: "Relationship", object: "{{ ids.owner }}" },
                },
            },
        }"#,
    );

    let entities = expander.expand_entities(record(json!({
        "owner": "O1",
        "parts": [{"code": "p1", "zone": "North", "until": "2027-01-01T00:00:00Z"}],
    })));

    let part = entities.entity("urn:ngsi-ld:Part:p1").inner();
    assert_eq!(serde_json::to_value(part.scope().as_ref().unwrap()).unwrap(), json!("/North"));
    assert_eq!(
        part.expires_at().map(|instant| instant.to_rfc3339()),
        Some("2027-01-01T00:00:00+00:00".to_owned())
    );
    assert_eq!(
        part.objects().iter().map(|object| object.object().to_string()).collect::<Vec<_>>(),
        ["urn:ngsi-ld:Organization:O1"]
    );
}

#[test]
fn an_attribute_reading_ids_keeps_only_the_labels_it_reads_with_the_record() {
    let expander = v5_expander(
        r#"{
            version: "v5",
            entities: {
                station: {
                    id: "urn:ngsi-ld:Station:{{ id }}",
                    type: "Station",
                    operatorId: { value: "{{ ids.operator }}" },
                },
                operator: { id: "urn:ngsi-ld:Organization:{{ operator }}", type: "Organization" },
                region: { id: "urn:ngsi-ld:Region:{{ region }}", type: "Region" },
            },
        }"#,
    );

    let entities = expander.expand_entities(record(json!({"id": "S1", "operator": "O1", "region": "R1"})));

    assert_eq!(
        entities.entity("urn:ngsi-ld:Station:S1").inner().bindings().namespaces(),
        &json!({"ids": {"operator": "urn:ngsi-ld:Organization:O1"}})
    );
}

#[test]
fn an_object_an_each_entity_leaves_out_is_recorded_beneath_the_entity_of_its_item() {
    let expander = v5_expander(
        r#"{
            version: "v5",
            entities: {
                models: {
                    each: "{{ equipment }}",
                    id: "urn:ngsi-ld:AircraftModel:{{ item.id }}",
                    type: "AircraftModel",
                    maker: { type: "Relationship", object: "{{ item.maker }}" },
                },
            },
        }"#,
    );

    expander.expand_entities(record(flight(
        json!([{"id": "a", "maker": "urn:ngsi-ld:Maker:1"}, {"id": "b", "maker": "B 12"}]),
    )));

    let lost = BatchSink::from(expander.losses.objects)
        .into_entries()
        .map(|(key, lost)| (key.relationship.to_string(), lost.example.to_string(), lost.occurrences.get()))
        .collect::<Vec<_>>();
    assert_eq!(lost, [("models[2].maker".to_owned(), "B 12".to_owned(), 1)]);
}

/// A `station` declaring `station_head` beside its identity, linked to an
/// `operator` whose scope reads a `zone` and whose `expiresAt` is `operator_expiry`.
fn station_and_scoped_operator(station_head: &str, operator_expiry: &str) -> ExpanderUnderTest {
    v5_expander(&format!(
        r#"{{
            version: "v5",
            entities: {{
                station: {{
                    id: "urn:ngsi-ld:Station:{{{{ station_id }}}}",
                    type: "Station",
                    {station_head}
                    operator: {{ type: "Relationship", object: "{{{{ ids.operator }}}}" }},
                }},
                operator: {{
                    id: "urn:ngsi-ld:Organization:{{{{ operator_id }}}}",
                    type: "Organization",
                    scope: "/{{{{ zone }}}}",
                    {operator_expiry}
                }},
            }},
        }}"#
    ))
}

/// Whether `failure` is a scope that is no legal scope.
fn is_invalid_scope(failure: &ExpanderError) -> bool {
    matches!(failure, ExpanderError::Scope(ScopeError::Invalid { .. }))
}

#[test]
fn an_entity_whose_scope_is_no_legal_scope_is_not_written_and_no_link_names_it() {
    // A hyphen is no scope character (ETSI GS CIM 009 v1.9.1 clause 4.18).
    let expander = station_and_scoped_operator("", "");

    let entities = expander.expand_entities(record(json!({"station_id": "S1", "operator_id": "O1", "zone": "Graz-Mitte"})));

    assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S1"]);
    assert_eq!(edges(entities.entity("urn:ngsi-ld:Station:S1")), []);
    assert!(
        matches!(entities.failed.as_slice(), [failure] if is_invalid_scope(failure)),
        "{:?}",
        entities.failed
    );
}

#[test]
fn an_attribute_reading_the_id_of_an_entity_that_is_not_written_binds_no_identifier() {
    let expander = station_and_scoped_operator(r#"operatorId: { value: "{{ ids.operator }}" },"#, "");

    let entities = expander.expand_entities(record(json!({"station_id": "S1", "operator_id": "O1", "zone": "Graz-Mitte"})));

    assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S1"]);
    assert_eq!(entities.entity("urn:ngsi-ld:Station:S1").inner().bindings().namespaces(), &json!({"ids": {}}));
    assert!(
        matches!(entities.failed.as_slice(), [failure] if is_invalid_scope(failure)),
        "{:?}",
        entities.failed
    );
}

/// A `station` whose scope gives the length of its operator's identifier, `/L0` without one, and
/// which declares `station_head` beside it; an `operator` whose `expiresAt` fails to render; and,
/// beside them, `others`, further entity templates.
///
/// A scope level starts with a letter (ETSI GS CIM 009 v1.9.1 clause 4.18), hence the `L`.
fn station_reading_a_failing_operator(station_head: &str, others: &str) -> ExpanderUnderTest {
    v5_expander(&format!(
        r#"{{
            version: "v5",
            entities: {{
                station: {{
                    id: "urn:ngsi-ld:Station:{{{{ station_id }}}}",
                    type: "Station",
                    scope: "/L{{% if ids.operator is defined %}}{{{{ ids.operator | length }}}}{{% else %}}0{{% endif %}}",
                    {station_head}
                    operator: {{ type: "Relationship", object: "{{{{ ids.operator }}}}" }},
                }},
                operator: {{
                    id: "urn:ngsi-ld:Organization:{{{{ operator_id }}}}",
                    type: "Organization",
                    expiresAt: "{{{{ until + 1 }}}}",
                }},
                {others}
            }},
        }}"#
    ))
}

#[test]
fn a_scope_reading_the_id_of_an_entity_whose_own_expires_at_fails_is_resolved_again_without_it() {
    let expander = station_reading_a_failing_operator("", "");

    let entities = expander.expand_entities(record(json!({"station_id": "S1", "operator_id": "O1"})));

    // The first pass read `urn:ngsi-ld:Organization:O1`, 27 characters long, as `/L27`; once the
    // operator's expiry failed, the scope was resolved again without it.
    assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S1"]);
    let station = entities.entity("urn:ngsi-ld:Station:S1").inner();
    assert_eq!(serde_json::to_value(station.scope().as_ref().unwrap()).unwrap(), json!("/L0"));
    assert_eq!(edges(entities.entity("urn:ngsi-ld:Station:S1")), []);
    assert!(matches!(entities.failed.as_slice(), [ExpanderError::Expiry(_)]), "{:?}", entities.failed);
}

#[test]
fn an_entity_whose_scope_fails_only_without_an_entity_left_out_is_left_out_in_the_next_pass() {
    let expander = station_reading_a_failing_operator(
        "",
        r#"depot: {
            id: "urn:ngsi-ld:Depot:{{ station_id }}",
            type: "Depot",
            scope: "{% if ids.operator is defined %}/Linked{% else %}/{{ missing + 1 }}{% endif %}",
        },"#,
    );

    let entities = expander.expand_entities(record(json!({"station_id": "S1", "operator_id": "O1"})));

    assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S1"]);
    assert!(
        matches!(entities.failed.as_slice(), [ExpanderError::Expiry(_), ExpanderError::Scope(_)]),
        "{:?}",
        entities.failed
    );
}

#[test]
fn an_unreadable_expires_at_of_an_entity_resolved_again_is_recorded_once() {
    let expander = station_reading_a_failing_operator(r#"expiresAt: "{{ station_until }}","#, "");

    let entities = expander.expand_entities(record(json!({"station_id": "S1", "operator_id": "O1", "station_until": "tonight"})));

    assert_eq!(entities.urns(), ["urn:ngsi-ld:Station:S1"]);
    assert_eq!(entities.entity("urn:ngsi-ld:Station:S1").inner().expires_at(), &None);
    let unreadable = BatchSink::from(expander.losses.expiries)
        .into_entries()
        .map(|(types, lost)| (types.to_string(), lost.unreadable.example.to_string(), lost.unreadable.occurrences.get()))
        .collect::<Vec<_>>();
    assert_eq!(unreadable, [("Station".to_owned(), "tonight".to_owned(), 1)]);
}

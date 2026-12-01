use crate::template::{input_reading::VARIABLES, resolver::RECORD_VARIABLE, template_input::TemplateInput, template_namespaces::TemplateNamespaces};
use serde_json::Value as JsonValue;
use std::fmt;

/// The field reference whose lone use as an attribute source takes the whole record as the value,
/// under [`TemplateNamespaces::V4`].
const WHOLE_RECORD: &str = "context";

/// The name a template reads the identifiers of the record's entities through, as `{{ ids.<label> }}`.
pub(crate) const IDS: &str = "ids";

/// The name a template reads the item it is rendered for through, as `{{ item }}`.
pub(crate) const ITEM: &str = "item";

/// What nothing reads as: the origin of a path into a namespace the input does not bind.
static NOTHING: JsonValue = JsonValue::Null;

/// What a [`FieldPath`] is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum PathRoot {
    /// The source record.
    Record,
    /// The run variables, for a path written from `vars`.
    Variables,
    /// The identifiers of the record's entities, for a path written from `ids`.
    Ids,
    /// The item the template is rendered for, for a path written from `item`.
    Item,
}

/// A dot-separated path naming a source field, such as `properties.tipo`, a run variable, such as
/// `vars.network`, or, under [`TemplateNamespaces::Entities`], an entity identifier, such as
/// `ids.owner`, or the item, `item`.
///
/// A newtype rather than a bare `String` so a field reference cannot be confused with literal
/// template text or an unrelated string; it owns the navigation logic that reads the value it names
/// out of a [`TemplateInput`]. A path written from a namespace reads that namespace, unless it was
/// reached through `this`, which is always the record.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FieldPath {
    /// What the path is read from.
    root: PathRoot,
    /// The namespaces of the template holding the path.
    namespaces: TemplateNamespaces,
    /// The path as written, its namespace head included when it reads a namespace.
    written: String,
}

impl FieldPath {
    /// Wraps a dot-separated path written as a bare reference in a template compiled under
    /// `namespaces`, such as `properties.name` or `vars.network`: one that starts at the name of a
    /// namespace reads that namespace, any other the record.
    #[must_use]
    pub fn new(path: impl Into<String>, namespaces: TemplateNamespaces) -> FieldPath {
        let written = path.into();
        let head = written.split_once('.').map_or(written.as_str(), |(head, _rest)| head);
        let root = match head {
            VARIABLES => PathRoot::Variables,
            IDS if namespaces.reads_entities() => PathRoot::Ids,
            ITEM if namespaces.reads_entities() => PathRoot::Item,
            _ => PathRoot::Record,
        };
        FieldPath { root, namespaces, written }
    }

    /// Wraps a dot-separated path reached through `this` in a template compiled under
    /// `namespaces`, which always names a record field, even one called `vars`.
    #[must_use]
    pub fn in_record(path: impl Into<String>, namespaces: TemplateNamespaces) -> FieldPath {
        FieldPath {
            root: PathRoot::Record,
            namespaces,
            written: path.into(),
        }
    }

    /// The path as written, its namespace head included when it reads a namespace.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.written
    }

    /// The top-level record key the path starts at, or `None` when it reads a namespace.
    #[must_use]
    pub fn record_key(&self) -> Option<&str> {
        match self.root {
            PathRoot::Record => Some(self.written.split_once('.').map_or(self.written.as_str(), |(head, _rest)| head)),
            PathRoot::Variables | PathRoot::Ids | PathRoot::Item => None,
        }
    }

    /// Whether this is the reference an attribute source writes, alone, to take the whole record as
    /// its value rather than one field of it, which only a mapping format v4 template can.
    #[must_use]
    pub fn is_whole_record(&self) -> bool {
        self.namespaces == TemplateNamespaces::V4 && self.root == PathRoot::Record && self.written == WHOLE_RECORD
    }

    /// Reads the value this path names out of a template input.
    ///
    /// A missing key, or a path that runs through a non-object, yields [`JsonValue::Null`] rather
    /// than an error: absence of a source field is normal for sparse records and is handled
    /// downstream by null-skipping rather than by failing the record.
    #[must_use]
    pub fn read(&self, input: TemplateInput<'_>) -> JsonValue {
        self.lookup(input).cloned().unwrap_or(JsonValue::Null)
    }

    /// The value this path names in a template input, or `None` when it does not have it: a key is
    /// missing, the path runs through a non-object, or it reads a namespace the input does not bind.
    #[must_use]
    pub fn lookup<'a>(&self, input: TemplateInput<'a>) -> Option<&'a JsonValue> {
        let (origin, skipped) = self.origin(input)?;
        self.written
            .split('.')
            .skip(skipped)
            .try_fold(origin, |current, segment| current.as_object()?.get(segment))
    }

    /// The shortest leading part of this path that a template input does not have, or `None` when it
    /// has the whole path.
    ///
    /// For `address.street.name` over a record whose `address` has no `street`, that is
    /// `address.street`. A segment beneath a value that is not an object, null included, is one the
    /// input does not have.
    #[must_use]
    pub fn missing_prefix(&self, input: TemplateInput<'_>) -> Option<FieldPath> {
        let (mut current, skipped) = self.origin(input).unwrap_or((&NOTHING, 0));
        for (end, segment) in self.segment_ends().skip(skipped) {
            match current.as_object().and_then(|fields| fields.get(segment)) {
                Some(value) => current = value,
                None => {
                    return Some(FieldPath {
                        root: self.root,
                        namespaces: self.namespaces,
                        written: self.written[..end].to_string(),
                    });
                }
            }
        }
        None
    }

    /// The last segment of the path: `name` in `address.street.name`.
    #[must_use]
    pub fn last_segment(&self) -> &str {
        self.written.rsplit_once('.').map_or(self.written.as_str(), |(_rest, last)| last)
    }

    /// The value the path is read from, and how many of its leading segments name that value rather
    /// than a key beneath it: the namespace head of a path that reads a namespace. `None` when the
    /// path reads a namespace the input does not bind.
    fn origin<'a>(&self, input: TemplateInput<'a>) -> Option<(&'a JsonValue, usize)> {
        match self.root {
            PathRoot::Record => Some((input.record(), 0)),
            PathRoot::Variables => Some((input.reading().variables(), 1)),
            PathRoot::Ids => input.ids().map(|ids| (ids, 1)),
            PathRoot::Item => input.item().map(|item| (item, 1)),
        }
    }

    /// Each segment of the path with the byte offset just past it.
    fn segment_ends(&self) -> impl Iterator<Item = (usize, &str)> {
        self.written.split('.').scan(0, |start, segment| {
            let end = *start + segment.len();
            *start = end + 1;
            Some((end, segment))
        })
    }
}

/// Displays the path the way a template reads it back, which is how a failure suggests guarding or
/// defaulting it: a record field whose path starts at the name of a namespace is written through
/// `this`, since the bare name reads the namespace. A derive cannot choose that prefix by the root,
/// so this is written by hand.
impl fmt::Display for FieldPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let head = self.written.split('.').next();
        let shadowed =
            self.root == PathRoot::Record && (head == Some(VARIABLES) || (self.namespaces.reads_entities() && (head == Some(IDS) || head == Some(ITEM))));
        if shadowed {
            write!(formatter, "{RECORD_VARIABLE}.{}", self.written)
        } else {
            formatter.write_str(&self.written)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        document::entity_label::EntityLabel,
        template::{
            entity_ids::EntityIds,
            field_path::FieldPath,
            input_reading::InputReading,
            produced_identifiers::ProducedIdentifiers,
            template_input::TemplateInput,
            template_namespaces::TemplateNamespaces,
        },
    };
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value as JsonValue, json};

    /// The reading whose variables `network` and `districts` the run-variable tests read.
    fn variables() -> InputReading {
        let mut variables = Map::new();
        variables.insert("network".to_string(), json!("bikes"));
        variables.insert("districts".to_string(), json!({"first": "Center"}));
        InputReading::new(variables, None)
    }

    #[test]
    fn reads_a_top_level_key() {
        let variables = InputReading::none();

        assert_eq!(
            FieldPath::new("id", TemplateNamespaces::V4).read(TemplateInput::new(&json!({"id": 7}), &variables)),
            json!(7)
        );
    }

    #[test]
    fn walks_a_nested_path() {
        let variables = InputReading::none();
        let data = json!({"properties": {"tipo": "sensor"}});

        assert_eq!(
            FieldPath::new("properties.tipo", TemplateNamespaces::V4).read(TemplateInput::new(&data, &variables)),
            json!("sensor")
        );
    }

    #[test]
    fn a_missing_key_reads_as_null() {
        let variables = InputReading::none();

        assert_eq!(
            FieldPath::new("name", TemplateNamespaces::V4).read(TemplateInput::new(&json!({"id": 7}), &variables)),
            JsonValue::Null
        );
    }

    #[test]
    fn a_path_through_a_non_object_reads_as_null() {
        let variables = InputReading::none();

        assert_eq!(
            FieldPath::new("id.nested", TemplateNamespaces::V4).read(TemplateInput::new(&json!({"id": 7}), &variables)),
            JsonValue::Null
        );
    }

    #[test]
    fn a_nested_object_is_read_whole() {
        let variables = InputReading::none();
        let data = json!({"address": {"city": "Ljubljana"}});

        assert_eq!(
            FieldPath::new("address", TemplateNamespaces::V4).read(TemplateInput::new(&data, &variables)),
            json!({"city": "Ljubljana"})
        );
    }

    #[test]
    fn a_path_from_vars_reads_the_run_variables_and_not_the_record() {
        let variables = variables();
        let data = json!({"vars": {"network": "from the source"}});
        let input = TemplateInput::new(&data, &variables);

        assert_eq!(FieldPath::new("vars.network", TemplateNamespaces::V4).read(input), json!("bikes"));
        assert_eq!(FieldPath::new("vars.districts.first", TemplateNamespaces::V4).read(input), json!("Center"));
        assert_eq!(&FieldPath::new("vars", TemplateNamespaces::V4).read(input), variables.variables());
    }

    #[test]
    fn a_path_through_this_reads_the_record_even_from_vars() {
        let variables = variables();
        let data = json!({"vars": {"network": "from the source"}});

        assert_eq!(
            FieldPath::in_record("vars.network", TemplateNamespaces::V4).read(TemplateInput::new(&data, &variables)),
            json!("from the source")
        );
    }

    #[test]
    fn a_variable_no_level_sets_reads_as_null() {
        let variables = InputReading::none();

        assert_eq!(
            FieldPath::new("vars.network", TemplateNamespaces::V4).read(TemplateInput::new(&json!({}), &variables)),
            JsonValue::Null
        );
    }

    #[test]
    fn the_record_key_is_the_first_segment_and_a_run_variable_has_none() {
        assert_eq!(FieldPath::new("properties.tipo", TemplateNamespaces::V4).record_key(), Some("properties"));
        assert_eq!(FieldPath::new("id", TemplateNamespaces::V4).record_key(), Some("id"));
        assert_eq!(FieldPath::new("vars.network", TemplateNamespaces::V4).record_key(), None);
        assert_eq!(FieldPath::in_record("vars", TemplateNamespaces::V4).record_key(), Some("vars"));
    }

    #[test]
    fn only_the_context_reference_is_the_whole_record() {
        assert!(FieldPath::new("context", TemplateNamespaces::V4).is_whole_record());
        assert!(!FieldPath::new("context.id", TemplateNamespaces::V4).is_whole_record());
    }

    #[test]
    fn a_present_value_is_looked_up_and_a_missing_one_is_none() {
        let variables = InputReading::none();
        let data = json!({"address": {"city": null}, "id": 7});
        let input = TemplateInput::new(&data, &variables);

        assert_eq!(FieldPath::new("address.city", TemplateNamespaces::V4).lookup(input), Some(&JsonValue::Null));
        assert_eq!(FieldPath::new("address.street", TemplateNamespaces::V4).lookup(input), None);
        assert_eq!(FieldPath::new("id.nested", TemplateNamespaces::V4).lookup(input), None);
    }

    #[test]
    fn the_missing_prefix_ends_at_the_first_segment_the_record_lacks() {
        let variables = InputReading::none();
        let data = json!({"address": {"city": {}}, "id": 7, "gone": null});
        let input = TemplateInput::new(&data, &variables);

        assert_eq!(
            FieldPath::new("address.street.name", TemplateNamespaces::V4).missing_prefix(input),
            Some(FieldPath::new("address.street", TemplateNamespaces::V4))
        );
        assert_eq!(
            FieldPath::new("address.city.name", TemplateNamespaces::V4).missing_prefix(input),
            Some(FieldPath::new("address.city.name", TemplateNamespaces::V4))
        );
        assert_eq!(
            FieldPath::new("name", TemplateNamespaces::V4).missing_prefix(input),
            Some(FieldPath::new("name", TemplateNamespaces::V4))
        );
    }

    #[test]
    fn the_missing_prefix_of_a_run_variable_is_read_beneath_vars() {
        let variables = variables();
        let data = json!({});
        let input = TemplateInput::new(&data, &variables);

        assert_eq!(
            FieldPath::new("vars.region", TemplateNamespaces::V4).missing_prefix(input),
            Some(FieldPath::new("vars.region", TemplateNamespaces::V4))
        );
        assert_eq!(
            FieldPath::new("vars.districts.last", TemplateNamespaces::V4).missing_prefix(input),
            Some(FieldPath::new("vars.districts.last", TemplateNamespaces::V4))
        );
        assert_eq!(FieldPath::new("vars.network", TemplateNamespaces::V4).missing_prefix(input), None);
        assert_eq!(FieldPath::new("vars", TemplateNamespaces::V4).missing_prefix(input), None);
    }

    #[test]
    fn a_segment_beneath_a_non_object_is_missing() {
        let variables = InputReading::none();
        let data = json!({"id": 7, "gone": null});
        let input = TemplateInput::new(&data, &variables);

        assert_eq!(
            FieldPath::new("id.nested", TemplateNamespaces::V4).missing_prefix(input),
            Some(FieldPath::new("id.nested", TemplateNamespaces::V4))
        );
        assert_eq!(
            FieldPath::new("gone.nested.deeper", TemplateNamespaces::V4).missing_prefix(input),
            Some(FieldPath::new("gone.nested", TemplateNamespaces::V4))
        );
    }

    #[test]
    fn a_path_the_record_has_has_no_missing_prefix_even_when_its_value_is_null() {
        let variables = InputReading::none();
        let data = json!({"address": {"city": null}});
        let input = TemplateInput::new(&data, &variables);

        assert_eq!(FieldPath::new("address.city", TemplateNamespaces::V4).missing_prefix(input), None);
        assert_eq!(FieldPath::new("address", TemplateNamespaces::V4).missing_prefix(input), None);
    }

    #[test]
    fn the_last_segment_is_the_name_after_the_last_dot() {
        assert_eq!(FieldPath::new("address.street.name", TemplateNamespaces::V4).last_segment(), "name");
        assert_eq!(FieldPath::new("id", TemplateNamespaces::V4).last_segment(), "id");
    }

    #[test]
    fn displays_as_its_path() {
        assert_eq!(FieldPath::new("properties.tipo", TemplateNamespaces::V4).to_string(), "properties.tipo");
        assert_eq!(FieldPath::new("vars.network", TemplateNamespaces::V4).to_string(), "vars.network");
    }

    #[test]
    fn a_record_field_called_vars_displays_through_this() {
        assert_eq!(FieldPath::in_record("vars.network", TemplateNamespaces::V4).to_string(), "this.vars.network");
        assert_eq!(FieldPath::in_record("variant", TemplateNamespaces::V4).to_string(), "variant");
    }

    #[test]
    fn under_the_entities_namespaces_ids_and_item_read_their_namespace() {
        let variables = InputReading::none();
        let data = json!({"ids": "a field", "item": "another field"});
        let owner = EntityLabel::new("owner").unwrap();
        let id: NgsiLdUri = "urn:ngsi-ld:Organization:O1".parse().unwrap();
        let ids = EntityIds::new([(&owner, ProducedIdentifiers::One(&id))]);
        let item = json!({"code": "SI"});
        let input = TemplateInput::new(&data, &variables).with_ids(&ids).with_item(&item);

        assert_eq!(
            FieldPath::new("ids.owner", TemplateNamespaces::Entities).read(input),
            json!("urn:ngsi-ld:Organization:O1")
        );
        assert_eq!(FieldPath::new("item.code", TemplateNamespaces::Entities).read(input), json!("SI"));
        assert_eq!(FieldPath::new("item", TemplateNamespaces::Entities).read(input), item);
        assert_eq!(FieldPath::new("ids.owner", TemplateNamespaces::Entities).record_key(), None);
    }

    #[test]
    fn under_the_v4_namespaces_ids_and_item_read_record_fields() {
        let variables = InputReading::none();
        let data = json!({"ids": "a field", "item": "another field"});
        let input = TemplateInput::new(&data, &variables);

        assert_eq!(FieldPath::new("ids", TemplateNamespaces::V4).read(input), json!("a field"));
        assert_eq!(FieldPath::new("item", TemplateNamespaces::V4).read(input), json!("another field"));
        assert_eq!(FieldPath::new("ids", TemplateNamespaces::V4).record_key(), Some("ids"));
    }

    #[test]
    fn a_namespace_the_input_does_not_bind_reads_nothing() {
        let variables = InputReading::none();
        let data = json!({});
        let input = TemplateInput::new(&data, &variables);

        assert_eq!(FieldPath::new("ids.owner", TemplateNamespaces::Entities).lookup(input), None);
        assert_eq!(FieldPath::new("item", TemplateNamespaces::Entities).lookup(input), None);
    }

    #[test]
    fn only_a_v4_template_reads_the_context_reference_as_the_whole_record() {
        assert!(FieldPath::new("context", TemplateNamespaces::V4).is_whole_record());
        assert!(!FieldPath::new("context", TemplateNamespaces::Entities).is_whole_record());
    }

    #[test]
    fn a_record_field_called_ids_displays_through_this_under_the_entities_namespaces() {
        assert_eq!(FieldPath::in_record("ids", TemplateNamespaces::Entities).to_string(), "this.ids");
        assert_eq!(FieldPath::in_record("ids", TemplateNamespaces::V4).to_string(), "ids");
    }
}

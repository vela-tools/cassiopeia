use cassiopeia_time_zone::iana_time_zone::IanaTimeZone;
use jiff::tz::TimeZone;
use serde_json::{Map, Value as JsonValue};
use std::sync::Arc;

/// The name a template reads the run variables through, as `{{ vars.NAME }}`.
pub(crate) const VARIABLES: &str = "vars";

/// What one input's records are read with besides the records themselves: the run variables a
/// mapping reads as `{{ vars.NAME }}`, and the zone the input writes a time without one in.
///
/// Both travel beside each record rather than inside it, so a template that reaches the whole
/// record, `{{ context }}` or `this`, sees only the fields the source holds, and a source field that
/// happens to be called `vars` is not overwritten. Every record of an input shares one reading, so a
/// clone only bumps a reference count.
#[derive(Debug, Clone, PartialEq)]
pub struct InputReading(Arc<Reading>);

/// What an [`InputReading`] shares among the records of its input.
#[derive(Debug, PartialEq)]
struct Reading {
    /// The run variables, as one JSON object.
    variables: JsonValue,
    /// The zone a time the input writes without one is in, when the input states one.
    zone: Option<IanaTimeZone>,
}

impl InputReading {
    /// What an input's records are read with: its run variables, and the zone it states its times
    /// are written in, if any.
    #[must_use]
    pub fn new(variables: Map<String, JsonValue>, zone: Option<IanaTimeZone>) -> InputReading {
        InputReading(Arc::new(Reading {
            variables: JsonValue::Object(variables),
            zone,
        }))
    }

    /// No variables and no zone, for records whose input states neither.
    #[must_use]
    pub fn none() -> InputReading {
        InputReading::new(Map::new(), None)
    }

    /// The run variables as one JSON object, which `{{ vars }}` reads whole.
    #[must_use]
    pub fn variables(&self) -> &JsonValue {
        &self.0.variables
    }

    /// The zone a time the input writes without an offset or zone of its own is in, when the input
    /// states one.
    #[must_use]
    pub fn zone(&self) -> Option<&TimeZone> {
        self.0.zone.as_ref().map(IanaTimeZone::zone)
    }

    /// The address of the shared reading, which identifies it, and every clone of it, for as long as
    /// one of them is alive.
    #[must_use]
    pub fn address(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }
}

#[cfg(test)]
mod tests {
    use crate::template::input_reading::InputReading;
    use cassiopeia_time_zone::iana_time_zone::IanaTimeZone;
    use pretty_assertions::{assert_eq, assert_ne};
    use serde_json::{Map, json};

    #[test]
    fn the_variables_read_as_one_object() {
        let mut variables = Map::new();
        variables.insert("network".to_string(), json!("bikes"));

        assert_eq!(InputReading::new(variables, None).variables(), &json!({"network": "bikes"}));
        assert_eq!(InputReading::none().variables(), &json!({}));
    }

    #[test]
    fn the_zone_is_the_one_the_input_states() {
        let vienna = IanaTimeZone::named("Europe/Vienna").unwrap();

        assert_eq!(InputReading::new(Map::new(), Some(vienna.clone())).zone(), Some(vienna.zone()));
        assert_eq!(InputReading::none().zone(), None);
    }

    #[test]
    fn a_clone_shares_the_address_of_its_original() {
        let reading = InputReading::none();

        assert_eq!(reading.clone().address(), reading.address());
        assert_ne!(InputReading::none().address(), reading.address());
    }

    #[test]
    fn two_readings_are_equal_only_with_equal_variables_and_zones() {
        let vienna = IanaTimeZone::named("Europe/Vienna").unwrap();

        assert_eq!(InputReading::none(), InputReading::none());
        assert_ne!(InputReading::new(Map::new(), Some(vienna)), InputReading::none());
    }
}

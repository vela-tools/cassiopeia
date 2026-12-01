use crate::unknown_time_zone::UnknownTimeZone;
use derive_more::Display;
use jiff::tz::{self, TimeZone};
use serde::{Deserialize, Serialize};

/// A time zone of the IANA Time Zone Database, such as `Europe/Vienna`, read by its name.
///
/// The name is looked up in the copy of the database Cassiopeia bundles, so a zone reads the same on
/// every host. The lookup ignores case, and the zone is named as the database names it. A fixed
/// offset such as `+01:00`, or a POSIX `TZ` string, names no zone of the database and is refused.
#[derive(Debug, Clone, PartialEq, Eq, Display, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
#[display("{name}")]
pub struct IanaTimeZone {
    /// The name the database gives the zone.
    name: Box<str>,
    /// The zone's rules: its offsets from UTC and when each holds.
    zone: TimeZone,
}

impl IanaTimeZone {
    /// The zone of the database named `name`.
    ///
    /// # Errors
    /// Returns [`UnknownTimeZone`] when the database has no zone of that name.
    pub fn named(name: &str) -> Result<IanaTimeZone, UnknownTimeZone> {
        let zone = tz::db().get(name).map_err(|_| UnknownTimeZone { name: Box::from(name) })?;
        let name = Box::from(zone.iana_name().unwrap_or(name));
        Ok(IanaTimeZone { name, zone })
    }

    /// The name the database gives the zone.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The zone's rules, which resolve a local time to an instant.
    #[must_use]
    pub const fn zone(&self) -> &TimeZone {
        &self.zone
    }
}

impl TryFrom<String> for IanaTimeZone {
    type Error = UnknownTimeZone;

    fn try_from(name: String) -> Result<IanaTimeZone, UnknownTimeZone> {
        IanaTimeZone::named(&name)
    }
}

impl From<IanaTimeZone> for String {
    fn from(zone: IanaTimeZone) -> String {
        zone.name.into_string()
    }
}

#[cfg(test)]
mod tests {
    use crate::{iana_time_zone::IanaTimeZone, unknown_time_zone::UnknownTimeZone};
    use jiff::civil::date;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn a_zone_of_the_database_is_read_by_its_name() {
        let vienna = IanaTimeZone::named("Europe/Vienna").unwrap();

        assert_eq!(vienna.name(), "Europe/Vienna");
        assert_eq!(vienna.to_string(), "Europe/Vienna");
        assert_eq!(IanaTimeZone::named("UTC").unwrap().name(), "UTC");
    }

    #[test]
    fn the_zone_resolves_a_local_time_through_its_rules() {
        let vienna = IanaTimeZone::named("Europe/Vienna").unwrap();
        let summer = vienna.zone().to_ambiguous_timestamp(date(2026, 7, 6).at(22, 30, 0, 0)).compatible().unwrap();

        assert_eq!(summer.to_string(), "2026-07-06T20:30:00Z");
    }

    #[test]
    fn a_name_is_read_whatever_its_case_and_named_as_the_database_names_it() {
        assert_eq!(IanaTimeZone::named("europe/vienna").unwrap().name(), "Europe/Vienna");
    }

    #[test]
    fn a_name_the_database_lacks_and_a_fixed_offset_are_refused() {
        for name in ["Europe/Wien", "+01:00", "CET-1CEST,M3.5.0,M10.5.0/3", ""] {
            assert_eq!(IanaTimeZone::named(name), Err(UnknownTimeZone { name: Box::from(name) }), "{name}");
        }
    }

    #[test]
    fn a_zone_reads_and_writes_as_its_name() {
        let zone: IanaTimeZone = serde_json::from_value(json!("Europe/Vienna")).unwrap();

        assert_eq!(serde_json::to_value(&zone).unwrap(), json!("Europe/Vienna"));
        assert!(serde_json::from_value::<IanaTimeZone>(json!("Europe/Wien")).is_err());
    }
}

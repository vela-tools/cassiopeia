use thiserror::Error;

/// A name that names no zone of the IANA Time Zone Database.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("`{name}` is no time zone of the IANA Time Zone Database")]
pub struct UnknownTimeZone {
    /// The name, as it was written.
    pub name: Box<str>,
}

#[cfg(test)]
mod tests {
    use crate::unknown_time_zone::UnknownTimeZone;
    use pretty_assertions::assert_eq;

    #[test]
    fn an_unknown_zone_is_named_in_the_message() {
        let unknown = UnknownTimeZone {
            name: Box::from("Europe/Wien"),
        };

        assert_eq!(unknown.to_string(), "`Europe/Wien` is no time zone of the IANA Time Zone Database");
    }
}

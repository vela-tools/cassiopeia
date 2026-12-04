use strum::Display;

/// A read that sends the state of everything it selects every cycle, whether it changed or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
#[strum(serialize_all = "kebab-case")]
pub enum StateRead {
    /// A SensorThings read of the newest reading of every data stream.
    Latest,
    /// An NGSI-v2 read of every entity.
    Current,
}

#[cfg(test)]
mod tests {
    use crate::state_read::StateRead;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_state_read_is_named_as_a_manifest_names_it() {
        assert_eq!(StateRead::Latest.to_string(), "latest");
        assert_eq!(StateRead::Current.to_string(), "current");
    }
}

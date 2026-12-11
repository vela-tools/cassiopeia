use strum::{Display, EnumCount, EnumIter, EnumMessage};

/// Why collecting a source from a server went other than asked: a failure of the input, or what
/// the run carried on past.
#[derive(Clone, Copy, Debug, Display, EnumCount, EnumIter, EnumMessage, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[strum(serialize_all = "kebab-case")]
pub enum CollectCode {
    /// A collection limit stopped a read before it collected all it was asked for, so the cycle went
    /// on with what it had collected.
    LimitReached,
    /// A range read's range held no reading in its cycle, so the read requested nothing.
    RangeEmpty,
    /// A server no longer lists data streams, Datastreams or `MultiDatastreams`, an incremental read's
    /// cursor keeps a position for, so the cycle read nothing of them and kept their positions.
    DatastreamsMissing,
    /// A server holds `MultiDatastreams` an input reads none of, because its `multiDatastreams`
    /// setting selects none.
    MultiDatastreamsUnread,
    /// A server served Observations without the `FeatureOfInterest` a read that asked for features
    /// of interest expanded, so their readings have no `featureOfInterest`.
    FeaturesOfInterestUnserved,
    /// A broker served entities without a time a read can seek from, a creation time for a current
    /// read or a modification time for an incremental one, so the read wrote them and remembered each
    /// until it ended.
    EntitiesUndated,
    /// A broker served entities without the service path they are stored under to a read of several
    /// paths, so the read identified each by its id and type alone.
    ServicePathsUnreported,
    /// An incremental read's selection differs from the one its cursor recorded, so the read ignored
    /// the cursor's position, started again at its initial point, or from nothing without one, and
    /// replaces the position.
    CursorSelectionChanged,
    /// A server answered with a body larger than the most an input may read, so the read stopped at
    /// the maximum and the input failed.
    BodyTooLarge,
}

#[cfg(test)]
mod tests {
    use crate::code::collect_code::CollectCode;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_collect_code_renders_a_kebab_case_token() {
        assert_eq!(CollectCode::LimitReached.to_string(), "limit-reached");
        assert_eq!(CollectCode::RangeEmpty.to_string(), "range-empty");
        assert_eq!(CollectCode::DatastreamsMissing.to_string(), "datastreams-missing");
        assert_eq!(CollectCode::MultiDatastreamsUnread.to_string(), "multi-datastreams-unread");
        assert_eq!(CollectCode::FeaturesOfInterestUnserved.to_string(), "features-of-interest-unserved");
        assert_eq!(CollectCode::EntitiesUndated.to_string(), "entities-undated");
        assert_eq!(CollectCode::ServicePathsUnreported.to_string(), "service-paths-unreported");
        assert_eq!(CollectCode::CursorSelectionChanged.to_string(), "cursor-selection-changed");
        assert_eq!(CollectCode::BodyTooLarge.to_string(), "body-too-large");
    }
}

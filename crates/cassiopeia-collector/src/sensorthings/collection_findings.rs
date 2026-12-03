use crate::{
    limit_reached::LimitReached,
    sensorthings::{
        datastreams_missing::DatastreamsMissing,
        features_of_interest_unserved::FeaturesOfInterestUnserved,
        multi_datastreams_unread::MultiDatastreamsUnread,
        range_empty::RangeEmpty,
    },
};

/// What a read of a SensorThings API server found that the run carries on past, for the run to
/// report once collection has ended.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SensorThingsFindings {
    /// The collection limits that stopped a read, one per source and limit.
    limits_reached: Vec<LimitReached>,
    /// The range reads whose range held no reading.
    empty_ranges: Vec<RangeEmpty>,
    /// The incremental reads whose server no longer lists data streams their cursor keeps a
    /// position for.
    missing_datastreams: Vec<DatastreamsMissing>,
    /// The servers that hold `MultiDatastreams` their input reads none of.
    unread_multi_datastreams: Vec<MultiDatastreamsUnread>,
    /// The reads that asked for features of interest and wrote Observations their server served
    /// without one.
    unserved_features_of_interest: Vec<FeaturesOfInterestUnserved>,
}

impl SensorThingsFindings {
    /// The collection limits that stopped a read, one per source and limit.
    #[must_use]
    pub fn limits_reached(&self) -> &[LimitReached] {
        &self.limits_reached
    }

    /// The range reads whose range held no reading.
    #[must_use]
    pub fn empty_ranges(&self) -> &[RangeEmpty] {
        &self.empty_ranges
    }

    /// The incremental reads whose server no longer lists data streams their cursor keeps a
    /// position for.
    #[must_use]
    pub fn missing_datastreams(&self) -> &[DatastreamsMissing] {
        &self.missing_datastreams
    }

    /// The servers that hold `MultiDatastreams` their input reads none of.
    #[must_use]
    pub fn unread_multi_datastreams(&self) -> &[MultiDatastreamsUnread] {
        &self.unread_multi_datastreams
    }

    /// The reads that asked for features of interest and wrote Observations their server served
    /// without one.
    #[must_use]
    pub fn unserved_features_of_interest(&self) -> &[FeaturesOfInterestUnserved] {
        &self.unserved_features_of_interest
    }

    /// Records that a collection limit stopped a read, unless the same limit already stopped a read
    /// of the same source: a range read follows each data stream on its own, and one limit that stops
    /// several of them is one thing to report.
    pub fn limit_reached(&mut self, limit: LimitReached) {
        if !self
            .limits_reached
            .iter()
            .any(|reached| reached.source() == limit.source() && reached.limit() == limit.limit())
        {
            self.limits_reached.push(limit);
        }
    }

    /// Records that a range read's range held no reading.
    pub fn range_empty(&mut self, range: RangeEmpty) {
        self.empty_ranges.push(range);
    }

    /// Records that an incremental read's server no longer lists data streams its cursor keeps a
    /// position for.
    pub fn datastreams_missing(&mut self, missing: DatastreamsMissing) {
        self.missing_datastreams.push(missing);
    }

    /// Records that a server holds `MultiDatastreams` its input reads none of.
    pub fn multi_datastreams_unread(&mut self, unread: MultiDatastreamsUnread) {
        self.unread_multi_datastreams.push(unread);
    }

    /// Records that a read that asked for features of interest wrote Observations its server served
    /// without one.
    pub fn features_of_interest_unserved(&mut self, unserved: FeaturesOfInterestUnserved) {
        self.unserved_features_of_interest.push(unserved);
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        limit_reached::{CollectLimit, LimitReached},
        sensorthings::collection_findings::SensorThingsFindings,
    };
    use cassiopeia_common::masked_url::MaskedUrl;
    use cassiopeia_paged_read::page_limit::PageLimit;
    use cassiopeia_sensorthings::settings::collect_limits::ObservationLimit;
    use pretty_assertions::assert_eq;
    use url::Url;

    fn reached(root: &str, limit: CollectLimit, next: &str) -> LimitReached {
        LimitReached::new(MaskedUrl::plain(Url::parse(root).unwrap()), limit, Url::parse(next).unwrap())
    }

    #[test]
    fn a_limit_that_stops_several_reads_of_one_server_is_recorded_once() {
        let pages = CollectLimit::Pages(PageLimit::try_from(1).unwrap());
        let observations = CollectLimit::Observations(ObservationLimit::try_from(5).unwrap());
        let mut findings = SensorThingsFindings::default();

        findings.limit_reached(reached(
            "https://h.example/v1.1",
            pages,
            "https://h.example/v1.1/Datastreams(1)/Observations?$skip=1",
        ));
        findings.limit_reached(reached(
            "https://h.example/v1.1",
            pages,
            "https://h.example/v1.1/Datastreams(2)/Observations?$skip=1",
        ));
        findings.limit_reached(reached(
            "https://h.example/v1.1",
            observations,
            "https://h.example/v1.1/Datastreams(3)/Observations",
        ));
        findings.limit_reached(reached("https://other.example/v1.1", pages, "https://other.example/v1.1/Datastreams?$skip=1"));

        let recorded: Vec<(&str, CollectLimit, &str)> = findings
            .limits_reached()
            .iter()
            .map(|limit| (limit.source().url().as_str(), limit.limit(), limit.next().as_str()))
            .collect();
        assert_eq!(
            recorded,
            [
                ("https://h.example/v1.1", pages, "https://h.example/v1.1/Datastreams(1)/Observations?$skip=1"),
                ("https://h.example/v1.1", observations, "https://h.example/v1.1/Datastreams(3)/Observations"),
                ("https://other.example/v1.1", pages, "https://other.example/v1.1/Datastreams?$skip=1"),
            ]
        );
    }
}

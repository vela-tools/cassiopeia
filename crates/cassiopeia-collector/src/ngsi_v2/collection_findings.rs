use crate::ngsi_v2::{entities_undated::EntitiesUndated, service_paths_unreported::ServicePathsUnreported};

/// What a read of an NGSI-v2 broker found that the run carries on past, for the run to report once
/// collection has ended.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct NgsiV2Findings {
    /// The entities the read wrote without a creation time it can seek from, if it wrote any.
    entities_undated: Option<EntitiesUndated>,
    /// The entities a read of several service paths wrote without their path, if it wrote any.
    service_paths_unreported: Option<ServicePathsUnreported>,
}

impl NgsiV2Findings {
    /// The findings of a read that wrote `entities_undated` and `service_paths_unreported`.
    #[must_use]
    pub const fn new(entities_undated: Option<EntitiesUndated>, service_paths_unreported: Option<ServicePathsUnreported>) -> NgsiV2Findings {
        NgsiV2Findings {
            entities_undated,
            service_paths_unreported,
        }
    }

    // The findings are written by hand: a derived getter would return `&Option<T>`, while a reader
    // wants `Option<&T>`.

    /// The entities the read wrote without a creation time it can seek from, if it wrote any.
    #[must_use]
    pub const fn entities_undated(&self) -> Option<&EntitiesUndated> {
        self.entities_undated.as_ref()
    }

    /// The entities a read of several service paths wrote without their path, if it wrote any.
    #[must_use]
    pub const fn service_paths_unreported(&self) -> Option<&ServicePathsUnreported> {
        self.service_paths_unreported.as_ref()
    }
}

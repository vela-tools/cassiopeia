use crate::{
    limit_reached::LimitReached,
    ngsi_v2::{cursor_selection_changed::CursorSelectionChanged, entities_undated::EntitiesUndated, service_paths_unreported::ServicePathsUnreported},
};
use typed_builder::TypedBuilder;

/// What a read of an NGSI-v2 broker found that the run carries on past, for the run to report once
/// collection has ended.
///
/// The builder sets each finding from the finding, or from an `Option` through its `maybe_` setter,
/// and leaves out every finding it is not given.
#[derive(Debug, Default, PartialEq, Eq, TypedBuilder)]
pub struct NgsiV2Findings {
    /// The collection limit that stopped the read, if one did. A read stops at the first limit it
    /// meets, so it records one at most.
    #[builder(default, setter(strip_option(fallback_prefix = "maybe_")))]
    limit_reached: Option<LimitReached>,
    /// The selection that differs from the one the read's cursor recorded, if it does.
    #[builder(default, setter(strip_option(fallback_prefix = "maybe_")))]
    cursor_selection_changed: Option<CursorSelectionChanged>,
    /// The entities the read wrote without a time it can seek from, if it wrote any.
    #[builder(default, setter(strip_option(fallback_prefix = "maybe_")))]
    entities_undated: Option<EntitiesUndated>,
    /// The entities a read of several service paths wrote without their path, if it wrote any.
    #[builder(default, setter(strip_option(fallback_prefix = "maybe_")))]
    service_paths_unreported: Option<ServicePathsUnreported>,
}

impl NgsiV2Findings {
    // The findings are written by hand: a derived getter would return `&Option<T>`, while a reader
    // wants `Option<&T>`.

    /// The collection limit that stopped the read, if one did.
    #[must_use]
    pub const fn limit_reached(&self) -> Option<&LimitReached> {
        self.limit_reached.as_ref()
    }

    /// The selection that differs from the one the read's cursor recorded, if it does.
    #[must_use]
    pub const fn cursor_selection_changed(&self) -> Option<&CursorSelectionChanged> {
        self.cursor_selection_changed.as_ref()
    }

    /// The entities the read wrote without a time it can seek from, if it wrote any.
    #[must_use]
    pub const fn entities_undated(&self) -> Option<&EntitiesUndated> {
        self.entities_undated.as_ref()
    }

    /// The entities a read of several service paths wrote without their path, if it wrote any.
    #[must_use]
    pub const fn service_paths_unreported(&self) -> Option<&ServicePathsUnreported> {
        self.service_paths_unreported.as_ref()
    }

    /// These findings, and that the read's selection differs from the one its cursor recorded, as
    /// `changed` says.
    #[must_use]
    pub(crate) fn with_cursor_selection_changed(self, changed: CursorSelectionChanged) -> NgsiV2Findings {
        NgsiV2Findings {
            cursor_selection_changed: Some(changed),
            ..self
        }
    }
}

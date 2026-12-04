use crate::{
    api_root::ApiRoot,
    snapshot::{error::SnapshotError, read_kind::ReadKind},
    tenancy::{service_paths::ServicePaths, tenant::Tenant},
};
use cassiopeia_json_lines::versioned_format::{FormatKey, FormatVersion, VersionedFormat};
use chrono::{DateTime, Utc};
use getset::{CopyGetters, Getters};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;

/// The snapshot format this crate writes and reads: the header's `ngsiV2Snapshot` member names the
/// format, and so tells a snapshot from any other JSON line, and holds the version.
pub const SNAPSHOT_FORMAT: VersionedFormat = VersionedFormat::new(FormatKey::new("ngsiV2Snapshot"), FormatVersion::new(1));

/// A header as a snapshot starts with, quoted where a file lacks one.
pub const EXPECTED_HEADER: &str = r#"{"ngsiV2Snapshot":1,"apiRoot":"https://orion.example.org/v2","tenant":"smartcity","servicePaths":["/Madrid/#"],"read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#;

/// Line 1 of a snapshot: which broker the entities were read from, in which tenant and service paths,
/// how, and when.
#[derive(Debug, Clone, PartialEq, Eq, Getters, CopyGetters, TypedBuilder, Serialize, Deserialize)]
#[serde(try_from = "HeaderLine", into = "HeaderLine")]
pub struct SnapshotHeader {
    /// The API root the entities were read from.
    #[getset(get = "pub")]
    api_root: ApiRoot,
    /// The tenant the read named, if it named one. The builder sets it from a tenant, or from an
    /// `Option` through `maybe_tenant`.
    #[builder(default, setter(strip_option(fallback_prefix = "maybe_")))]
    tenant: Option<Tenant>,
    /// The service paths the read named, if it named any. The builder sets them from paths, or from
    /// an `Option` through `maybe_service_paths`.
    #[builder(default, setter(strip_option(fallback_prefix = "maybe_")))]
    service_paths: Option<ServicePaths>,
    /// Which entities the read took.
    #[getset(get_copy = "pub")]
    read: ReadKind,
    /// When the read started.
    #[getset(get_copy = "pub")]
    collected_at: DateTime<Utc>,
}

/// The header as it is written: the snapshot format is stated beside the members, so a reader of the
/// file can tell a snapshot from any other JSON line.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HeaderLine {
    ngsi_v2_snapshot: FormatVersion,
    api_root: ApiRoot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tenant: Option<Tenant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    service_paths: Option<ServicePaths>,
    read: ReadKind,
    collected_at: DateTime<Utc>,
}

/// Why a header line is still no header of the format this crate reads.
#[derive(Debug, Error)]
#[error("snapshot version {0} is not supported")]
struct UnsupportedFormat(FormatVersion);

impl SnapshotHeader {
    // The tenant and the service paths are written by hand: a derived getter would return
    // `&Option<T>`, while a reader wants `Option<&T>`.

    /// The tenant the read named, if it named one.
    #[must_use]
    pub const fn tenant(&self) -> Option<&Tenant> {
        self.tenant.as_ref()
    }

    /// The service paths the read named, if it named any.
    #[must_use]
    pub const fn service_paths(&self) -> Option<&ServicePaths> {
        self.service_paths.as_ref()
    }

    /// Reads the header from the text of a snapshot's first line.
    ///
    /// # Errors
    ///
    /// Returns [`SnapshotError::MissingHeader`] when the line is no JSON object naming a snapshot
    /// format, [`SnapshotError::UnsupportedVersion`] when it names another format than
    /// [`SNAPSHOT_FORMAT`], and [`SnapshotError::Malformed`] when its members are no header's, a
    /// member named twice included.
    pub fn from_line(line: &str) -> Result<SnapshotHeader, SnapshotError> {
        Ok(SNAPSHOT_FORMAT.read_header(line)?)
    }

    /// Whether the text of a first line names the snapshot format: it is a JSON object with the
    /// `ngsiV2Snapshot` member at its top level.
    ///
    /// The line need not be a header Cassiopeia reads, so a file of another version, or with members
    /// that do not read, still names the format, and the ingestor then names what is wrong.
    #[must_use]
    pub fn names_format(line: &str) -> bool {
        SNAPSHOT_FORMAT.names_format(line)
    }
}

// Not derivable: the written line states the snapshot format, which the header holds by being one.
impl From<SnapshotHeader> for HeaderLine {
    fn from(header: SnapshotHeader) -> HeaderLine {
        HeaderLine {
            ngsi_v2_snapshot: SNAPSHOT_FORMAT.version(),
            api_root: header.api_root,
            tenant: header.tenant,
            service_paths: header.service_paths,
            read: header.read,
            collected_at: header.collected_at,
        }
    }
}

impl TryFrom<HeaderLine> for SnapshotHeader {
    type Error = UnsupportedFormat;

    fn try_from(line: HeaderLine) -> Result<SnapshotHeader, UnsupportedFormat> {
        if line.ngsi_v2_snapshot != SNAPSHOT_FORMAT.version() {
            return Err(UnsupportedFormat(line.ngsi_v2_snapshot));
        }
        Ok(SnapshotHeader {
            api_root: line.api_root,
            tenant: line.tenant,
            service_paths: line.service_paths,
            read: line.read,
            collected_at: line.collected_at,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        api_root::ApiRoot,
        snapshot::{
            error::SnapshotError,
            header::{EXPECTED_HEADER, SnapshotHeader},
            read_kind::ReadKind,
        },
        tenancy::{service_path::ServicePath, service_paths::ServicePaths, tenant::Tenant},
    };
    use chrono::{TimeZone, Utc};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use url::Url;

    fn root() -> ApiRoot {
        ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap()
    }

    fn tenanted() -> SnapshotHeader {
        SnapshotHeader::builder()
            .api_root(root())
            .tenant(Tenant::try_from("smartcity".to_owned()).unwrap())
            .service_paths(ServicePaths::try_from(vec![ServicePath::try_from("/Madrid/#".to_owned()).unwrap()]).unwrap())
            .read(ReadKind::Current)
            .collected_at(Utc.with_ymd_and_hms(2026, 12, 2, 10, 0, 0).unwrap())
            .build()
    }

    fn untenanted() -> SnapshotHeader {
        SnapshotHeader::builder()
            .api_root(root())
            .read(ReadKind::Incremental)
            .collected_at(Utc.with_ymd_and_hms(2026, 12, 2, 10, 0, 0).unwrap())
            .build()
    }

    #[test]
    fn the_snapshot_header_is_written_exactly() {
        assert_eq!(
            serde_json::to_string(&tenanted()).unwrap(),
            r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example/v2","tenant":"smartcity","servicePaths":["/Madrid/#"],"read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#
        );
    }

    #[test]
    fn a_header_without_tenancy_leaves_both_members_out() {
        assert_eq!(
            serde_json::to_string(&untenanted()).unwrap(),
            r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example/v2","read":"incremental","collectedAt":"2026-12-02T10:00:00Z"}"#
        );
    }

    #[test]
    fn a_written_header_is_read_back() {
        for header in [tenanted(), untenanted()] {
            let written = serde_json::to_string(&header).unwrap();

            assert_eq!(SnapshotHeader::from_line(&written).unwrap(), header);
        }
    }

    #[test]
    fn the_expected_header_quoted_in_errors_is_a_header() {
        let header = SnapshotHeader::from_line(EXPECTED_HEADER).unwrap();

        assert_eq!(header.read(), ReadKind::Current);
        assert_eq!(header.tenant().map(Tenant::as_str), Some("smartcity"));
    }

    #[test]
    fn a_line_without_the_format_key_is_no_header() {
        for line in [r#"[{"id":"a","type":"T"}]"#, r#"{"entity":{}}"#, "not json", ""] {
            assert!(matches!(SnapshotHeader::from_line(line), Err(SnapshotError::MissingHeader)), "{line}");
        }
    }

    #[test]
    fn a_line_that_names_the_format_only_nested_is_no_header() {
        for line in [r#"{"meta":{"ngsiV2Snapshot":1}}"#, r#"[{"ngsiV2Snapshot":1}]"#] {
            assert!(matches!(SnapshotHeader::from_line(line), Err(SnapshotError::MissingHeader)), "{line}");
            assert!(!SnapshotHeader::names_format(line), "{line}");
        }
    }

    #[test]
    fn a_line_names_the_format_by_its_top_level_member_whatever_its_other_members_are() {
        for line in [
            r#"{"ngsiV2Snapshot":1}"#,
            r#"{"ngsiV2Snapshot":2}"#,
            r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example/v1","token":"x"}"#,
        ] {
            assert!(SnapshotHeader::names_format(line), "{line}");
        }
    }

    #[test]
    fn a_header_that_names_a_member_twice_is_malformed_at_line_one() {
        let line = r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example/v2","tenant":"a","tenant":"b","read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#;

        let error = SnapshotHeader::from_line(line).unwrap_err();

        assert!(matches!(&error, SnapshotError::Malformed { line, .. } if line.get() == 1), "{error}");
    }

    #[test]
    fn another_snapshot_format_is_unsupported() {
        let error = SnapshotHeader::from_line(r#"{"ngsiV2Snapshot":2}"#).unwrap_err();

        assert!(matches!(error, SnapshotError::UnsupportedVersion { found } if found == json!(2)));
    }

    #[test]
    fn a_header_read_directly_refuses_another_snapshot_format() {
        let line = r#"{"ngsiV2Snapshot":2,"apiRoot":"https://h.example/v2","read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#;

        let error = serde_json::from_str::<SnapshotHeader>(line).unwrap_err();

        assert!(error.to_string().contains("snapshot version 2 is not supported"), "{error}");
    }

    #[test]
    fn a_header_whose_members_do_not_read_is_malformed_at_line_one() {
        let lines = [
            r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example/v1","read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#,
            r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example/v2","tenant":"Smart","read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#,
            r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example/v2","servicePaths":["Madrid"],"read":"current","collectedAt":"2026-12-02T10:00:00Z"}"#,
            r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example/v2","read":"latest","collectedAt":"2026-12-02T10:00:00Z"}"#,
            r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example/v2","read":"current","collectedAt":"2026-12-02T10:00:00Z","token":"x"}"#,
            r#"{"ngsiV2Snapshot":1,"apiRoot":"https://h.example/v2","read":"current"}"#,
        ];

        for line in lines {
            assert!(
                matches!(SnapshotHeader::from_line(line), Err(SnapshotError::Malformed { line, .. }) if line.get() == 1),
                "{line}"
            );
        }
    }
}

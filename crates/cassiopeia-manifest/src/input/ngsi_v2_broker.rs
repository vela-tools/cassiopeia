use crate::error::ManifestError;
use cassiopeia_common::{format::DataFormat, input::Input, request_header::RequestHeaders};
use cassiopeia_ngsi_v2::{
    api_root::ApiRoot,
    broker::NgsiV2Broker,
    settings::ngsi_v2_settings::NgsiV2Settings,
    snapshot::writer::SnapshotWriter,
    tenancy::tenancy_header::TenancyHeader,
};
use chrono::DateTime;
use std::io;

/// The NGSI-v2 broker a `format: "ngsi-v2"` input reads, checked against its source and its headers.
///
/// A remote source is the broker's API root, and every request is built on it, so it must be one,
/// and it must read nothing from the environment: credentials go in `headers`, which keeps every URL
/// a read requests, logs and writes free of them. The tenant and the service paths are settings, so
/// `headers` that name `Fiware-Service` or `Fiware-ServicePath`, in any case, are refused: a header set
/// by hand would reach the broker while neither the snapshot nor a record knew of it. Service paths
/// so long that the header line of the snapshot would not end where a reader looks for it are
/// refused too, since no cycle could write its snapshot. Without settings, a remote input reads with
/// the defaults. A local source is a snapshot, read as it was
/// collected, so it takes no settings; and settings on an input of another format describe nothing
/// the source is.
pub(super) fn ngsi_v2_broker(
    source: &Input,
    format: Option<DataFormat>,
    settings: Option<NgsiV2Settings>,
    headers: &RequestHeaders,
) -> Result<Option<NgsiV2Broker>, ManifestError> {
    if format.and_then(DataFormat::to_option) != Some(DataFormat::NgsiV2) {
        return match settings {
            // The error names the source, while the input it came from is dropped.
            Some(_) => Err(ManifestError::NgsiV2SettingsWithoutFormat {
                input: Box::new(source.clone()),
            }),
            None => Ok(None),
        };
    }
    match source {
        Input::Local(path) => match settings {
            // The error names the path, while the input it came from is dropped.
            Some(_) => Err(ManifestError::NgsiV2SettingsOnSnapshot { path: path.clone() }),
            None => Ok(None),
        },
        Input::Remote(url) => {
            // The root owns its URL, while the input keeps the source it names.
            let root = ApiRoot::try_from(url.url().clone()).map_err(|reason| ManifestError::NotAnApiRoot {
                // The error names the URL, while the input keeps its own.
                url: Box::new(url.clone()),
                reason,
            })?;
            if !url.secrets().is_empty() {
                // The error names the URL, while the input keeps its own.
                return Err(ManifestError::ApiRootReadsEnvironment { url: Box::new(url.clone()) });
            }
            if let Some(header) = headers.iter().find_map(|header| TenancyHeader::named(header.name().as_str())) {
                return Err(ManifestError::TenancyInHeaders {
                    // The error names the URL, while the input keeps its own.
                    url: Box::new(url.clone()),
                    header,
                });
            }
            let broker = NgsiV2Broker::new(root, settings.unwrap_or_default());
            // A cycle starts on a whole second, so the header of every cycle's snapshot is as long as
            // this one.
            if let Err(reason) = SnapshotWriter::start(io::sink(), &broker.snapshot_header(DateTime::UNIX_EPOCH)) {
                return Err(ManifestError::NgsiV2SnapshotHeaderTooLong {
                    // The error names the URL, while the input keeps its own.
                    url: Box::new(url.clone()),
                    reason,
                });
            }
            Ok(Some(broker))
        }
    }
}

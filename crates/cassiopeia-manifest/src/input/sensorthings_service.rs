use crate::error::ManifestError;
use cassiopeia_common::{format::DataFormat, input::Input};
use cassiopeia_sensorthings::{
    service::SensorThingsService,
    service_root::ServiceRoot,
    settings::{historical_locations::HistoricalLocations, read_mode::ReadMode, sensorthings_settings::SensorThingsSettings, things::Things},
};

/// The SensorThings server a `format: "sensorthings"` input reads, checked against its source.
///
/// A remote source is the server's service root, and every request is built on it, so it must be one,
/// and it must read nothing from the environment: credentials go in `headers`, which keeps every URL
/// a read requests, logs and writes free of them. Without settings, a remote input reads with the
/// defaults. A latest read reads no `HistoricalLocations`, since its record's `location` already is the
/// Thing's last known place, so settings that ask one for them are refused. A range or an incremental
/// read lists no Thing, since it gives one record per Observation and a Thing without data streams
/// has none, so settings that ask one to list Things are refused. A local source is a snapshot, read
/// as it was collected, so it takes no settings; and settings on an input of another format describe
/// nothing the source is.
pub(super) fn sensorthings_service(
    source: &Input,
    format: Option<DataFormat>,
    settings: Option<SensorThingsSettings>,
) -> Result<Option<SensorThingsService>, ManifestError> {
    if format.and_then(DataFormat::to_option) != Some(DataFormat::SensorThings) {
        return match settings {
            Some(_) => Err(ManifestError::SensorThingsSettingsWithoutFormat),
            None => Ok(None),
        };
    }
    match source {
        Input::Local(path) => match settings {
            // The error names the path, while the input it came from is dropped.
            Some(_) => Err(ManifestError::SensorThingsSettingsOnSnapshot { path: path.clone() }),
            None => Ok(None),
        },
        Input::Remote(url) => {
            if !url.secrets().is_empty() {
                // The error names the URL, while the input keeps its own.
                return Err(ManifestError::ServiceRootReadsEnvironment { url: Box::new(url.clone()) });
            }
            // The root owns its URL, while the input keeps the source it names.
            let root = ServiceRoot::try_from(url.url().clone()).map_err(|reason| ManifestError::NotAServiceRoot {
                // The error names the URL, while the input keeps its own.
                url: Box::new(url.clone()),
                reason,
            })?;
            let settings = settings.unwrap_or_default();
            if let (ReadMode::Latest, HistoricalLocations::Requested) = (settings.read(), settings.historical_locations()) {
                // The error names the URL, while the input keeps its own.
                return Err(ManifestError::HistoricalLocationsOnLatestRead { url: Box::new(url.clone()) });
            }
            if let (ReadMode::Range(_) | ReadMode::Incremental(_), Things::Every | Things::Filtered(_)) = (settings.read(), settings.things()) {
                return Err(ManifestError::ThingsOnObservationRead {
                    // The error names the URL, while the input keeps its own.
                    url: Box::new(url.clone()),
                    read: settings.read().kind(),
                });
            }
            Ok(Some(SensorThingsService::new(root, settings)))
        }
    }
}

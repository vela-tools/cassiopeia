use crate::{api_root::ApiRoot, settings::ngsi_v2_settings::NgsiV2Settings, snapshot::header::SnapshotHeader};
use chrono::{DateTime, Utc};
use getset::Getters;

/// An NGSI-v2 broker a remote input reads, and how the input reads it.
#[derive(Debug, Clone, PartialEq, Eq, Getters)]
#[getset(get = "pub")]
pub struct NgsiV2Broker {
    /// The broker's API root, which every request is built on.
    root: ApiRoot,
    /// How the broker is read.
    settings: NgsiV2Settings,
}

impl NgsiV2Broker {
    /// The broker at `root`, read as `settings` say.
    #[must_use]
    pub const fn new(root: ApiRoot, settings: NgsiV2Settings) -> NgsiV2Broker {
        NgsiV2Broker { root, settings }
    }

    /// The header of the snapshot of a read of the broker that started at `collected_at`: its root,
    /// the tenant and the service paths its settings name, and the kind of read they state.
    #[must_use]
    pub fn snapshot_header(&self, collected_at: DateTime<Utc>) -> SnapshotHeader {
        // The header names the root, the tenant and the paths, while the broker keeps its own.
        SnapshotHeader::builder()
            .api_root(self.root.clone())
            .maybe_tenant(self.settings.tenant().cloned())
            .maybe_service_paths(self.settings.service_paths().cloned())
            .read(self.settings.read().kind())
            .collected_at(collected_at)
            .build()
    }

    /// Consumes the broker and returns its API root.
    #[must_use]
    pub fn into_root(self) -> ApiRoot {
        self.root
    }

    /// Consumes the broker and returns how it is read.
    #[must_use]
    pub fn into_settings(self) -> NgsiV2Settings {
        self.settings
    }
}

#[cfg(test)]
mod tests {
    use crate::{api_root::ApiRoot, broker::NgsiV2Broker, snapshot::read_kind::ReadKind};
    use chrono::DateTime;
    use pretty_assertions::assert_eq;
    use url::Url;

    fn broker(settings: &str) -> NgsiV2Broker {
        NgsiV2Broker::new(
            ApiRoot::try_from(Url::parse("https://h.example/v2").unwrap()).unwrap(),
            serde_json::from_str(settings).unwrap(),
        )
    }

    #[test]
    fn the_snapshot_header_states_the_read_the_settings_state() {
        assert_eq!(broker("{}").snapshot_header(DateTime::UNIX_EPOCH).read(), ReadKind::Current);
        assert_eq!(
            broker(r#"{"read": {"incremental": {"cursor": "madrid-air"}}}"#)
                .snapshot_header(DateTime::UNIX_EPOCH)
                .read(),
            ReadKind::Incremental
        );
    }
}

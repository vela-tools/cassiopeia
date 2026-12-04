use crate::{
    settings::page_size::PageSize,
    tenancy::{service_paths::ServicePaths, tenant::Tenant},
};
use getset::CopyGetters;
use serde::{Deserialize, Serialize};

/// How an input reads a broker: the `ngsiV2` settings of a manifest input. Every member is optional,
/// and a member the settings do not know refuses them.
///
/// The tenant and the service paths are settings rather than request headers of the input, because
/// the reader is not the only thing that needs them: the snapshot's header names them, and every
/// record carries the tenant.
#[derive(Debug, Clone, Default, PartialEq, Eq, CopyGetters, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NgsiV2Settings {
    /// The tenant read, sent as `Fiware-Service`; none reads the broker's default tenant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tenant: Option<Tenant>,
    /// The service paths read, sent as `Fiware-ServicePath`; none reads every path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    service_paths: Option<ServicePaths>,
    /// The `limit` of every request.
    #[serde(default)]
    #[getset(get_copy = "pub")]
    page_size: PageSize,
}

impl NgsiV2Settings {
    // The tenant and the service paths are written by hand: a derived getter would return
    // `&Option<T>`, while a reader wants `Option<&T>`.

    /// The tenant read, if the settings name one.
    #[must_use]
    pub const fn tenant(&self) -> Option<&Tenant> {
        self.tenant.as_ref()
    }

    /// The service paths read, if the settings name any.
    #[must_use]
    pub const fn service_paths(&self) -> Option<&ServicePaths> {
        self.service_paths.as_ref()
    }

    /// Whether the read takes in more than one service path, so two entities that differ only in
    /// their path can both be read: the settings name no path, which reads every path, more than one,
    /// or one that ends in `#`.
    #[must_use]
    pub fn spans_several_paths(&self) -> bool {
        self.service_paths.as_ref().is_none_or(ServicePaths::span_several)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        settings::ngsi_v2_settings::NgsiV2Settings,
        tenancy::{service_path::ServicePath, tenant::Tenant},
    };
    use pretty_assertions::assert_eq;

    fn settings(json: &str) -> Result<NgsiV2Settings, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn settings_default_to_a_current_read_of_everything() {
        let settings = settings("{}").unwrap();

        assert_eq!(settings.tenant(), None);
        assert_eq!(settings.service_paths(), None);
        assert_eq!(settings.page_size().get(), 1000);
        assert_eq!(settings, NgsiV2Settings::default());
    }

    #[test]
    fn settings_give_the_values_they_name() {
        let settings = settings(r#"{"tenant": "smartcity", "servicePaths": ["/Madrid/#"], "pageSize": 200}"#).unwrap();

        assert_eq!(settings.tenant().map(Tenant::as_str), Some("smartcity"));
        assert_eq!(
            settings
                .service_paths()
                .map(|paths| paths.as_slice().iter().map(ServicePath::as_str).collect::<Vec<_>>()),
            Some(vec!["/Madrid/#"])
        );
        assert_eq!(settings.page_size().get(), 200);
    }

    #[test]
    fn settings_out_of_range_or_unknown_are_refused() {
        for json in [
            r#"{"paging": {}}"#,
            r#"{"pageSize": 0}"#,
            r#"{"pageSize": 1001}"#,
            r#"{"tenant": "SmartCity"}"#,
            r#"{"servicePaths": []}"#,
            r#"{"servicePaths": ["/A", "/A"]}"#,
        ] {
            assert!(settings(json).is_err(), "{json}");
        }
    }

    #[test]
    fn a_refused_tenant_is_named_in_the_settings_error() {
        let error = settings(r#"{"tenant": "SmartCity"}"#).unwrap_err();

        assert!(error.to_string().contains("a broker reads a tenant in lower case"), "{error}");
    }

    #[test]
    fn eleven_service_paths_are_refused() {
        let paths: Vec<String> = (0..11).map(|path| format!(r#""/P{path}""#)).collect();

        assert!(settings(&format!(r#"{{"servicePaths": [{}]}}"#, paths.join(","))).is_err());
    }

    #[test]
    fn a_read_of_one_plain_path_spans_one_path_and_any_other_read_spans_several() {
        assert!(!settings(r#"{"servicePaths": ["/Madrid/Stations"]}"#).unwrap().spans_several_paths());
        for json in ["{}", r#"{"servicePaths": ["/A", "/B"]}"#, r#"{"servicePaths": ["/A/#"]}"#] {
            assert!(settings(json).unwrap().spans_several_paths(), "{json}");
        }
    }

    #[test]
    fn settings_are_written_back_as_they_read() {
        let read = settings(r#"{"tenant": "smartcity", "servicePaths": ["/A", "/B/#"], "pageSize": 2}"#).unwrap();

        let written = serde_json::to_string(&read).unwrap();

        assert_eq!(written, r#"{"tenant":"smartcity","servicePaths":["/A","/B/#"],"pageSize":2}"#);
        assert_eq!(settings(&written).unwrap(), read);
    }
}

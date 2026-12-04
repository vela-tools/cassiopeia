use crate::error::CollectorError;
use cassiopeia_common::request_header::{RequestHeader, RequestHeaders};
use cassiopeia_ngsi_v2::tenancy::{service_paths::ServicePaths, tenancy_header::TenancyHeader, tenant::Tenant};

/// The headers every request of a read of `tenant` and `service_paths` carries beside the input's
/// own: `Fiware-Service` when the read names a tenant, and `Fiware-ServicePath` with the paths joined
/// by commas when it names service paths.
///
/// They belong to the read rather than to the input's fixed set, so they are given with each request.
///
/// # Errors
///
/// Returns [`CollectorError::TenancyHeader`] for a header whose value is no header value. A tenant and
/// a service path hold only ASCII letters, digits and punctuation, so neither is one.
pub(crate) fn tenancy_headers(tenant: Option<&Tenant>, service_paths: Option<&ServicePaths>) -> Result<RequestHeaders, CollectorError> {
    let tenant = tenant.map(|tenant| (TenancyHeader::FiwareService, tenant.as_str().to_owned()));
    let paths = service_paths.map(|paths| (TenancyHeader::FiwareServicePath, paths.header_value()));
    tenant
        .into_iter()
        .chain(paths)
        .map(|(header, value)| RequestHeader::new(header.name(), &value).map_err(|source| CollectorError::TenancyHeader { header, source }))
        .collect::<Result<Vec<_>, _>>()
        .map(RequestHeaders::new)
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::tenancy_headers::tenancy_headers;
    use cassiopeia_ngsi_v2::settings::ngsi_v2_settings::NgsiV2Settings;
    use pretty_assertions::assert_eq;

    fn sent(json: &str) -> Vec<(String, String)> {
        let settings: NgsiV2Settings = serde_json::from_str(json).unwrap();
        tenancy_headers(settings.tenant(), settings.service_paths())
            .unwrap()
            .iter()
            .map(|header| (header.name().to_string(), header.value().to_str().unwrap().to_owned()))
            .collect()
    }

    #[test]
    fn a_tenant_and_service_paths_are_sent_as_their_headers() {
        assert_eq!(
            sent(r#"{"tenant": "smartcity", "servicePaths": ["/Madrid/#", "/Lisbon"]}"#),
            [
                ("fiware-service".to_owned(), "smartcity".to_owned()),
                ("fiware-servicepath".to_owned(), "/Madrid/#,/Lisbon".to_owned()),
            ]
        );
    }

    #[test]
    fn default_settings_send_no_tenancy_header() {
        assert_eq!(sent("{}"), []);
    }
}

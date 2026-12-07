use crate::{
    selection::{id_pattern::IdPattern, query_expression::QueryExpression, selected_types::SelectedTypes},
    settings::{collect_limits::CollectLimits, page_size::PageSize, read_mode::ReadMode},
    tenancy::{service_paths::ServicePaths, tenant::Tenant},
};
use cassiopeia_paged_read::request_delay::RequestDelay;
use getset::{CopyGetters, Getters};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

/// How an input reads a broker: the `ngsiV2` settings of a manifest input. Every member is optional,
/// and a member the settings do not know refuses them. Without the limits, a read stops at their
/// defaults; without a delay, it waits nothing between its requests; without a read, every cycle
/// reads every selected entity.
///
/// The tenant and the service paths are settings rather than request headers of the input, because
/// the reader is not the only thing that needs them: the snapshot's header names them, and every
/// record carries the tenant.
///
/// A command that reads a broker without a manifest builds its settings with the builder, every member
/// it leaves out at its default.
#[derive(Debug, Clone, Default, PartialEq, Eq, CopyGetters, Getters, Serialize, Deserialize, TypedBuilder)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NgsiV2Settings {
    /// The tenant read, sent as `Fiware-Service`; none reads the broker's default tenant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    tenant: Option<Tenant>,
    /// The service paths read, sent as `Fiware-ServicePath`; none reads every path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    service_paths: Option<ServicePaths>,
    /// The entity types read, sent as `type`; none reads the types the input's collections name, or
    /// every type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    types: Option<SelectedTypes>,
    /// The pattern an entity's id matches, sent as `idPattern`; none reads every id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    id_pattern: Option<IdPattern>,
    /// The expression an entity satisfies, sent at the start of `q`; none reads every entity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default)]
    q: Option<QueryExpression>,
    /// The `limit` of every request.
    #[serde(default)]
    #[getset(get_copy = "pub")]
    #[builder(default)]
    page_size: PageSize,
    /// The most pages one read reads and the most entities one cycle collects.
    #[serde(default)]
    #[getset(get_copy = "pub")]
    #[builder(default)]
    limits: CollectLimits,
    /// The wait between two consecutive requests of a read; none when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[getset(get_copy = "pub")]
    #[builder(default)]
    delay: Option<RequestDelay>,
    /// Which entities each cycle takes: every selected entity, unless an incremental read says
    /// otherwise.
    #[serde(default)]
    #[getset(get = "pub")]
    #[builder(default)]
    read: ReadMode,
}

impl NgsiV2Settings {
    // The optional members are written by hand: a derived getter would return `&Option<T>`, while a
    // reader wants `Option<&T>`.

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

    /// The entity types read, if the settings name any.
    #[must_use]
    pub const fn types(&self) -> Option<&SelectedTypes> {
        self.types.as_ref()
    }

    /// The pattern an entity's id matches, if the settings state one.
    #[must_use]
    pub const fn id_pattern(&self) -> Option<&IdPattern> {
        self.id_pattern.as_ref()
    }

    /// The expression an entity satisfies, if the settings state one.
    #[must_use]
    pub const fn q(&self) -> Option<&QueryExpression> {
        self.q.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        selection::{entity_type_name::EntityTypeName, id_pattern::IdPattern, query_expression::QueryExpression},
        settings::{ngsi_v2_settings::NgsiV2Settings, page_size::PageSize, read_mode::ReadMode},
        tenancy::{service_path::ServicePath, tenant::Tenant},
    };
    use cassiopeia_cursor_store::cursor_name::CursorName;
    use cassiopeia_paged_read::request_delay::RequestDelay;
    use pretty_assertions::assert_eq;
    use std::time::Duration;

    fn settings(json: &str) -> Result<NgsiV2Settings, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn settings_default_to_a_current_read_of_everything() {
        let settings = settings("{}").unwrap();

        assert_eq!(settings.tenant(), None);
        assert_eq!(settings.service_paths(), None);
        assert_eq!(settings.types(), None);
        assert_eq!(settings.id_pattern(), None);
        assert_eq!(settings.q(), None);
        assert_eq!(settings.page_size().get(), 1000);
        assert_eq!(settings.limits().pages().get(), 1000);
        assert_eq!(settings.limits().entities().get(), 500_000);
        assert_eq!(settings.delay(), None);
        assert_eq!(settings.read(), &ReadMode::Current);
        assert_eq!(settings, NgsiV2Settings::default());
    }

    #[test]
    fn stated_settings_are_read() {
        let settings = settings(
            r#"{"tenant": "smartcity", "servicePaths": ["/Madrid/#"], "types": ["Device"], "idPattern": "^d-", "q": "batteryLevel<0.5", "pageSize": 200, "limits": {"pages": 10, "entities": 1000}, "delay": "200ms", "read": {"incremental": {"cursor": "madrid-air"}}}"#,
        )
        .unwrap();

        assert_eq!(settings.tenant().map(Tenant::as_str), Some("smartcity"));
        assert_eq!(
            settings
                .service_paths()
                .map(|paths| paths.as_slice().iter().map(ServicePath::as_str).collect::<Vec<_>>()),
            Some(vec!["/Madrid/#"])
        );
        assert_eq!(
            settings
                .types()
                .map(|types| types.as_slice().iter().map(EntityTypeName::as_str).collect::<Vec<_>>()),
            Some(vec!["Device"])
        );
        assert_eq!(settings.id_pattern().map(IdPattern::as_str), Some("^d-"));
        assert_eq!(settings.q().map(QueryExpression::as_str), Some("batteryLevel<0.5"));
        assert_eq!(settings.page_size().get(), 200);
        assert_eq!(settings.limits().pages().get(), 10);
        assert_eq!(settings.limits().entities().get(), 1000);
        assert_eq!(settings.delay().map(RequestDelay::get), Some(Duration::from_millis(200)));
        assert_eq!(settings.read().cursor().map(CursorName::as_str), Some("madrid-air"));
    }

    #[test]
    fn a_read_stated_current_is_the_read_of_no_read() {
        assert_eq!(settings(r#"{"read": "current"}"#).unwrap(), settings("{}").unwrap());
    }

    #[test]
    fn built_settings_hold_what_they_were_given_and_default_the_rest() {
        assert_eq!(NgsiV2Settings::builder().build(), NgsiV2Settings::default());
        assert_eq!(
            NgsiV2Settings::builder()
                .tenant(Some(Tenant::try_from("smartcity".to_owned()).unwrap()))
                .page_size(PageSize::try_from(2).unwrap())
                .build(),
            settings(r#"{"tenant": "smartcity", "pageSize": 2}"#).unwrap()
        );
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
            r#"{"types": []}"#,
            r#"{"types": ["A", "A"]}"#,
            r#"{"limits": {"observations": 10}}"#,
            r#"{"read": "latest"}"#,
            r#"{"read": {"incremental": {}}}"#,
            r#"{"read": {"incremental": {"cursor": "a", "lookback": "8d"}}}"#,
        ] {
            assert!(settings(json).is_err(), "{json}");
        }
    }

    #[test]
    fn a_limit_of_zero_or_a_delay_past_a_minute_is_refused_naming_the_value_and_the_range() {
        for (json, why) in [
            (r#"{"limits": {"pages": 0}}"#, "`limits.pages` is at least 1 and at most 4294967295, not 0"),
            (r#"{"limits": {"entities": 0}}"#, "`limits.entities` is at least 1, not 0"),
            (r#"{"delay": "61s"}"#, "`delay` is at most 60s, not 1m 1s"),
        ] {
            let error = settings(json).unwrap_err();

            assert!(error.to_string().contains(why), "{json}: {error}");
        }
    }

    #[test]
    fn a_type_with_a_comma_or_a_refused_character_is_refused_naming_the_type() {
        let long = "T".repeat(257);
        for name in ["A,B", "A B", "A<B", long.as_str()] {
            let error = settings(&format!(r#"{{"types": ["{name}"]}}"#)).unwrap_err();

            assert!(
                error
                    .to_string()
                    .contains(&format!("`types` names a type a read cannot select: the entity type '{name}'")),
                "{error}"
            );
        }
    }

    #[test]
    fn a_blank_or_multi_line_pattern_or_expression_is_refused() {
        for (json, member) in [(r#"{"idPattern": ""}"#, "`idPattern`"), (r#"{"q": "  "}"#, "`q`"), (r#"{"q": "a\nb"}"#, "`q`")] {
            let error = settings(json).unwrap_err();

            assert!(error.to_string().contains(member), "{json}: {error}");
        }
    }

    #[test]
    fn an_expression_that_ends_in_a_semicolon_is_refused() {
        let error = settings(r#"{"q": "status==active;"}"#).unwrap_err();

        assert!(error.to_string().contains("`q` ends in `;`"), "{error}");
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
    fn settings_are_written_back_as_they_read() {
        let read = settings(
            r#"{"tenant": "smartcity", "servicePaths": ["/A", "/B/#"], "types": ["Device", "Alert"], "idPattern": "^d-", "q": "a==1", "pageSize": 2, "limits": {"pages": 3, "entities": 4}, "delay": "50ms", "read": "current"}"#,
        )
        .unwrap();

        let written = serde_json::to_string(&read).unwrap();

        assert_eq!(
            written,
            r#"{"tenant":"smartcity","servicePaths":["/A","/B/#"],"types":["Device","Alert"],"idPattern":"^d-","q":"a==1","pageSize":2,"limits":{"pages":3,"entities":4},"delay":"50ms","read":"current"}"#
        );
        assert_eq!(settings(&written).unwrap(), read);
    }
}

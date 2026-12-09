//! The placeholders a scenario writes in its commands, files and steps, and their values in a trial.
//!
//! Beside the placeholders whose values a run fixes, `{now}` is the harness's clock at the moment a
//! text is expanded, as an RFC 3339 instant with milliseconds, and `{now+30s}` that clock a span
//! later, so each request a repeated step sends carries a value of its own, and a step can write a
//! time relative to when it runs, such as a `dateExpires` thirty seconds ahead.

use crate::{
    service::{PROVIDER_IN_NETWORK, Service},
    service_ports::ServicePorts,
    suite_folders::SuiteFolders,
    tenant::Tenant,
};
use humantime::{format_rfc3339_millis, parse_duration};
use lazy_regex::{Captures, regex};
use serde_json::{Map, Value};
use std::{
    path::Path,
    time::{Duration, SystemTime},
};
use strum::{EnumIter, IntoEnumIterator};

/// A placeholder, written in braces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter)]
enum Placeholder {
    /// The API root the command reads: Orion's, or the recorder's or `orion-single`'s when the run
    /// goes through it.
    Root,
    /// The host and port of that API root, such as `127.0.0.1:1027`, for a URL a scenario writes
    /// around them, such as one with a user name or another scheme.
    Host,
    /// Andromeda's origin.
    Ld,
    /// The trial's tenant.
    Tenant,
    /// The trial's folder.
    Dir,
    /// The run's output folder, one of its own for each run of the trial.
    Out,
    /// The NGSI-v2 fixtures of the pipeline.
    Fixtures,
    /// The scenarios folder, for the mappings the scenarios share.
    Scenarios,
    /// Where Orion reaches the provider for the trial, inside the stack's network: a path of its own,
    /// so the provider's journal tells the trials apart.
    Provider,
}

impl Placeholder {
    /// The placeholder as a scenario writes it.
    const fn token(self) -> &'static str {
        match self {
            Placeholder::Root => "{root}",
            Placeholder::Host => "{host}",
            Placeholder::Ld => "{ld}",
            Placeholder::Tenant => "{tenant}",
            Placeholder::Dir => "{dir}",
            Placeholder::Out => "{out}",
            Placeholder::Fixtures => "{fixtures}",
            Placeholder::Scenarios => "{scenarios}",
            Placeholder::Provider => "{provider}",
        }
    }
}

/// The value of every placeholder in one run of a trial.
#[derive(Debug, Clone)]
pub(crate) struct Placeholders {
    values: Vec<(Placeholder, String)>,
}

impl Placeholders {
    /// The values of a run whose commands read the broker through `root`, of services published on
    /// `ports`.
    pub(crate) fn new(root: Service, ports: ServicePorts, tenant: &Tenant, trial_folder: &Path, out: &Path, folders: &SuiteFolders) -> Placeholders {
        let values = Placeholder::iter()
            .map(|placeholder| {
                let value = match placeholder {
                    Placeholder::Root => format!("{}/v2", ports.origin(root)),
                    Placeholder::Host => ports.origin(root).address().to_string(),
                    Placeholder::Ld => ports.origin(Service::Ld).to_string(),
                    Placeholder::Tenant => tenant.to_string(),
                    Placeholder::Dir => trial_folder.display().to_string(),
                    Placeholder::Out => out.display().to_string(),
                    Placeholder::Fixtures => folders.fixtures().display().to_string(),
                    Placeholder::Scenarios => folders.scenarios().display().to_string(),
                    Placeholder::Provider => format!("{PROVIDER_IN_NETWORK}/{tenant}"),
                };
                (placeholder, value)
            })
            .collect();
        Placeholders { values }
    }

    /// `text` with every placeholder replaced by its value, and every `{now}` by the clock now. A
    /// `{now+…}` whose span does not read, or names a time the clock cannot hold, is left as it is.
    pub(crate) fn expand(&self, text: &str) -> String {
        let expanded = self
            .values
            .iter()
            .fold(text.to_owned(), |expanded, (placeholder, value)| expanded.replace(placeholder.token(), value));
        regex!(r"\{now(?:\+([^}]+))?\}")
            .replace_all(&expanded, |captures: &Captures| {
                let later = captures.get(1).map_or(Ok(Duration::ZERO), |span| parse_duration(span.as_str()));
                let instant = later.ok().and_then(|later| SystemTime::now().checked_add(later));
                instant.map_or_else(
                    || captures.get(0).map_or("", |token| token.as_str()).to_owned(),
                    |instant| format_rfc3339_millis(instant).to_string(),
                )
            })
            .into_owned()
    }

    /// `value` with every placeholder in every text it holds, member names included, replaced.
    pub(crate) fn expand_value(&self, value: &Value) -> Value {
        match value {
            Value::String(text) => Value::String(self.expand(text)),
            Value::Array(items) => Value::Array(items.iter().map(|item| self.expand_value(item)).collect()),
            Value::Object(members) => Value::Object(self.expand_members(members)),
            // A value with no text to expand is copied into the expanded value as it is.
            Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        }
    }

    /// `members` with every placeholder in every text they hold, their names included, replaced.
    pub(crate) fn expand_members(&self, members: &Map<String, Value>) -> Map<String, Value> {
        members.iter().map(|(name, member)| (self.expand(name), self.expand_value(member))).collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        placeholders::Placeholders,
        scenario_id::ScenarioId,
        service::Service,
        service_ports::ServicePorts,
        suite_folders::SuiteFolders,
        tenant::Tenant,
    };
    use humantime::parse_rfc3339;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{
        path::Path,
        str::FromStr,
        time::{Duration, SystemTime},
    };

    fn placeholders(root: Service) -> Placeholders {
        let tenant = Tenant::of_scenario(ScenarioId::from_str("A02").unwrap());
        Placeholders::new(
            root,
            ServicePorts::reading(|_| None).unwrap(),
            &tenant,
            Path::new("/trials/A02"),
            Path::new("/trials/A02/out"),
            &SuiteFolders::of_crate(),
        )
    }

    #[test]
    fn the_root_is_the_api_root_of_the_service_the_run_goes_through() {
        assert_eq!(placeholders(Service::Orion).expand("{root}/entities"), "http://127.0.0.1:1026/v2/entities");
        assert_eq!(placeholders(Service::Recorder).expand("{root}"), "http://127.0.0.1:1027/v2");
        assert_eq!(placeholders(Service::Recorder).expand("ftp://{host}/v2"), "ftp://127.0.0.1:1027/v2");
    }

    #[test]
    fn every_text_of_a_value_is_expanded_and_nothing_else() {
        let expanded = placeholders(Service::Orion).expand_value(&json!({
            "url": "{provider}/v2",
            "tenant": "{tenant}x",
            "count": 3,
            "{tenant}": ["{out}", null],
        }));

        assert_eq!(
            expanded,
            json!({
                "url": "http://provider:8080/bsa02/v2",
                "tenant": "bsa02x",
                "count": 3,
                "bsa02": ["/trials/A02/out", null],
            })
        );
    }

    #[test]
    fn a_template_of_a_mapping_is_left_as_it_is() {
        assert_eq!(placeholders(Service::Orion).expand("{{ entity.id }}"), "{{ entity.id }}");
    }

    #[test]
    fn now_is_the_clock_when_a_text_is_expanded_or_a_span_later() {
        let before = SystemTime::now();
        let expanded = placeholders(Service::Orion).expand("{now}|{now+30s}|{now+soon}");
        let after = SystemTime::now();

        let parts: Vec<&str> = expanded.split('|').collect();
        let now = parse_rfc3339(parts[0]).unwrap();
        let later = parse_rfc3339(parts[1]).unwrap();
        assert!(before - Duration::from_millis(1) <= now && now <= after, "{expanded}");
        assert!(later >= now + Duration::from_secs(29), "{expanded}");
        assert_eq!(parts[2], "{now+soon}");
    }
}

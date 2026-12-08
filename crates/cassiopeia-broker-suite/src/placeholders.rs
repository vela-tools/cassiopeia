//! The placeholders a scenario writes in its commands, files and steps, and their values in a trial.

use crate::{
    service::{PROVIDER_IN_NETWORK, Service},
    suite_folders::SuiteFolders,
    tenant::Tenant,
};
use serde_json::{Map, Value};
use std::path::Path;
use strum::{EnumIter, IntoEnumIterator};

/// A placeholder, written in braces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter)]
enum Placeholder {
    /// The API root the command reads: Orion's, or the recorder's or `orion-single`'s when the run
    /// goes through it.
    Root,
    /// Andromeda's origin.
    Ld,
    /// The trial's tenant.
    Tenant,
    /// The trial's folder.
    Dir,
    /// The trial's output folder.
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
    /// The values of a run whose commands read the broker through `root`.
    pub(crate) fn new(root: Service, tenant: &Tenant, trial_folder: &Path, out: &Path, folders: &SuiteFolders) -> Placeholders {
        let values = Placeholder::iter()
            .map(|placeholder| {
                let value = match placeholder {
                    Placeholder::Root => format!("{}/v2", root.origin()),
                    Placeholder::Ld => Service::Ld.origin().to_string(),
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

    /// `text` with every placeholder replaced by its value.
    pub(crate) fn expand(&self, text: &str) -> String {
        self.values
            .iter()
            .fold(text.to_owned(), |expanded, (placeholder, value)| expanded.replace(placeholder.token(), value))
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
    use crate::{placeholders::Placeholders, scenario_id::ScenarioId, service::Service, suite_folders::SuiteFolders, tenant::Tenant};
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{path::Path, str::FromStr};

    fn placeholders(root: Service) -> Placeholders {
        let tenant = Tenant::of_scenario(ScenarioId::from_str("A02").unwrap());
        Placeholders::new(root, &tenant, Path::new("/trials/A02"), Path::new("/trials/A02/out"), &SuiteFolders::of_crate())
    }

    #[test]
    fn the_root_is_the_api_root_of_the_service_the_run_goes_through() {
        assert_eq!(placeholders(Service::Orion).expand("{root}/entities"), "http://127.0.0.1:1026/v2/entities");
        assert_eq!(placeholders(Service::Recorder).expand("{root}"), "http://127.0.0.1:1027/v2");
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
}

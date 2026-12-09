//! Every replacement made before what a trial found is compared with what its scenario expects.
//!
//! What differs from one run to the next, or from one trial to another of the same data, is replaced
//! by a placeholder: the trial's folder, the suite's folders a scenario names files in, its tenant,
//! the origins of the stack's services, durations and clock times a run prints, the instants of the
//! trial's own day, and in a request's path and query the instants a read seeks from. An instant
//! within a day of the trial was written during it, by the broker, by Cassiopeia or by the harness's
//! `{now}`, and is replaced by `<instant>`; one further away is a time the scenario's own data sets,
//! such as `2026-01-01T10:00:00Z`, and is never replaced.

use crate::{service::Service, service_ports::ServicePorts, suite_folders::SuiteFolders, tenant::Tenant};
use humantime::parse_rfc3339;
use lazy_regex::{Captures, regex};
use serde_json::Value;
use std::{
    path::Path,
    time::{Duration, SystemTime},
};
use strum::IntoEnumIterator;

/// How far from the trial an instant is still the trial's own.
const TRIAL_DAY: Duration = Duration::from_hours(24);

/// The replacements of one trial.
#[derive(Debug, Clone)]
pub(crate) struct Normalisation {
    literals: Vec<(String, &'static str)>,
    started: SystemTime,
}

impl Normalisation {
    /// The replacements of the trial in `trial_folder` that owns `tenant` and started at `started`,
    /// of a suite kept in `folders`, against services published on `ports`.
    pub(crate) fn for_trial(trial_folder: &Path, folders: &SuiteFolders, tenant: &Tenant, started: SystemTime, ports: ServicePorts) -> Normalisation {
        let paths = [
            (trial_folder.display().to_string(), "<dir>"),
            (folders.fixtures().display().to_string(), "<fixtures>"),
            (folders.scenarios().display().to_string(), "<scenarios>"),
        ];
        let origins = Service::iter().map(|service| (ports.origin(service).to_string(), service.normalised()));
        let tenant = (tenant.to_string(), "<tenant>");
        Normalisation {
            literals: paths.into_iter().chain(origins).chain([tenant]).collect(),
            started,
        }
    }

    /// `text` with the trial's folder, the suite's folders, the trial's tenant and the origins, the
    /// durations, the clock times and the instants of the trial's day replaced.
    pub(crate) fn text(&self, text: &str) -> String {
        let literal = self.literals(text);
        let durations = regex!(r"\(\d+(?:\.\d+)?(?:ns|µs|us|ms|s|m|h)\)").replace_all(&literal, "(<duration>)");
        let clocks = regex!(r"\[\d{2}:\d{2}:\d{2}\]").replace_all(&durations, "[<clock>]");
        self.instants(&clocks)
    }

    /// The path and query of a request with every instant replaced by `<seek>`, since the only
    /// instants a read's request holds are those it seeks from, and with what [`Normalisation::text`]
    /// replaces.
    pub(crate) fn url(&self, url: &str) -> String {
        let seeks = regex!(r"\d{4}-\d{2}-\d{2}T\d{2}(?::|%3A)\d{2}(?::|%3A)\d{2}(?:\.\d+)?Z").replace_all(url, "<seek>");
        self.text(&seeks)
    }

    /// `value` with the folders, the tenant, the origins and every instant of the trial's day in its
    /// texts replaced, its member names kept, as a document a command wrote, such as a manifest or a
    /// validation report, names the paths and the broker of the trial.
    pub(crate) fn json(&self, value: Value) -> Value {
        match value {
            Value::String(text) => Value::String(self.instants(&self.literals(&text))),
            Value::Array(items) => Value::Array(items.into_iter().map(|item| self.json(item)).collect()),
            Value::Object(members) => Value::Object(members.into_iter().map(|(name, member)| (name, self.json(member))).collect()),
            Value::Null | Value::Bool(_) | Value::Number(_) => value,
        }
    }

    /// `text` with the folders, the tenant and the origins replaced.
    fn literals(&self, text: &str) -> String {
        self.literals
            .iter()
            .fold(text.to_owned(), |text, (found, placeholder)| text.replace(found, placeholder))
    }

    /// `text` with every instant within a day of the trial replaced by `<instant>`.
    fn instants(&self, text: &str) -> String {
        regex!(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z")
            .replace_all(text, |captures: &Captures| {
                let found = captures.get(0).map_or("", |found| found.as_str());
                if self.of_the_trial(found) { "<instant>".to_owned() } else { found.to_owned() }
            })
            .into_owned()
    }

    /// Whether `instant` falls within a day of the trial: after a day before it started and before a
    /// day after now.
    fn of_the_trial(&self, instant: &str) -> bool {
        parse_rfc3339(instant).is_ok_and(|instant| {
            let earliest = self.started.checked_sub(TRIAL_DAY).unwrap_or(self.started);
            let latest = SystemTime::now() + TRIAL_DAY;
            earliest <= instant && instant <= latest
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{normalisation::Normalisation, scenario_id::ScenarioId, service_ports::ServicePorts, suite_folders::SuiteFolders, tenant::Tenant};
    use humantime::format_rfc3339_millis;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{path::Path, str::FromStr, time::SystemTime};

    fn normalisation() -> Normalisation {
        Normalisation::for_trial(
            Path::new("/target/tmp/broker-suite/A02"),
            &SuiteFolders::of_crate(),
            &Tenant::of_scenario(ScenarioId::from_str("A02").unwrap()),
            SystemTime::now(),
            ServicePorts::reading(|_| None).unwrap(),
        )
    }

    #[test]
    fn the_folder_the_tenant_the_origins_and_the_timings_are_replaced() {
        let text =
            "• [14:18:14] #00001 stopped (2.12s) reading 'http://127.0.0.1:1027/v2/registrations?limit=1' for bsa02x into /target/tmp/broker-suite/A02/out";

        assert_eq!(
            normalisation().text(text),
            "• [<clock>] #00001 stopped (<duration>) reading '<recorder>/v2/registrations?limit=1' for <tenant>x into <dir>/out"
        );
    }

    #[test]
    fn the_instants_of_a_request_are_the_seek_s() {
        let url = "/v2/entities?q=dateCreated%3E%3D2026-12-03T11:02:46.229Z&attrs=dateCreated&offset=1";

        assert_eq!(normalisation().url(url), "/v2/entities?q=dateCreated%3E%3D<seek>&attrs=dateCreated&offset=1");
    }

    #[test]
    fn an_instant_of_the_trial_s_day_is_replaced_and_one_the_data_sets_is_kept() {
        let now = format_rfc3339_millis(SystemTime::now()).to_string();
        let text = format!("high-water mark: {now}\nexpires: 2099-01-01T00:00:00.000Z");

        assert_eq!(normalisation().text(&text), "high-water mark: <instant>\nexpires: 2099-01-01T00:00:00.000Z");
        assert_eq!(
            normalisation().json(json!({ "expiresAt": now, "observedAt": "2026-01-01T10:00:00Z" })),
            json!({ "expiresAt": "<instant>", "observedAt": "2026-01-01T10:00:00Z" })
        );
    }

    #[test]
    fn a_document_a_command_wrote_names_the_trial_s_folders_and_broker_by_placeholders() {
        let mapping = SuiteFolders::of_crate().fixtures().join("device.json5").display().to_string();
        let document = json!({
            "inputs": [{ "source": "http://127.0.0.1:1026/v2", "mapping": mapping }],
            "output": { "directory": "/target/tmp/broker-suite/A02/out-1" },
        });

        assert_eq!(
            normalisation().json(document),
            json!({
                "inputs": [{ "source": "<orion>/v2", "mapping": "<fixtures>/device.json5" }],
                "output": { "directory": "<dir>/out-1" },
            })
        );
    }
}

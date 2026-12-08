//! Every replacement made before what a trial found is compared with what its scenario expects.
//!
//! What differs from one run to the next, or from one trial to another of the same data, is replaced
//! by a placeholder: the trial's folder, its tenant, the origins of the stack's services, durations
//! and clock times a run prints, and in a request's path and query the instants a read seeks from.
//! Times the scenario's own data sets are never replaced.

use crate::{service::Service, tenant::Tenant};
use lazy_regex::regex;
use std::path::Path;
use strum::IntoEnumIterator;

/// The replacements of one trial.
#[derive(Debug, Clone)]
pub(crate) struct Normalisation {
    literals: Vec<(String, &'static str)>,
}

impl Normalisation {
    /// The replacements of the trial in `trial_folder` that owns `tenant`.
    pub(crate) fn for_trial(trial_folder: &Path, tenant: &Tenant) -> Normalisation {
        let folder = (trial_folder.display().to_string(), "<dir>");
        let origins = Service::iter().map(|service| (service.origin().to_string(), service.normalised()));
        let tenant = (tenant.to_string(), "<tenant>");
        Normalisation {
            literals: [folder].into_iter().chain(origins).chain([tenant]).collect(),
        }
    }

    /// `text` with the trial's folder, tenant and origins, the durations and the clock times replaced.
    pub(crate) fn text(&self, text: &str) -> String {
        let literal = self
            .literals
            .iter()
            .fold(text.to_owned(), |text, (found, placeholder)| text.replace(found, placeholder));
        let durations = regex!(r"\(\d+(?:\.\d+)?(?:ns|µs|us|ms|s|m|h)\)").replace_all(&literal, "(<duration>)");
        regex!(r"\[\d{2}:\d{2}:\d{2}\]").replace_all(&durations, "[<clock>]").into_owned()
    }

    /// The path and query of a request with what [`Normalisation::text`] replaces, and every instant
    /// replaced by `<seek>`: the only instants a read's request holds are those it seeks from.
    pub(crate) fn url(&self, url: &str) -> String {
        regex!(r"\d{4}-\d{2}-\d{2}T\d{2}(?::|%3A)\d{2}(?::|%3A)\d{2}(?:\.\d+)?Z")
            .replace_all(&self.text(url), "<seek>")
            .into_owned()
    }
}

#[cfg(test)]
mod tests {
    use crate::{normalisation::Normalisation, scenario_id::ScenarioId, tenant::Tenant};
    use pretty_assertions::assert_eq;
    use std::{path::Path, str::FromStr};

    fn normalisation() -> Normalisation {
        Normalisation::for_trial(
            Path::new("/target/tmp/broker-suite/A02"),
            &Tenant::of_scenario(ScenarioId::from_str("A02").unwrap()),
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
}

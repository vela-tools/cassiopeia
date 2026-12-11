mod bug_report;
mod build_info;
mod cli;
mod config_overrides;
mod error;
mod failure_code;
mod manifest_build;
mod ngsi_v2_broker_setup;
mod ngsi_v2_scaffold_setup;
mod ngsi_v2_types_setup;
mod notice_eligibility;
mod pipeline_config;
mod pipeline_setup;
mod readings_setup;
mod reporter_setup;
mod run;
mod schedule_build;
mod shutdown;
#[cfg(test)]
mod test_broker;
#[cfg(test)]
mod test_shutdown;
mod worker_threads;

use crate::failure_code::failure_code;
use cassiopeia_cli::error_help::offer_error_help;
use cassiopeia_contact::contact_points::{ISSUES, mailbox_address};
use cassiopeia_reporter::{error_report::report_error, global::close_log_file};
use human_panic::{Metadata, setup_panic};
use mimalloc::MiMalloc;
use std::process::ExitCode;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

fn main() -> ExitCode {
    setup_panic!(
        Metadata::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
            .authors(format!("Vela Context <{}>", mailbox_address()))
            .homepage("https://velacontext.com/")
            .repository(env!("CARGO_PKG_REPOSITORY"))
            .support(format!(
                "- Open an issue at {ISSUES} with the report file and the output of cassiopeia bugreport, or email {} if your data is confidential",
                mailbox_address()
            ))
    );

    let code = match run::run() {
        Ok(code) => code,
        Err(error) => {
            let failure = failure_code(&error);
            report_error(failure, &error);
            offer_error_help(failure);
            ExitCode::FAILURE
        }
    };
    close_log_file();
    code
}

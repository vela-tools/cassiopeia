//! The real-broker suite: one trial per scenario that applies to the stack `BROKER_SUITE_STACK`
//! names, each ignored unless run with `--ignored`, against the binary `CASSIOPEIA_BIN` names.

use cassiopeia_broker_suite::trial::trials;
use libtest_mimic::{Arguments, run};
use std::path::Path;

fn main() {
    let arguments = Arguments::from_args();
    let trials_folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("broker-suite");
    run(&arguments, trials(&trials_folder)).exit();
}

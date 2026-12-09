//! The real-broker suite: one trial per scenario that applies to the stack `BROKER_SUITE_STACK`
//! names, each ignored unless run with `--ignored`, against the binary `CASSIOPEIA_BIN` names, one
//! at a time on a stack whose Orion is older than 2.5.0.

use cassiopeia_broker_suite::trial::trials;
use libtest_mimic::Arguments;
use std::path::Path;

fn main() {
    let trials_folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("broker-suite");
    trials(&trials_folder).run(Arguments::from_args()).exit();
}

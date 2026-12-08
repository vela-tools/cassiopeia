use crate::{cli::ngsi_v2::ScaffoldArgs, error::Result};
use cassiopeia_cli::ngsi_v2_scaffold::{ScaffoldOutcome, ScaffoldRequest, scaffold_snapshot};
use cassiopeia_ngsi_v2_scaffold::percent_decoding::PercentDecoding;
use std::path::Path;

/// Runs `ngsi-v2 scaffold`: writes a first mapping of each entity type of the snapshot `args` names,
/// or of each type its `--type` names, into its `--output` folder, with the list that routes each
/// type to its mapping, decoding text values when `--percent-decode` asks it. The Smart Data Models
/// catalog kept in `schemas_folder`, when one was ever downloaded there, gives the notes on the
/// models of each type's name.
///
/// # Errors
///
/// Returns every [`CliError`](cassiopeia_cli::error::CliError) the scaffold fails with: a snapshot
/// that cannot be read, a `--type` the snapshot does not hold, a catalog that is there and cannot be
/// read, a mapping the rules cannot write, a file that is there already, and a file that cannot be
/// written.
pub fn scaffold_mappings(args: &ScaffoldArgs, schemas_folder: &Path) -> Result<ScaffoldOutcome> {
    let decoding = if args.percent_decode {
        PercentDecoding::Decoded
    } else {
        PercentDecoding::AsServed
    };
    Ok(scaffold_snapshot(ScaffoldRequest {
        snapshot: &args.snapshot,
        output: &args.output,
        types: &args.types,
        decoding,
        schemas_folder,
    })?)
}

#[cfg(test)]
mod tests {
    use crate::{cli::ngsi_v2::test_scaffold_command::scaffold_args, ngsi_v2_scaffold_setup::scaffold_mappings};
    use std::{fs::read_to_string, path::Path};
    use temp_dir::TempDir;

    /// The `Device` mapping `name` of `madrid-air-current.jsonl` is scaffolded with, by whether
    /// `--percent-decode` is given.
    fn device_name(options: &[&str]) -> bool {
        let dir = TempDir::new().unwrap();
        let snapshot = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/cassiopeia-pipeline/tests/fixtures/ngsi-v2/madrid-air-current.jsonl");
        let output = dir.path().join("out");
        let arguments = [
            &[snapshot.to_str().unwrap(), "--output", output.to_str().unwrap(), "--type", "Device"][..],
            options,
        ]
        .concat();

        scaffold_mappings(&scaffold_args(&arguments), &dir.path().join("schemas")).unwrap();

        read_to_string(output.join("Device.json5"))
            .unwrap()
            .contains("{{ attributes.name.value | percent_decode }}")
    }

    #[test]
    fn the_percent_decode_flag_decodes_text_values() {
        assert!(device_name(&["--percent-decode"]));
        assert!(!device_name(&[]));
    }
}

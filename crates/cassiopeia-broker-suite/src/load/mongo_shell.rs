//! Scripts run by the stack's own Mongo shell, for what the broker's API refuses.
//!
//! The current Rust driver of MongoDB supports no server older than 6.0, while Orion before 3.11.0
//! runs on MongoDB 3.4 to 4.4, so every direct write goes through the shell of the stack's MongoDB
//! container: `docker compose exec -T mongo <shell> --quiet <database> --eval <script>`.

use crate::{
    broker_traits::TraitName,
    harness_error::{HarnessError, IoAction},
    load::Loader,
    mongo_step::{IndexStep, MongoScript, MongoStep},
    stack::Stack,
};
use std::{
    borrow::Cow,
    fs::read_to_string,
    path::Path,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

/// Runs the step's script in the database of its tenant.
pub(super) fn run_step(loader: &Loader<'_>, step: &MongoStep) -> Result<(), HarnessError> {
    let script: Cow<'_, str> = match &step.script {
        MongoScript::Dataset(name) => Cow::Owned(read_script(&name.mongo_form(loader.folders))?),
        MongoScript::File(file) => Cow::Owned(read_script(&loader.scenario_folder.join(file))?),
        MongoScript::Eval(text) => Cow::Borrowed(text),
    };
    let tenant = step.tenant.resolve(loader.tenant, loader.placeholders)?;
    let database = tenant.map_or_else(|| DEFAULT_DATABASE.to_owned(), |tenant| tenant.database());
    let count = step.count.map(|count| format!("var COUNT = {count}; ")).unwrap_or_default();
    eval(loader.stack, &database, &format!("{count}{}", loader.placeholders.expand(&script)))?;
    Ok(())
}

/// Creates the step's index on the entities collection of its tenant.
pub(super) fn create_index(loader: &Loader<'_>, step: &IndexStep) -> Result<(), HarnessError> {
    let tenant = step.tenant.resolve(loader.tenant, loader.placeholders)?;
    let database = tenant.map_or_else(|| DEFAULT_DATABASE.to_owned(), |tenant| tenant.database());
    eval(
        loader.stack,
        &database,
        &format!("db.entities.createIndex({{{}: 1, '_id.id': 1, '_id.type': 1}});", step.key),
    )?;
    Ok(())
}

/// The database of the broker's default tenant.
pub(crate) const DEFAULT_DATABASE: &str = "orion";

/// Runs `script` in `database` with the stack's Mongo shell and returns what it printed.
///
/// Before the script the shell defines `D(x)`, which stores `x` as a double, as a broker stores a
/// `DateTime` value, where the shell would store an integer; `T(x)`, which stores the seconds since
/// the epoch `x` as the broker stores an entity's or an attribute's `creDate` and `modDate`, a 32-bit
/// integer of whole seconds on a broker that keeps seconds and a double on one that keeps
/// milliseconds, since a broker reads no other type there; `S`, the whole seconds of now; and `NOW`,
/// now as the broker stores it, with its milliseconds where the broker keeps them.
pub(crate) fn eval(stack: &Stack, database: &str, script: &str) -> Result<String, HarnessError> {
    // A clock before the epoch cannot happen on a host that runs containers; it would write 0.
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let (stored, now) = if stack.traits().holds(TraitName::Milliseconds) {
        ("D(x)", format!("D({}.{:03})", elapsed.as_secs(), elapsed.subsec_millis()))
    } else {
        ("NumberInt(Math.floor(x))", format!("NumberInt({})", elapsed.as_secs()))
    };
    let prelude = format!(
        "var D = (typeof Double === 'function') ? function (x) {{ return Double(x); }} : function (x) {{ return x; }}; function T(x) {{ return {stored}; }} var S = {}; var NOW = {now};",
        elapsed.as_secs()
    );
    let [own, shared] = stack.compose_files();
    let output = Command::new("docker")
        .arg("compose")
        .arg("-p")
        .arg(stack.project().as_ref())
        .arg("-f")
        .arg(own)
        .arg("-f")
        .arg(shared)
        .args(["exec", "-T", "mongo"])
        .arg(stack.mongo_shell().to_string())
        .args(["--quiet", database, "--eval"])
        .arg(format!("{prelude} {script}"))
        .output()
        .map_err(|source| HarnessError::Spawn {
            program: "docker compose exec".to_owned(),
            source,
        })?;
    let printed = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    if output.status.success() {
        Ok(printed)
    } else {
        Err(HarnessError::Mongo {
            project: stack.project().to_string(),
            database: database.to_owned(),
            status: output.status.to_string(),
            output: printed,
        })
    }
}

/// The text of a script file.
fn read_script(path: &Path) -> Result<String, HarnessError> {
    read_to_string(path).map_err(|source| HarnessError::Io {
        action: IoAction::Read,
        path: path.to_path_buf(),
        source,
    })
}

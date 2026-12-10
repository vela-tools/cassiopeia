# The NGSI-v2 real-broker suite

This crate runs the `cassiopeia` binary against real Orion Context Brokers, of every release Cassiopeia reads, and against Andromeda, an NGSI-LD broker it writes to. Each scenario loads data into a broker the way a producer writes it, runs one or more commands of the binary, and checks what each wrote, printed, sent and kept. The unit and command tests of the workspace run against `mockito` servers and the golden corpus against fixtures; this suite covers what only a real broker shows, such as how it pages, what it stores, and what it answers to the requests a read makes.

The suite is excluded from the default test run. `cargo test --workspace` builds its test target and lists every trial as ignored without contacting anything, and runs its unit tests and the catalogue check, which needs no broker. The trials run with `-- --ignored` against a stack started by hand, or in the workflow `broker-suite.yaml`, after each merge to main and on dispatch.

## What it holds

| Path | Holds |
| --- | --- |
| `src/` | The harness: the scenario format, the steps that load data, the stacks and what each release does, the commands, the expectations, and the normalisation of what is compared. It depends on no crate of the pipeline, only on the binary it runs. |
| `tests/scenarios.rs` | The test target, driven by `libtest-mimic`: one ignored trial per scenario that applies to the stack under test. |
| `scenarios/<family>/<id>-<slug>/` | One scenario: its `scenario.json5`, any file of its own, such as a mapping or a script, and its `snapshots/`. The families are A to M. |
| `scenarios/datasets/`, `scenarios/manifests/`, `scenarios/mappings/` | The datasets, manifests and mappings the scenarios share. |
| `stacks/` | One compose file and one descriptor per stack, `orion-<release>.yaml` and `orion-<release>.json5`, and `shared.yaml`, used with every one of them. |

A stack runs one Orion release with `-multiservice`, its MongoDB, a second Orion without `-multiservice` on the same database (`orion-single`), a WireMock that proxies every request to Orion and journals it (`recorder`), a WireMock that answers the queries Orion forwards to a registered context provider (`provider`), and, under the compose profile `ld`, Andromeda and its PostgreSQL. Every port is published on `127.0.0.1`: Orion 1026, the recorder 1027, the provider 1028, `orion-single` 1029, Andromeda 1056. Each can be moved with an environment variable, which the compose files and the harness both read: `BROKER_SUITE_ORION_PORT`, `BROKER_SUITE_RECORDER_PORT`, `BROKER_SUITE_PROVIDER_PORT`, `BROKER_SUITE_ORION_SINGLE_PORT` and `BROKER_SUITE_LD_PORT`. Two stacks started and tested with ports of their own run side by side on one host, each under its own compose project; a variable that holds no port fails every trial, naming it.

A stack's descriptor names its Orion release, its compose project and its MongoDB release, and may name `families`, the families of scenarios the stack runs, every family when it names none. `orion-4.7.0-mutex-none` differs from `orion-4.7.0` only in Orion's `-reqMutexPolicy none`, so it runs family H, the load and concurrency scenarios, where the mutex matters.

## Running it locally

The suite needs Docker with Compose, and pulls several gigabytes of images the first time. Every Orion image is built for amd64 only, so an arm64 host runs it emulated, and the trials that load a broker hard take minutes there. From the checkout:

```sh
docker compose -f crates/cassiopeia-broker-suite/stacks/orion-4.7.0.yaml -f crates/cassiopeia-broker-suite/stacks/shared.yaml --profile ld up -d --wait
cargo build --no-default-features --bin cassiopeia
export BROKER_SUITE_STACK=orion-4.7.0 CASSIOPEIA_BIN="$PWD/target/debug/cassiopeia"
cargo test -p cassiopeia-broker-suite --test scenarios -- --ignored --skip serial::
cargo test -p cassiopeia-broker-suite --test scenarios -- --ignored serial:: --test-threads=1
docker compose -f crates/cassiopeia-broker-suite/stacks/orion-4.7.0.yaml -f crates/cassiopeia-broker-suite/stacks/shared.yaml --profile ld down -v
```

`BROKER_SUITE_STACK` names the stack the trials run against, by the name of its compose file, and the suite makes trials only for the scenarios that apply to it. `CASSIOPEIA_BIN` is the absolute path of the binary under test, so a debug build, a release build or the binary of a release archive can be tested. A trial run without either fails and names the variable; it never passes or skips.

A trial is named after its family and its scenario's folder, such as `G::G05-cycle-without-change`, after `serial::` when its scenario runs alone. Any libtest filter selects trials, as `-- --ignored G::` runs family G. The serial trials read the default tenant, use `orion-single`, create an index, wait for MongoDB's TTL monitor, load a broker hard, restart a service, or stop a process, so they run one at a time, after the others. On a stack whose Orion is older than 2.5.0 every trial runs one at a time, whatever `--test-threads` says, and the run says so in one line: that Orion renders every date it serves through one buffer its threads share, so a request answered beside another can be served the other's dates. Every stack's MongoDB runs its TTL monitor every second, so an entity Orion lets expire is gone about a second later.

Each trial keeps its folder under `target/tmp/broker-suite/<stack>/<id>/`, emptied when the trial starts again: the configuration file the binary is given, its cursors and schemas folders, the output folder of each run, `out-<n>`, and a log of every command, `run-<n>.command.txt`, `.stdout.txt`, `.stderr.txt` and `.status.txt`. Each trial writes in a tenant of its own, `bs` and its id in lowercase, such as `bsg05`, so trials run beside each other on one stack, and a trial clears what an earlier trial of the same scenario left before it starts.

## Writing a scenario

A scenario is a folder `scenarios/<family>/<id>-<slug>/` with a `scenario.json5`, read into typed structs, which refuse an unknown member:

```json5
{
    id: "A02",
    title: "An Orion older than 3.1.0 without a registration is read without the option",
    brokers: { traits: { skipForwarding: false, registrations: true } },
    services: ["recorder"],
    manifests: { "current.json5": { base: "madrid-air" } },
    load: [{ dataset: "madrid-air" }],
    run: [
        {
            command: ["map", "--manifest", "{dir}/current.json5"],
            via: "recorder",
            expect: { files: { sameAs: "B01" }, requests: { snapshot: "requests" } },
        },
    ],
}
```

| Member | Holds |
| --- | --- |
| `id`, `title` | The id, which the folder's name starts with, and what the scenario shows, in a sentence. |
| `brokers` | The stacks it runs on, one of: `traits`, the traits a stack's release must have or lack, such as `{ servicePath: true }`; `releases`, a `semver` requirement, only for a fact no trait names; `stacks`, a list of stack names, only where a release does not tell two stacks apart. The traits are in `src/broker_traits.rs`. |
| `serial` | `true` for a scenario that runs alone, as above. |
| `services` | The services beside Orion it needs: `recorder`, `provider`, `orion-single`, `ld`. A scenario that names `ld` gets its tenant in Andromeda, made and emptied before it starts. |
| `snapshotBy` | The traits whose values keep its snapshots apart, below. |
| `manifests` | Manifests written into the trial's folder before every run: a shared manifest of `scenarios/manifests/` as `base`, with members `set` by JSON pointer, `/inputs/-` adding an input, and `mappingsFrom`, a folder a scaffold wrote whose `mappings.json5` becomes the first input's mappings. |
| `load` | The steps that put data in the broker, in order. |
| `run` | The runs, in order: each a `command` of the binary, the arguments after `cassiopeia`, or a `request` to a service of the stack, and what it expects. |
| `known` | A finding the scenario shows, below. |

The steps, each an object of one member: `dataset`, a shared dataset written its default way; `entities`, `batch`, `attributes`, `delete` and `ngsiv1`, writes through Orion's APIs; `registration`, a context provider registered; `mongo`, a script run by the stack's own Mongo shell, for what the API refuses; `index`, the `creDate` or `modDate` index; `request`, any request to a service with the status it must get and, optionally, the ids its answer must hold and `within`, a span in which the broker may take to answer so, for a change it makes on its own, such as deleting an expired entity, the request sent again until it does; `stub` and `removeStubs`, WireMock stub mappings set on the recorder or the provider and removed again; `ldTenant`, another tenant of Andromeda made and emptied; `restart`, a service restarted at once with `docker compose restart -t 0` and waited for, only in a serial scenario; `command`, the binary run beside a run's own command, with the status it must end with; `snapshot`, a tenant's entities written into the trial's folder as an NGSI-v2 snapshot file; and `wait`, a span. Every step writes in the trial's tenant unless it names another with `tenant`, and `-` names the broker's default tenant.

A command's run may also name `via`, the service whose API root `{root}` names, `recorder` to have its requests journalled; `env`, environment variables set for the command; `while`, steps run on other threads while the command runs, from a delay or once the recorder has journalled a number of requests that match a pattern; `signal`, `SIGINT` or `SIGTERM` sent to the command the same way; `before`, steps carried out before the command; and `manifests` of its own. The recorder's journal of the trial is cleared before each run, so a run's `requests` are its own.

| Expectation | Asserts |
| --- | --- |
| `exit` | The exit status, 0 unless named, or `"by-retry-rule"`, the status the guide's retry rule gives for what the recorder journalled while a `restart` step of the run restarted Orion; a read that never met the restart fails, since it showed nothing of the rule. |
| `diagnostics` | The reason codes the run summary's `Reasons` block counts, exactly, the same on every stack or by traits. None unless named, so a warning nobody expected fails the trial. |
| `lasted` | How long the command ran at least. |
| `stdout`, `stderr` | A snapshot of the text, or texts it `contains` or `excludes`, after normalisation. |
| `files` | Every file of the run's output folder, its entities sorted by id: `"empty"`, a snapshot, or `sameAs` another scenario's files snapshot on the same stack. |
| `ids` | `"every-entity"`: the run wrote every entity the broker holds, each once. `"every-lasting-entity"`: every entity the broker held both before and after the run, each once. |
| `folder` | A folder or a file of the trial the command wrote, such as a scaffold's mappings, read as JSON5 and normalised, as a snapshot. |
| `ld` | Andromeda's entities in the trial's tenant: `"empty"`, a snapshot, `"same-as-files"`, the files the run wrote, or `history`, a snapshot of every entity's history read from its temporal API. |
| `requests` | The recorder's journal of the run: a snapshot, `sameAs` another scenario's, `exactly` or `endsWith` a list of requests, `includes` or `excludes` a pattern, `apart` every request from the one before by a span, or `secondAfter` the second from the first. |
| `provider` | How many queries the provider received, `exactly` or `atLeast`. |

The placeholders, expanded in the arguments, the manifests, the steps and every file of the scenario's folder as it is copied into the trial's: `{root}`, the API root the run reads; `{host}`, its host and port; `{ld}`, Andromeda's origin; `{tenant}`; `{dir}`, the trial's folder; `{out}`, the run's output folder; `{fixtures}`, the NGSI-v2 fixtures of the pipeline; `{scenarios}`, the scenarios folder; `{provider}`, where Orion reaches the provider for the trial; and `{now}` or `{now+30s}`, the harness's clock when a step runs, as an RFC 3339 instant.

Before a comparison, what differs from one trial to the next is replaced: the trial's folder by `<dir>`, the suite's folders by `<fixtures>` and `<scenarios>`, the tenant by `<tenant>`, the origins of the services by `<orion>`, `<recorder>` and the like, durations and clock times, every instant within a day of the trial by `<instant>`, and the instants a read seeks from in a request by `<seek>`. A fixed instant a scenario's data sets, such as `2026-01-01T10:00:00Z`, is kept.

The catalogue check, an ordinary test of the crate, reads every scenario and refuses one whose id does not match its folder, a scenario of the list that is missing, a file or dataset it names that is not there or does not parse, a command that asserts nothing beyond its exit status, a journal or a retry rule expected of a run that does not go through the recorder, a retry rule without a restart of Orion, a restart in a scenario that does not run alone, `ids` of a run expected to fail, a service used and not named, an unknown stack, a comparison with a scenario that keeps no such snapshot, and a snapshot file no scenario names on any stack. It runs in the `ci` workflow, so a broken scenario fails a pull request rather than the run after the merge.

## Snapshots

Snapshots are `insta` snapshots in the scenario's `snapshots/` folder. One snapshot serves every stack unless the scenario names `snapshotBy`, a list of traits, and then each combination of their values keeps its own, named after them, such as `files@servicePath-false.snap`. A stack that writes something else than the snapshot of its combination fails, so where a release changes what a command does, the scenario names the trait that tells the releases apart. Two runs that name one snapshot assert that they give the same.

To record new snapshots, run the trials with `INSTA_UPDATE=new INSTA_FORCE_PASS=1`: every snapshot that is new or differs is written beside the others as a `.snap.new`, and the trials pass on them. Review them from the checkout with `cargo insta review`, which shows each difference and accepts or rejects it, or `cargo insta accept` once they are read. Run the trials again without those variables to see them pass. A snapshot holds what a broker of a release served, so record it against each stack whose traits give it a combination of its own; the workflow uploads the `.snap.new` files of a failing stack.

## Known failures

A scenario that shows Cassiopeia doing something other than its guide says stays as written and is marked `known`, with the finding's id and what it is. Its trial then passes and prints the failure as known, so the suite stays green while the fix is pending, and fails once the scenario passes, asking for `known` to be removed with the fix.

## In CI

`.github/workflows/broker-suite.yaml` runs on every push to main, that is after each merge, and on dispatch, never on a pull request. A newer push to main cancels the run of the one before it, so only the latest commit is run to its end. Dispatch takes the stacks to run, every one by default, and the profile the binary is built in. A first job builds the binary without default features, as a release archive is built, and the suite's test target; then one job per stack starts it, runs the parallel trials and the serial ones, and stops it. A stack that fails uploads its `.snap.new` files, its compose logs and its trials' folders.

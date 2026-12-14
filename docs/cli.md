# Command-Line Help for `cassiopeia`

This document contains the help content for the `cassiopeia` command-line program.

**Command Overview:**

* [`cassiopeia`↴](#cassiopeia)
* [`cassiopeia sdm`↴](#cassiopeia-sdm)
* [`cassiopeia sdm download`↴](#cassiopeia-sdm-download)
* [`cassiopeia sdm list`↴](#cassiopeia-sdm-list)
* [`cassiopeia sdm search`↴](#cassiopeia-sdm-search)
* [`cassiopeia mapping`↴](#cassiopeia-mapping)
* [`cassiopeia mapping format`↴](#cassiopeia-mapping-format)
* [`cassiopeia mapping convert`↴](#cassiopeia-mapping-convert)
* [`cassiopeia mapping migrate`↴](#cassiopeia-mapping-migrate)
* [`cassiopeia schema`↴](#cassiopeia-schema)
* [`cassiopeia schema dereference`↴](#cassiopeia-schema-dereference)
* [`cassiopeia manifest`↴](#cassiopeia-manifest)
* [`cassiopeia manifest generate`↴](#cassiopeia-manifest-generate)
* [`cassiopeia config`↴](#cassiopeia-config)
* [`cassiopeia config generate`↴](#cassiopeia-config-generate)
* [`cassiopeia map`↴](#cassiopeia-map)
* [`cassiopeia explorer`↴](#cassiopeia-explorer)
* [`cassiopeia wizard`↴](#cassiopeia-wizard)
* [`cassiopeia profile`↴](#cassiopeia-profile)
* [`cassiopeia sensorthings`↴](#cassiopeia-sensorthings)
* [`cassiopeia sensorthings readings`↴](#cassiopeia-sensorthings-readings)
* [`cassiopeia sensorthings cursor`↴](#cassiopeia-sensorthings-cursor)
* [`cassiopeia sensorthings cursor list`↴](#cassiopeia-sensorthings-cursor-list)
* [`cassiopeia sensorthings cursor show`↴](#cassiopeia-sensorthings-cursor-show)
* [`cassiopeia sensorthings cursor reset`↴](#cassiopeia-sensorthings-cursor-reset)
* [`cassiopeia ngsi-v2`↴](#cassiopeia-ngsi-v2)
* [`cassiopeia ngsi-v2 types`↴](#cassiopeia-ngsi-v2-types)
* [`cassiopeia ngsi-v2 scaffold`↴](#cassiopeia-ngsi-v2-scaffold)
* [`cassiopeia ngsi-v2 cursor`↴](#cassiopeia-ngsi-v2-cursor)
* [`cassiopeia ngsi-v2 cursor list`↴](#cassiopeia-ngsi-v2-cursor-list)
* [`cassiopeia ngsi-v2 cursor show`↴](#cassiopeia-ngsi-v2-cursor-show)
* [`cassiopeia ngsi-v2 cursor reset`↴](#cassiopeia-ngsi-v2-cursor-reset)
* [`cassiopeia bugreport`↴](#cassiopeia-bugreport)
* [`cassiopeia feedback`↴](#cassiopeia-feedback)
* [`cassiopeia feedback on`↴](#cassiopeia-feedback-on)
* [`cassiopeia feedback off`↴](#cassiopeia-feedback-off)
* [`cassiopeia feedback status`↴](#cassiopeia-feedback-status)

## `cassiopeia`

Map and transform source data into standards-compliant NGSI-LD entities.

**Usage:** `cassiopeia [OPTIONS] <COMMAND>`

###### **Subcommands:**

* `sdm` — Smart Data Models operations
* `mapping` — Mapping file operations
* `schema` — JSON Schema operations
* `manifest` — Manifest file operations
* `config` — Configuration file operations
* `map` — Map data to a Smart Data Model
* `explorer` — Browse a Smart Data Model schema tree in the terminal
* `wizard` — Author a mapping against a schema in the terminal
* `profile` — Detect the source format of a data file
* `sensorthings` — SensorThings API server operations
* `ngsi-v2` — NGSI-v2 context broker operations
* `bugreport` — Print a diagnostic report to attach when filing a bug
* `feedback` — Turn the occasional feedback notice on or off, or show its status

###### **Options:**

* `-c`, `--config <PATH>` — Path to a configuration file
* `-v`, `--verbose` — Show the full detail of every reported problem



## `cassiopeia sdm`

Smart Data Models operations

**Usage:** `cassiopeia sdm <COMMAND>`

###### **Subcommands:**

* `download` — Download the published schema catalog into the schemas folder
* `list` — List every schema in the stored catalog
* `search` — Search the stored catalog for schemas whose name matches a query



## `cassiopeia sdm download`

Download the published schema catalog into the schemas folder

**Usage:** `cassiopeia sdm download`



## `cassiopeia sdm list`

List every schema in the stored catalog

**Usage:** `cassiopeia sdm list`



## `cassiopeia sdm search`

Search the stored catalog for schemas whose name matches a query

**Usage:** `cassiopeia sdm search <QUERY>`

###### **Arguments:**

* `<QUERY>` — The query to search for



## `cassiopeia mapping`

Mapping file operations

**Usage:** `cassiopeia mapping <COMMAND>`

###### **Subcommands:**

* `format` — Format a JSON5 mapping file
* `convert` — Convert a JSON5 mapping file to plain JSON
* `migrate` — Migrate a mapping format v4 file, or every mapping a manifest references, to mapping format v5, reporting what is not converted exactly



## `cassiopeia mapping format`

Format a JSON5 mapping file

**Usage:** `cassiopeia mapping format [OPTIONS] <MAPPING>`

###### **Arguments:**

* `<MAPPING>` — The mapping file to format

###### **Options:**

* `-r`, `--replace` — Overwrite the file with the formatted content

  Default value: `false`



## `cassiopeia mapping convert`

Convert a JSON5 mapping file to plain JSON

**Usage:** `cassiopeia mapping convert --output <OUTPUT> <MAPPING>`

###### **Arguments:**

* `<MAPPING>` — The JSON5 mapping file to convert

###### **Options:**

* `-o`, `--output <OUTPUT>` — Output path for the converted file



## `cassiopeia mapping migrate`

Migrate a mapping format v4 file, or every mapping a manifest references, to mapping format v5, reporting what is not converted exactly

**Usage:** `cassiopeia mapping migrate [OPTIONS] <MAPPING|--manifest <MANIFEST>>`

###### **Arguments:**

* `<MAPPING>` — The mapping file to migrate

###### **Options:**

* `--manifest <MANIFEST>` — Migrate every mapping this manifest references; files already in v5 are left alone. Needs `--replace` or `--check`, since several mappings cannot be printed as one document
* `-o`, `--output <PATH>` — Write the v5 mapping to this new file instead of standard output
* `-r`, `--replace` — Overwrite each mapping file with its v5 form

  Default value: `false`
* `--idiomatic` — Apply every idiomatic alternative the report suggests, and list the output difference each causes

  Default value: `false`
* `--check` — Write nothing. Exit 0 when every mapping migrates exactly, 1 when the report lists a `changed` or an `applied` finding, 2 when the manifest or a mapping cannot be read

  Default value: `false`



## `cassiopeia schema`

JSON Schema operations

**Usage:** `cassiopeia schema <COMMAND>`

###### **Subcommands:**

* `dereference` — Dereference a JSON Schema, inlining its external references



## `cassiopeia schema dereference`

Dereference a JSON Schema, inlining its external references

**Usage:** `cassiopeia schema dereference <SCHEMA>`

###### **Arguments:**

* `<SCHEMA>` — The JSON Schema file to dereference



## `cassiopeia manifest`

Manifest file operations

**Usage:** `cassiopeia manifest <COMMAND>`

###### **Subcommands:**

* `generate` — Generate a manifest file from command-line arguments



## `cassiopeia manifest generate`

Generate a manifest file from command-line arguments

**Usage:** `cassiopeia manifest generate [OPTIONS] --input <INPUT> --mapping <FILE>`

###### **Options:**

* `-i`, `--input <INPUT>` — Data source file path or URL
* `-m`, `--mapping <FILE>` — JSON5 mapping file defining the transformation rules
* `--input-header <NAME: VALUE>` — Extra HTTP header sent when fetching a remote input, written as `Name: Value`; repeat for several. Typically carries an API key, e.g. `--input-header "X-Api-Key: <key>"`. Refused for a local input. Recorded on the generated manifest as the input's `headers`
* `-t`, `--type <FORMAT>` — Data format of the input source

  Default value: `auto`

  Possible values:
  - `auto`:
    Detect the format from the file extension or the content
  - `csv`:
    Comma-separated values
  - `json`:
    A JSON document: an array of objects, or objects whose arrays of objects nest at any depth
  - `geojson`:
    A `GeoJSON` `FeatureCollection`
  - `kml`:
    Keyhole Markup Language
  - `kmz`:
    Zipped Keyhole Markup Language
  - `grib`:
    WMO GRIB gridded binary (meteorological/climate fields)
  - `shapefile`:
    ESRI Shapefile: a geometry `.shp` with its companion `.dbf`/`.shx`/`.prj`/`.cpg` files
  - `geopackage`:
    OGC `GeoPackage`: a SQLite database holding feature and attribute tables
  - `netcdf`:
    `NetCDF`: the classic CDF-1, CDF-2 and CDF-5 formats and `NetCDF-4` on HDF5
  - `xml`:
    Generic XML
  - `sensorthings`:
    An OGC SensorThings API server, read from its service root, or a snapshot file: the readings one SensorThings read collected, as JSON Lines
  - `ngsi-v2`:
    An NGSI-v2 context broker, read from its API root, or a snapshot file: the entities one read of a broker collected, as JSON Lines

* `--on-failure <MODE>` — How the run reacts to a failed cycle and what it exits with: abort (stop and exit non-zero), continue (run the rest, still exit non-zero), or ignore (run the rest, exit zero). Defaults to abort. Recorded on the generated manifest as `onFailure`
* `-M`, `--manifest-output <FILE>` — Output path for the generated manifest

  Default value: `manifest.json5`
* `-w`, `--writer <WRITER>` — Where to write results: the file system or a Context Broker

  Default value: `file`

  Possible values:
  - `file`:
    Write entities to the file system
  - `context-broker`:
    Send entities to an NGSI-LD context broker

* `-o`, `--output <DIRECTORY>` — Output directory (for the file writer)
* `--framing <FRAMING>` — File framing: a JSON array or line-delimited entities (file writer only)

  Default value: `array`

  Possible values:
  - `array`:
    A single pretty-printed JSON array holding every entity of the type
  - `line-delimited`:
    One compact entity per line, with no surrounding array: append-friendly and re-indent-free

* `--writer-representation <REPRESENTATION>` — NGSI-LD representation for written entities

  Possible values:
  - `normalized`:
    Fully expanded representation carrying every attribute's type and metadata
  - `concise`:
    Compact representation omitting redundant type metadata
  - `simplified`:
    Flat key-value representation without metadata

* `--temporal-representation <REPRESENTATION>` — Temporal output shape. `series` folds each id's observations into one temporal entity with instance arrays (ETSI GS CIM 009 v1.9.1 clause 5.2.20); absent writes current-state (one entity per id, holding per mapping each attribute from the record with its latest `observedAt` and the attributes without one from the newest record; `--broker-operation temporal` sends each observation on its own instead). A general output shape, valid for the file writer and the broker
* `--validation-representation <REPRESENTATION>` — NGSI-LD representation the validator serializes entities in

  Possible values:
  - `normalized`:
    Fully expanded representation carrying every attribute's type and metadata
  - `concise`:
    Compact representation omitting redundant type metadata
  - `simplified`:
    Flat key-value representation without metadata

* `--validation-mode <MODE>` — How strictly schema validation is enforced, overriding the manifest: warn, fail-when-schema, or fail
* `--validation-schema <FILE|URL>` — A custom JSON Schema to validate against (a local file path or an `http(s)` URL), applied to every produced type in place of the Smart Data Models convention. A per-input `schema` in the manifest wins over this
* `-r`, `--validation-report <FILE>` — Write a JSON validation report to the given file path
* `-u`, `--broker-url <URL>` — Context Broker URL (required when --writer is context-broker)
* `--broker-operation <OPERATION>` — Which NGSI-LD operation each request performs (context-broker writer only)

  Default value: `upsert`

  Possible values:
  - `upsert`:
    Batch upsert to `entityOperations/upsert` (clause 5.6.8). The default operation
  - `create`:
    Batch create to `entityOperations/create` (clause 5.6.7)
  - `update`:
    Batch update to `entityOperations/update` (clause 5.6.9)
  - `merge`:
    Batch merge to `entityOperations/merge` (clause 5.6.20)
  - `temporal`:
    Temporal upsert to `temporal/entities` (clause 5.6.11); one entity per request, no batch form

* `--upsert-mode <MODE>` — How a batch upsert reconciles existing entities: replace them or update them in place (context-broker upsert only)

  Default value: `replace`

  Possible values:
  - `replace`:
    Replace each existing entity wholesale (clause 5.6.8 default behaviour)
  - `update`:
    Update the attributes of each existing entity in place (`?options=update`)

* `--attribute-overwrite <OVERWRITE>` — Whether a batch update overwrites existing attributes or preserves them (context-broker update only)

  Default value: `overwrite`

  Possible values:
  - `overwrite`:
    Overwrite existing attributes with the incoming values (clause 5.6.9 default behaviour)
  - `no-overwrite`:
    Preserve existing attributes and add only the missing ones (`?options=noOverwrite`)

* `--atomic` — Spool every entity and push to the broker only after a clean finish (context-broker writer only)

  Default value: `false`
* `--tenant <TENANT>` — NGSILD-Tenant header value for multi-tenant Context Brokers
* `--user-agent <USER_AGENT>` — User-Agent header the broker writer identifies itself with (context-broker writer only). Overrides the build-time default of `cassiopeia/<version>`
* `--output-header <NAME: VALUE>` — Extra HTTP header for Context Broker requests, written as `Name: Value`; repeat for several. Typically carries credentials, e.g. `--output-header "Authorization: Bearer <token>"`
* `-L`, `--link-header` — Send the `@context` via a Link header instead of embedding it in the body

  Default value: `false`
* `-C`, `--context <MODE>` — How to attach the `@context` to written entities

  Default value: `default`

  Possible values:
  - `none`:
    Do not attach any `@context`
  - `default`:
    Resolve the context URL from locally downloaded Smart Data Models
  - `url`:
    Use an explicit context URL
  - `local`:
    Inline a local `.jsonld` file's `@context` into every entity

* `--context-url <URL>` — Explicit `@context` URL (required when --context is url)
* `--context-file <FILE>` — Local `.jsonld` file to inline as the `@context` (required when --context is local)
* `--every <INTERVAL>` — Run at a fixed interval, timezone-independent (e.g. 30s, 5m, 2h)
* `--cron <EXPRESSION>` — Run on a cron schedule, evaluated in UTC (e.g. "0 0 */5 * * *").

   Six fields with seconds precision (second, minute, hour, day-of-month, month, day-of-week) plus an optional seventh year field. A five-field crontab line has no seconds field and will not parse.
* `--at <TIMES>` — Run at fixed times of day, written HH:MM and evaluated in local time (e.g. 14:00,18:00)
* `--repeat <COUNT>` — Maximum number of runs
* `--schedule-duration <DURATION>` — Stop scheduling after this duration (e.g. 2h)
* `--jitter <DURATION>` — Random jitter added to the wait between runs (e.g. 10s)
* `--retry <ATTEMPTS>` — Retry a failed run up to this many times
* `--retry-backoff <DURATION>` — Backoff between retry attempts (default 5s)



## `cassiopeia config`

Configuration file operations

**Usage:** `cassiopeia config <COMMAND>`

###### **Subcommands:**

* `generate` — Scaffold a fully-populated default configuration file at the discovered location



## `cassiopeia config generate`

Scaffold a fully-populated default configuration file at the discovered location

**Usage:** `cassiopeia config generate [OPTIONS]`

###### **Options:**

* `-o`, `--output <FILE>` — Where to write the file. Defaults to `config.toml` in the XDG config directory (or the container config root), which is where a subsequent run auto-discovers it
* `--force` — Overwrite an existing file instead of refusing to clobber it



## `cassiopeia map`

Map data to a Smart Data Model

**Usage:** `cassiopeia map [OPTIONS]`

###### **Options:**

* `-M`, `--manifest <MANIFEST>` — Path to a manifest file; it supplies the run's input, mapping, output, validation, and schedule settings, replacing the corresponding command-line options.

   A manifest describes the whole run, so it is mutually exclusive with every inline run-shaping flag: input, mapping, and type, and every output, context, validation, schedule, and failure-policy flag. Engine knobs that are not part of a run's description (the pipeline mode, the store backends, the memory profile) remain valid alongside it.
* `-i`, `--input <INPUT>` — Data source file path or URL
* `-m`, `--mapping <FILE>` — JSON5 mapping file defining the transformation rules
* `--input-header <NAME: VALUE>` — Extra HTTP header sent when fetching a remote input, written as `Name: Value`; repeat for several. Typically carries an API key, e.g. `--input-header "X-Api-Key: <key>"`. Refused for a local input
* `-t`, `--type <FORMAT>` — Data format of the input source

  Default value: `auto`

  Possible values:
  - `auto`:
    Detect the format from the file extension or the content
  - `csv`:
    Comma-separated values
  - `json`:
    A JSON document: an array of objects, or objects whose arrays of objects nest at any depth
  - `geojson`:
    A `GeoJSON` `FeatureCollection`
  - `kml`:
    Keyhole Markup Language
  - `kmz`:
    Zipped Keyhole Markup Language
  - `grib`:
    WMO GRIB gridded binary (meteorological/climate fields)
  - `shapefile`:
    ESRI Shapefile: a geometry `.shp` with its companion `.dbf`/`.shx`/`.prj`/`.cpg` files
  - `geopackage`:
    OGC `GeoPackage`: a SQLite database holding feature and attribute tables
  - `netcdf`:
    `NetCDF`: the classic CDF-1, CDF-2 and CDF-5 formats and `NetCDF-4` on HDF5
  - `xml`:
    Generic XML
  - `sensorthings`:
    An OGC SensorThings API server, read from its service root, or a snapshot file: the readings one SensorThings read collected, as JSON Lines
  - `ngsi-v2`:
    An NGSI-v2 context broker, read from its API root, or a snapshot file: the entities one read of a broker collected, as JSON Lines

* `--var <KEY=VALUE>` — A run-level variable, written as `KEY=VALUE`; repeat for several. Every mapping in the run can read it as `{{ vars.KEY }}`. Valid alongside `--manifest`, where it overrides a manifest global `vars` of the same name (a per-input `vars` still wins). A repeated key keeps the last value
* `--on-failure <MODE>` — How the run reacts to a failed cycle and what it exits with: abort (stop and exit non-zero), continue (run the rest, still exit non-zero), or ignore (run the rest, exit zero). Defaults to abort
* `--mode <MODE>` — Pipeline processing mode: batch (buffered parallel) or single (immediate per-item)

  Default value: `batch`

  Possible values:
  - `batch`:
    Buffered parallel processing
  - `single`:
    Immediate per-item processing

* `--validation-representation <REPRESENTATION>` — NGSI-LD representation the validator serializes entities in

  Possible values:
  - `normalized`:
    Fully expanded representation carrying every attribute's type and metadata
  - `concise`:
    Compact representation omitting redundant type metadata
  - `simplified`:
    Flat key-value representation without metadata

* `--validation-mode <MODE>` — How strictly schema validation is enforced, overriding the manifest: warn, fail-when-schema, or fail
* `--validation-schema <FILE|URL>` — A custom JSON Schema to validate against (a local file path or an `http(s)` URL), applied to every produced type in place of the Smart Data Models convention. A per-input `schema` in the manifest wins over this
* `-r`, `--validation-report <FILE>` — Write a JSON validation report to the given file path
* `-w`, `--writer <WRITER>` — Where to write results: the file system or a Context Broker

  Default value: `file`

  Possible values:
  - `file`:
    Write entities to the file system
  - `context-broker`:
    Send entities to an NGSI-LD context broker

* `-o`, `--output <DIRECTORY>` — Output directory (required when --writer is file)
* `--framing <FRAMING>` — File framing: a JSON array or line-delimited entities (file writer only)

  Default value: `array`

  Possible values:
  - `array`:
    A single pretty-printed JSON array holding every entity of the type
  - `line-delimited`:
    One compact entity per line, with no surrounding array: append-friendly and re-indent-free

* `--writer-representation <REPRESENTATION>` — NGSI-LD representation for written entities

  Possible values:
  - `normalized`:
    Fully expanded representation carrying every attribute's type and metadata
  - `concise`:
    Compact representation omitting redundant type metadata
  - `simplified`:
    Flat key-value representation without metadata

* `--temporal-representation <REPRESENTATION>` — Temporal output shape. `series` folds each id's observations into one temporal entity with instance arrays (ETSI GS CIM 009 v1.9.1 clause 5.2.20); absent writes current-state (one entity per id, holding per mapping each attribute from the record with its latest `observedAt` and the attributes without one from the newest record; `--broker-operation temporal` sends each observation on its own instead). A general output shape, valid for the file writer and the broker
* `-u`, `--broker-url <URL>` — Context Broker URL (required when --writer is context-broker)
* `--broker-operation <OPERATION>` — Which NGSI-LD operation each request performs (context-broker writer only)

  Default value: `upsert`

  Possible values:
  - `upsert`:
    Batch upsert to `entityOperations/upsert` (clause 5.6.8). The default operation
  - `create`:
    Batch create to `entityOperations/create` (clause 5.6.7)
  - `update`:
    Batch update to `entityOperations/update` (clause 5.6.9)
  - `merge`:
    Batch merge to `entityOperations/merge` (clause 5.6.20)
  - `temporal`:
    Temporal upsert to `temporal/entities` (clause 5.6.11); one entity per request, no batch form

* `--upsert-mode <MODE>` — How a batch upsert reconciles existing entities: replace them or update them in place (context-broker upsert only)

  Default value: `replace`

  Possible values:
  - `replace`:
    Replace each existing entity wholesale (clause 5.6.8 default behaviour)
  - `update`:
    Update the attributes of each existing entity in place (`?options=update`)

* `--attribute-overwrite <OVERWRITE>` — Whether a batch update overwrites existing attributes or preserves them (context-broker update only)

  Default value: `overwrite`

  Possible values:
  - `overwrite`:
    Overwrite existing attributes with the incoming values (clause 5.6.9 default behaviour)
  - `no-overwrite`:
    Preserve existing attributes and add only the missing ones (`?options=noOverwrite`)

* `--atomic` — Spool every entity and push to the broker only after a clean finish (context-broker writer only)

  Default value: `false`
* `--tenant <TENANT>` — NGSILD-Tenant header value for multi-tenant Context Brokers
* `--user-agent <USER_AGENT>` — User-Agent header the broker writer identifies itself with (context-broker writer only). Overrides the build-time default of `cassiopeia/<version>`
* `--output-header <NAME: VALUE>` — Extra HTTP header for Context Broker requests, written as `Name: Value`; repeat for several. Typically carries credentials, e.g. `--output-header "Authorization: Bearer <token>"`
* `-L`, `--link-header` — Send the `@context` via a Link header instead of embedding it in the body

  Default value: `false`
* `-C`, `--context <MODE>` — How to attach the `@context` to written entities

  Default value: `default`

  Possible values:
  - `none`:
    Do not attach any `@context`
  - `default`:
    Resolve the context URL from locally downloaded Smart Data Models
  - `url`:
    Use an explicit context URL
  - `local`:
    Inline a local `.jsonld` file's `@context` into every entity

* `--context-url <URL>` — Explicit `@context` URL (required when --context is url)
* `--context-file <FILE>` — Local `.jsonld` file to inline as the `@context` (required when --context is local)
* `-e`, `--entity-store <STORE>` — Entity store backend for the resolver (overrides config)

  Possible values:
  - `dashmap`:
    An in-memory concurrent hash map: the fastest option, and the one that uses the most memory
  - `redb`:
    A disk-backed embedded store, for runs whose count does not fit in memory

* `--relationship-store <STORE>` — Relationship store backend for the resolver (overrides config)

  Possible values:
  - `dashmap`:
    An in-memory concurrent hash map: the fastest option, and the one that uses the most memory
  - `redb`:
    A disk-backed embedded store, for runs whose count does not fit in memory

* `--low-memory` — Use the low-memory pipeline profile for large feeds on constrained hosts
* `--batch-size <COUNT>` — How many records or entities a stage hands to the next in one batch (overrides config)
* `--channel-capacity <COUNT|none>` — How many batches may wait between two stages before the producer blocks, or `none` for unbounded handoffs (overrides config)
* `--threads <COUNT>` — How many worker threads the parallel stages share (overrides config). Defaults to the machine's performance-core count on hybrid hardware, every logical processor otherwise
* `--every <INTERVAL>` — Run at a fixed interval, timezone-independent (e.g. 30s, 5m, 2h)
* `--cron <EXPRESSION>` — Run on a cron schedule, evaluated in UTC (e.g. "0 0 */5 * * *").

   Six fields with seconds precision (second, minute, hour, day-of-month, month, day-of-week) plus an optional seventh year field. A five-field crontab line has no seconds field and will not parse.
* `--at <TIMES>` — Run at fixed times of day, written HH:MM and evaluated in local time (e.g. 14:00,18:00)
* `--repeat <COUNT>` — Maximum number of runs
* `--schedule-duration <DURATION>` — Stop scheduling after this duration (e.g. 2h)
* `--jitter <DURATION>` — Random jitter added to the wait between runs (e.g. 10s)
* `--retry <ATTEMPTS>` — Retry a failed run up to this many times
* `--retry-backoff <DURATION>` — Backoff between retry attempts (default 5s)



## `cassiopeia explorer`

Browse a Smart Data Model schema tree in the terminal

**Usage:** `cassiopeia explorer [OPTIONS]`

###### **Options:**

* `--light` — Use the light theme instead of the dark theme

  Default value: `false`



## `cassiopeia wizard`

Author a mapping against a schema in the terminal

**Usage:** `cassiopeia wizard [OPTIONS]`

###### **Options:**

* `--light` — Use the light theme instead of the dark theme

  Default value: `false`



## `cassiopeia profile`

Detect the source format of a data file

**Usage:** `cassiopeia profile <FILE>`

###### **Arguments:**

* `<FILE>` — The file to profile



## `cassiopeia sensorthings`

SensorThings API server operations

**Usage:** `cassiopeia sensorthings <COMMAND>`

###### **Subcommands:**

* `readings` — List the readings a SensorThings API server offers
* `cursor` — Inspect and reset the cursors of incremental reads



## `cassiopeia sensorthings readings`

List the readings a SensorThings API server offers.

Prints one row per `ObservedProperty` name, the name a mapping reads as `readings.<name>`, with the units of its readings, the UN/CEFACT codes `cefact_unit` resolves them to (`unknown` for one it does not resolve), the number of its Datastreams, the number of `MultiDatastreams` with an element of the name, and the number of Things that hold more than one reading of the name. `MultiDatastreams` are listed when the server's service root lists them.

**Usage:** `cassiopeia sensorthings readings [OPTIONS] <SERVICE_ROOT>`

###### **Arguments:**

* `<SERVICE_ROOT>` — The server's service root, ending with the version it serves, such as `https://api-samenmeten.rivm.nl/v1.0`. It carries no credentials: send them with `--input-header`

###### **Options:**

* `--datastreams <EXPRESSION>` — An `OData` `$filter` over Datastreams that selects the Datastreams listed, such as `ObservedProperty/name eq 'pm10'`; every Datastream when absent
* `--multi-datastreams <EXPRESSION>` — An `OData` `$filter` over `MultiDatastreams` that selects the `MultiDatastreams` listed, such as `startswith(name,'ws-')`; every `MultiDatastream` when absent
* `--input-header <NAME: VALUE>` — Extra HTTP header sent when fetching a remote input, written as `Name: Value`; repeat for several. Typically carries an API key, e.g. `--input-header "X-Api-Key: <key>"`. Refused for a local input



## `cassiopeia sensorthings cursor`

Inspect and reset the cursors of incremental reads

**Usage:** `cassiopeia sensorthings cursor <COMMAND>`

###### **Subcommands:**

* `list` — List the SensorThings cursors in the cursors folder
* `show` — Show the position a cursor keeps for each data stream and each Thing
* `reset` — Reset a cursor, so the next cycle reads its data streams and Things again from a chosen point



## `cassiopeia sensorthings cursor list`

List the SensorThings cursors in the cursors folder.

Prints one row per cursor: its name, the service root its positions were read from, the number of data streams it holds a position for, and the oldest and newest of their high-water marks, `-` for a cursor without positions. A cursor of another kind of input is left out.

**Usage:** `cassiopeia sensorthings cursor list`



## `cassiopeia sensorthings cursor show`

Show the position a cursor keeps for each data stream and each Thing.

Prints the service root, then one row per position, Datastreams first, then `MultiDatastreams`, then Things: its kind, `datastream`, `multi-datastream` or `thing`, its id, its high-water mark, the number of Observations or `HistoricalLocations` it has seen within the lookback, the start of the last cycle that listed it, and the start of the first cycle that no longer listed it, `-` while it is listed.

**Usage:** `cassiopeia sensorthings cursor show <CURSOR>`

###### **Arguments:**

* `<CURSOR>` — The cursor, as an input's `read.incremental.cursor` names it, such as `air-quality`



## `cassiopeia sensorthings cursor reset`

Reset a cursor, so the next cycle reads its data streams and Things again from a chosen point.

Without `--to`, removes the positions, so the next cycle starts each data stream and Thing at the input's `initial` point. With `--to`, sets their high-water marks to the target and forgets the Observations and `HistoricalLocations` they have seen, so the next cycle reads each from the target minus the lookback.

**Usage:** `cassiopeia sensorthings cursor reset [OPTIONS] <CURSOR>`

###### **Arguments:**

* `<CURSOR>` — The cursor, as an input's `read.incremental.cursor` names it, such as `air-quality`

###### **Options:**

* `--to <INSTANT|DURATION>` — Set the high-water mark of each position reset to this RFC 3339 instant, or to this span before now, such as `1h`, and forget what it has seen; without it, remove each position reset. A target after now is refused
* `--datastream <ID>` — Reset only the Datastream with this id, as `cursor show` prints it; every data stream and Thing when none of this, `--multi-datastream` and `--thing` is given
* `--multi-datastream <ID>` — Reset only the `MultiDatastream` with this id, as `cursor show` prints it. A Datastream with the same id keeps its position
* `--thing <ID>` — Reset only the position of the `HistoricalLocations` of the Thing with this id, as `cursor show` prints it. The data streams of the Thing keep theirs



## `cassiopeia ngsi-v2`

NGSI-v2 context broker operations

**Usage:** `cassiopeia ngsi-v2 <COMMAND>`

###### **Subcommands:**

* `types` — List the entity types an NGSI-v2 broker holds
* `scaffold` — Write a first mapping per entity type from an NGSI-v2 broker or snapshot
* `cursor` — Inspect and reset the cursors of incremental reads



## `cassiopeia ngsi-v2 types`

List the entity types an NGSI-v2 broker holds.

Prints one row per entity type and attribute, sorted by type, then by attribute: the type, the number of its entities the broker counts in the tenant and the service paths asked for, the attribute, and every type the broker found for the attribute, in its order. A type without attributes is one row with `-` in the last two columns. The listing asks the broker's `/types` page by page, by offset, so a type created or removed while it is listed can be repeated or missed: it is a view of the broker, not a read of it.

**Usage:** `cassiopeia ngsi-v2 types [OPTIONS] <API_ROOT>`

###### **Arguments:**

* `<API_ROOT>` — The broker's API root, ending in `/v2`, such as `https://orion.example.org/v2`. It carries no credentials: send them with `--input-header`

###### **Options:**

* `--tenant <NAME>` — The tenant read, sent as `Fiware-Service`, as the `tenant` setting of an `ngsi-v2` input names it; the broker's default tenant when absent
* `--service-path <PATH>` — A service path read, sent in `Fiware-ServicePath`, as the `servicePaths` setting of an `ngsi-v2` input names it, such as `/Madrid/#`; repeat for up to ten. Every path when absent
* `--input-header <NAME: VALUE>` — Extra HTTP header sent with every request, written as `Name: Value`; repeat for several. Typically carries a token, e.g. `--input-header "X-Auth-Token: <token>"`. `Fiware-Service` and `Fiware-ServicePath` are refused: give them with `--tenant` and `--service-path`



## `cassiopeia ngsi-v2 scaffold`

Write a first mapping per entity type from an NGSI-v2 broker or snapshot.

From a broker, it lists the entity types as `ngsi-v2 types` does, then asks for up to `--sample` entities of each type written, the oldest, in one request per type: one listing and one request per type, and against a broker older than Orion 3.1.0, which refuses `options=skipForwarding`, a registrations check before and after each type's request. The listing gives the types, their attributes and the counts; the sample the metadata, the service paths and the shape of the values. From a snapshot, it reads every entity, one at a time.

It writes one mapping in format v5 per entity type, `<DIRECTORY>/<type>.json5`, named after the NGSI-LD type the mapping writes and followed by `_2`, `_3` and so on where the list, or a mapping before it, has that file name compared without regard to case, and `<DIRECTORY>/mappings.json5`, a `mappings` list ready to paste into an `ngsi-v2` input, whose `collection` is each type as the broker serves it, and whose `mapping` names its file. Every request is made before any file is written, and a file already there is never overwritten: the command fails naming it before it writes anything. It prints one line for each thing it could not decide or had to change, naming the entity type and the attribute or metadata, and exits with success: such a line is a note for whoever reads the mappings, not an error. The mappings are a starting point a person reads before they run.

**Usage:** `cassiopeia ngsi-v2 scaffold [OPTIONS] --output <DIRECTORY> <API_ROOT|SNAPSHOT>`

###### **Arguments:**

* `<API_ROOT|SNAPSHOT>` — The broker's API root, ending in `/v2`, such as `https://orion.example.org/v2`, or the path of a snapshot, as an `ngsi-v2` input's run writes one: an `http` or `https` URL is an API root, and anything else, a `file:` URL among them, a path

###### **Options:**

* `-o`, `--output <DIRECTORY>` — The folder the mappings and their list are written into, created when missing
* `--type <TYPE>` — An entity type to write a mapping for, as the broker serves it, such as `Room-1`; repeat for several. Every type of the broker or the snapshot when absent. A type the broker does not list, or the snapshot holds no entity of, is refused
* `--sample <COUNT>` — The most entities of each type asked for from a broker, 1 to 1000; 100 when absent. The oldest are asked for, in one request per type. Refused with a snapshot
* `--percent-decode` — Read every value that was text through `percent_decode`: the value of a Property, a sub-attribute's value and a `unitCode`. For a broker whose producers percent-encode the characters Orion refuses in a value
* `--tenant <NAME>` — The tenant read, sent as `Fiware-Service`, as the `tenant` setting of an `ngsi-v2` input names it; the broker's default tenant when absent
* `--service-path <PATH>` — A service path read, sent in `Fiware-ServicePath`, as the `servicePaths` setting of an `ngsi-v2` input names it, such as `/Madrid/#`; repeat for up to ten. Every path when absent
* `--input-header <NAME: VALUE>` — Extra HTTP header sent with every request, written as `Name: Value`; repeat for several. Typically carries a token, e.g. `--input-header "X-Auth-Token: <token>"`. `Fiware-Service` and `Fiware-ServicePath` are refused: give them with `--tenant` and `--service-path`



## `cassiopeia ngsi-v2 cursor`

Inspect and reset the cursors of incremental reads

**Usage:** `cassiopeia ngsi-v2 cursor <COMMAND>`

###### **Subcommands:**

* `list` — List the NGSI-v2 cursors in the cursors folder
* `show` — Show the broker, the selection and the position a cursor keeps
* `reset` — Reset a cursor, so the next cycle reads the broker again from a chosen point



## `cassiopeia ngsi-v2 cursor list`

List the NGSI-v2 cursors in the cursors folder.

Prints one row per cursor: its name, the API root and the tenant its position was read from, `-` for the default tenant, its high-water mark, `-` for a cursor without a position, and the number of entities it holds as seen. A cursor of another kind of input is left out.

**Usage:** `cassiopeia ngsi-v2 cursor list`



## `cassiopeia ngsi-v2 cursor show`

Show the broker, the selection and the position a cursor keeps.

Prints one line each for the API root, the tenant, the selection the cursor recorded, its high-water mark and the number of entities it holds as seen; `-` for the default tenant, for a selection not recorded yet and for a cursor without a position.

**Usage:** `cassiopeia ngsi-v2 cursor show <CURSOR>`

###### **Arguments:**

* `<CURSOR>` — The cursor, as an input's `read.incremental.cursor` names it, such as `air-quality`



## `cassiopeia ngsi-v2 cursor reset`

Reset a cursor, so the next cycle reads the broker again from a chosen point.

Without `--to`, removes the position, so the next cycle starts at the input's `initial` point, or reads every selected entity when it has none. With `--to`, sets the high-water mark to the target and forgets the entities seen, so the next cycle reads from the target minus the lookback. The cursor keeps its API root, its tenant and the selection it recorded, so an input whose selection differs from that one still starts the read again.

**Usage:** `cassiopeia ngsi-v2 cursor reset [OPTIONS] <CURSOR>`

###### **Arguments:**

* `<CURSOR>` — The cursor, as an input's `read.incremental.cursor` names it, such as `air-quality`

###### **Options:**

* `--to <INSTANT|DURATION>` — Set the high-water mark of each position reset to this RFC 3339 instant, or to this span before now, such as `1h`, and forget what it has seen; without it, remove each position reset. A target after now is refused



## `cassiopeia bugreport`

Print a diagnostic report to attach when filing a bug

**Usage:** `cassiopeia bugreport`



## `cassiopeia feedback`

Turn the occasional feedback notice on or off, or show its status

**Usage:** `cassiopeia feedback <COMMAND>`

###### **Subcommands:**

* `on` — Allow the occasional feedback notice again
* `off` — Stop feedback notices for good
* `status` — Show whether feedback notices are on, what is counted, and whether the next one is due or what holds it back



## `cassiopeia feedback on`

Allow the occasional feedback notice again

**Usage:** `cassiopeia feedback on`



## `cassiopeia feedback off`

Stop feedback notices for good

**Usage:** `cassiopeia feedback off`



## `cassiopeia feedback status`

Show whether feedback notices are on, what is counted, and whether the next one is due or what holds it back

**Usage:** `cassiopeia feedback status`



<hr/>

<small><i>
    This document was generated automatically by
    <a href="https://crates.io/crates/clap-markdown"><code>clap-markdown</code></a>.
</i></small>

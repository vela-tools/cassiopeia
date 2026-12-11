# Running Cassiopeia

`cassiopeia map` runs the pipeline. It reads a source, maps each record to an NGSI-LD entity, validates the result, and writes the entities to files or a context broker. This guide walks through that command and its sibling commands by task. It explains what each capability does, when to use it, and which flags control it. It is not an exhaustive flag reference. `cassiopeia map --help` lists every flag with its current default, and the linked topic pages cover the details.

## Two ways to run

A run is described either by inline flags or by a manifest. The two forms are mutually exclusive. Inline flags spell out the whole run on the command line:

~~~bash
cassiopeia map --input stations.csv --mapping station.json5 --output out
~~~

A manifest packages the same description, including inputs, output, validation, and schedule, into a reusable file. Run it with `--manifest` (`-M`):

~~~bash
cassiopeia map --manifest run.json5
~~~

Because a manifest describes the entire run, it conflicts with every inline run-shaping flag. Mixing `--manifest` with an inline flag such as `--output` or `--validation-mode` is a parse error, not a silent override. Engine knobs and the global `--config` are exceptions. They tune *how* the pipeline executes rather than *what* the run does, so they remain valid alongside a manifest. See [Control how the run behaves](#control-how-the-run-behaves).

Many run settings have two equivalent forms: a command-line flag and a manifest field. Examples include `--validation-mode` and `output.validation`, and `--on-failure` and the top-level `onFailure`. This guide names both forms. The manifest field reference is in the [manifest guide](manifest.md).

## Choose the source

Every run needs an input and a mapping that shapes it:

- `--input` (`-i`): the data source, a local file path or an `http`/`https` URL.
- `--input-header`: an extra request header sent when fetching a remote input, written `"Name: Value"`. Repeat the flag for several headers. This is where a source's API key goes, for example `--input-header "X-Api-Key: <key>"`. A local input refuses it. The manifest form is the input's `headers` (see the [manifest guide](manifest.md#per-input-headers)).
- `--mapping` (`-m`): the JSON5 mapping file that defines the transformation rules.
- `--type` (`-t`): the source format. It defaults to `auto`, which detects the format from the content, so you rarely need to set it. Give it explicitly when detection cannot tell, such as with a headerless CSV, or when you want to force a specific reader. The accepted values are `auto`, `csv`, `json`, `geojson`, `kml`, `kmz`, `grib`, `shapefile`, `geopackage`, `netcdf`, `xml`, `sensorthings`, and `ngsi-v2`. With a URL, `sensorthings` reads the server whose service root it is, and `ngsi-v2` the broker whose API root it is, each with its default settings, rather than fetching the URL as one file (see [Reading a server](source-formats.md#reading-a-server) and [Reading a broker](source-formats.md#reading-a-broker)). A URL is never detected as either, so give `-t` for them. A SensorThings or NGSI-v2 snapshot file at a URL is read with `-t auto`, which fetches it as one file and detects it from its header line.

The [source-format guide](source-formats.md) describes the records each format produces and how detection works.

A local input is read where it is. A remote input is downloaded first, into a scratch folder in the system temporary folder: `TMPDIR` on Linux and macOS (`/tmp` when it is unset), `TMP` or `TEMP` on Windows. A SensorThings or NGSI-v2 read writes its snapshot there too. Each attempt at a cycle, a retried one included, creates its own scratch folder, named `cassiopeia-` and a random suffix, and removes it with everything in it when the attempt ends, whether it completed, failed, or was stopped. The scratch folder, and every other folder Cassiopeia makes in the temporary folder, such as the one a zipped Shapefile is unpacked into or those of the disk-backed stores, opens only to the user running Cassiopeia (mode `0700` on Linux and macOS), so other users of a shared temporary folder cannot read what a run keeps there. The temporary folder therefore needs room for one cycle's downloads at a time, and a run leaves nothing in it.

## Choose the destination

`--writer` (`-w`) selects where entities go: `file` (the default) or `context-broker`.

### Write to files

A file run needs an output directory and can optionally set a framing:

- `--output` (`-o`): the output directory. Required when the writer is `file`. Cassiopeia writes one file per entity type.
- `--framing`: `array` (the default) writes one JSON array per type; `line-delimited` writes one entity per line, which suits streaming and append-oriented tools.

~~~bash
cassiopeia map -i stations.csv -m station.json5 -o out --framing line-delimited
~~~

The [output guide](output.md#write-to-files) covers the file-name and extension rules in full.

### Send to a broker

A broker run needs the broker URL and can optionally set options for each HTTP request:

- `--broker-url` (`-u`): the broker base URL. Required when the writer is `context-broker`.
- `--broker-operation`: the NGSI-LD operation each request performs. One of:

  | Value | Use it for |
  | --- | --- |
  | `upsert` | Ordinary bulk delivery. The default. |
  | `create` | Inserting entities that must not already exist. |
  | `update` | Updating attributes of existing entities. |
  | `merge` | Merging incoming attributes into existing entities. |
  | `temporal` | Posting to the temporal API, one entity per request. |

- `--upsert-mode`: for `upsert`, whether an existing entity is replaced wholesale (`replace`, the default) or updated in place (`update`).
- `--attribute-overwrite`: for `update`, whether existing attributes are overwritten (`overwrite`, the default) or preserved (`no-overwrite`).
- `--atomic`: spool every entity locally and push it to the broker only after a clean finish, so a failed run delivers nothing. Without it, entities stream to the broker as they are produced.
- `--tenant`: the `NGSILD-Tenant` header for a multi-tenant broker.
- `--user-agent`: override the default `User-Agent` the writer sends.
- `--output-header`: an extra request header, written `"Name: Value"`. Repeat the flag for several headers. This is where broker credentials go, for example `--output-header "Authorization: Bearer <token>"`.
- `--link-header` (`-L`): send `@context` in a `Link` header instead of embedding it in each entity body.

~~~bash
cassiopeia map -i readings.json -m reading.json5 \
    --writer context-broker \
    --broker-url http://localhost:1026/ \
    --broker-operation upsert \
    --output-header "Authorization: Bearer replace-me"
~~~

The [output guide](output.md#send-to-a-context-broker) documents the operations, [atomic delivery](output.md#streaming-and-atomic-delivery), and [context delivery](output.md#context-delivery) in full.

## Shape the entities

Two flags shape the entities themselves, independently of the destination:

- `--writer-representation`: the NGSI-LD representation for written entities: `normalized` (the default), `concise`, or `simplified`. Choose it for whatever consumes the output.
- `--temporal-representation`: the temporal output shape. `series` folds each base ID's observations into a single temporal entity with time-ordered instance arrays (an EntityTemporal, ETSI GS CIM 009 v1.9.1 clause 5.2.20); absent writes current-state, with one entity per ID holding, per mapping, each attribute from the record with its latest `observedAt` and the attributes without one from the newest record, so only the latest observation of each attribute is written. This applies to file and broker writers. It is **not** the same as `--broker-operation temporal`: this flag shapes the output, while the broker operation selects the temporal endpoint and, without `series`, sends each observation to it on its own. A `series` representation against a broker requires `--broker-operation temporal`.

The [representation guide](representation.md) explains how the written representation stays independent of the one validation checks; the [output guide](output.md#temporal-output) explains the temporal shapes.

## Attach `@context`

`--context` (`-C`) selects how Cassiopeia attaches the JSON-LD `@context`:

| Mode | Meaning |
| --- | --- |
| `none` | Attach no `@context`. |
| `default` | Resolve the context for the mapped data model from the local Smart Data Models catalog. The default. |
| `url` | Use an explicit remote URL, given with `--context-url`. |
| `local` | Inline a local `.jsonld` file, given with `--context-file`. |

`--context-url` is required when the mode is `url`, and `--context-file` is required when the mode is `local`. This mode and argument form is specific to the command line. A manifest instead carries `context` as a single string that is read by content (see the [manifest guide](manifest.md#per-input-context)). The [output guide](output.md#deliver-context) explains how the resolved context reaches a file body or a broker request, and what a [local context file](output.md#local-context-files) must hold. A local file Cassiopeia cannot attach fails the run before anything is written.

## Validate

Validation checks each entity against its data model's JSON Schema before writing. Use these command-line controls:

- `--validation-mode`: how strict a failure is: `warn`, `fail-when-schema` (the default), or `fail`.
- `--validation-representation`: the representation used to check entities. It defaults to the key-values (simplified) form described by the schemas.
- `--validation-report` (`-r`): write a JSON validation report to the given path.

The [validation guide](validation.md) covers the modes, the outcome matrix, and where schemas come from.

## Handle failures

A cycle fails when a stage reports a fatal error, such as a validation abort under `--validation-mode fail` or a write that cannot be completed. When several inputs fail in one cycle, the cycle fails with the error of the input the manifest lists first, once every input before it has been read, so the same inputs fail a run with the same error every time. A cycle in which any input fails writes nothing, of that input or of any other, to files or to a broker, and moves no cursor: a cycle reads every input before it writes, since the resolver merges the entities of all of them. `--on-failure` decides what the *run* does next and which exit status it returns, never what the failed cycle writes, so an input that must be written whatever another one does belongs in a run of its own. The same policy governs one-shot runs and repeating schedules. Its manifest equivalent is the top-level `onFailure` field. Like `--validation-mode`, the flag shapes the run and is mutually exclusive with `--manifest`.

| `--on-failure` | Scheduled run: after a failed cycle | One-shot run | Process exit |
| --- | --- | --- | --- |
| `abort` (the default) | stop the schedule immediately | the single cycle fails | non-zero |
| `continue` | log it, run the remaining cycles | finish | non-zero if **any** cycle failed |
| `ignore` | log it, run the remaining cycles | finish | **zero** always |

Warnings never fail a run. `--validation-mode warn` and the missing-schema warning under the default `fail-when-schema` mode both leave the process at exit 0 under every `--on-failure` mode.

### Exit status

Cassiopeia reports a run's outcome to the OS, so it can act as a CI gate. Exit `0` means success, with warnings allowed. A non-zero exit means a fatal abort under `abort` or `continue`. `ignore` always exits `0`. The run summary's `errors` and `warnings` counts reflect the failures used to determine the exit status. A run you stop also exits `0`, as described under [Stop a run](#stop-a-run).

### Stop a run

Ctrl+C stops a run. SIGTERM stops it the same way; `kill`, `docker stop`, Kubernetes and systemd send it. SIGHUP, which a closed terminal or SSH session sends, does so too. The current cycle ends at its next stopping point: a SensorThings read and a read of an NGSI-v2 broker end before their next request, and every other stage ends before its next batch. A request already sent is answered first, so a slow server can delay the stop. What the cycle already wrote to files or to a broker with `atomicity: "streaming"` stays written. A broker output with `atomicity: "atomic"` sends nothing, and no cursor moves, so the next run reads the cycle's readings again.

A scheduled cycle that a stop cut short is reported as stopped, such as `• [14:18:14] #00001 stopped (2.12s)`, and a one-shot run that a stop cut short reports `• Run stopped (2.12s)`. A stop between two cycles reports no cycle at all. A scheduled run then ends with `• Schedule finished`. A stop is not a failure: the run summary counts no error for it, a stopped cycle is not retried, `--on-failure` does not apply to it, and the process exits with status `0`.

### Read the run summary

When a run counted any errors or warnings, the summary ends with a `Reasons` block naming what they were:

~~~text
Reasons
  reason                  count  example
  broker-entity-rejected    142  attribute 'dateObserved' is not a valid DateTime
  schema-nonconformant       18  /temperature: required property missing
~~~

Each row is one reason code, how many occurrences it accounted for, and one example of it. The codes are stable, so they can be grepped for and quoted in a bug report, and [Diagnostic codes](diagnostic-codes.md) explains each one. The rows are ordered worst first: errors before warnings, and within each, the loudest reason first.

The block is drawn only when the run actually counted something to explain. A clean run ends at the counters.

### Get help with a failure

When a run ends on a fatal error and standard error is a terminal outside continuous integration, Cassiopeia prints two more lines under the error. The first links to the entry of the error's reason code in [Diagnostic codes](diagnostic-codes.md), and the second says where to ask about it:

~~~text
What run-mapping-unusable means: https://vela-tools.github.io/cassiopeia/docs/reference/diagnostic-codes#run-mapping-unusable
Stuck on run-mapping-unusable? Ask at https://github.com/vela-tools/cassiopeia/discussions and paste this error, or write privately to <mailbox>
~~~

A failure at a server the run talks to, such as a broker that rejected entities or a schema catalog that could not be downloaded, gets a second line that asks which server and version it was instead. The lines for a given failure are always the same, so running the same failing command again prints the same words.

The lines are part of the error, not a [feedback notice](feedback-notices.md): `cassiopeia feedback off` and `CASSIOPEIA_FEEDBACK_NOTICES` do not hide them, and nothing is counted or stored for them. Redirected or captured output and runs in continuous integration never get them, so logs and scripts carry the error alone. A panic gets no such lines, because the crash report it prints already says where to send it.

An error shows each value read from the environment as its placeholder, as [Environment variables](manifest.md#environment-variables) describes, but it can still name files, URLs and values from your data. Anything you cannot post in public goes to the private address the second line names.

### Mapping problems

Cassiopeia checks every template in a mapping when it loads the mapping. A template it cannot compile fails the cycle before any record is read, and `--on-failure` decides the exit status as for any other failed cycle. The error names the template's place in the mapping and the mapping file, and its second line says what to change:

~~~text
× The attribute `station` template in the mapping document at 'station.json5' cannot be compiled
  ╰─ `station-id` in `{{ station-id }}` is ambiguous: write `this['station-id']` to read the field, or `station - id` to subtract
~~~

A geometry declaration that could never run is rejected at load time the same way, naming the attribute: a `GeoProperty` whose `transformation` produces no geometry, such as `string`, a `geometry` block on an attribute whose value is never converted to a geometry, and a `geometry` conversion that cannot produce the declared type. See [GeoProperty](mapping-v4.md#geoproperty).

A format v5 document that breaks a rule of [Write a mapping](mapping.md) does not load either. The error names the mapping file, the declaration by its path, and the reason, as in ``The mapping document at 'stations.json5' cannot load: `station.temperature.obsevedAt` is a string, but a sub-attribute is an attribute declaration object, or an array of them``. A document whose `version` is neither `v4` nor `v5`, or that declares none, does not load, and the error names both versions Cassiopeia reads.

A mapping written in format v4 loads, and does not stop the run, but the format is deprecated. Cassiopeia warns about each format v4 mapping file when it loads it, once per run and before any record is read. The first line names the mapping file and the release that removes the format, and the second the command that converts the file:

~~~text
! Mapping `stations.json5` uses mapping format v4, which Cassiopeia 1.7.0 removes
  ╰─ Convert it with `cassiopeia mapping migrate stations.json5`. If something it relies on can't be written in v5, open an issue in the Cassiopeia repository before 1.7.0
~~~

A key a mapping declares that has no effect does not stop the run. Cassiopeia warns about each one when it loads the mapping, once per mapping file per run and before any record is read, and the mapping runs as if the key were absent. The first line names the mapping file and the top-level attribute, and the second names the declaration and the key:

~~~text
! Attribute `temperature` in the mapping document at 'sensors.json5' declares a key that has no effect
  ╰─ `temperature` declares `transformaton`, which it does not read: correct the key or remove it
~~~

| Code | What happened |
| --- | --- |
| `mapping-format-deprecated` | A mapping is written in format v4, which is deprecated. One warning per mapping file per run names the file, the release that removes the format, and the `cassiopeia mapping migrate` command that converts the file. See [Mapping format support](mapping-format-support.md). |
| `mapping-v4-key-without-effect` | A mapping declares a key that has no effect where it is declared: a target's `sourceField` or `idPattern`, which nothing reads, since a relationship's object is the entity its `source` names, or a `syntheticEntity` anywhere but on a top-level `Relationship` or `ListRelationship`, which writes no entity. One warning per key names the attribute and the key. See [Emit a related entity](mapping-v4.md#emit-a-related-entity). |
| `mapping-v4-unknown-key` | An attribute, a sub-attribute, a member under `mappings`, a `languageMap` entry, an instance, or a target declares a key it does not read, such as a misspelled `transformaton`, so the key has no effect. One warning per key names the declaration, such as `temperature.observedAt`, `address[street]`, instance 2 of `forecast`, or the `en` entry of the `languageMap` of `label`, and the key. An unknown key at the top level of the mapping, in `identity`, or in a `syntheticEntity` body refuses the mapping instead. See [The document shape](mapping-v4.md#the-document-shape). |

Problems that depend on one record's data, on the rows and header of one CSV file, on one table of a GeoPackage, on how far a SensorThings server was read and what it served, or on what an NGSI-v2 broker served, do not stop the run. Each is a warning, and the `Reasons` block counts it under one of these codes:

| Code | What happened |
| --- | --- |
| `collect-datastreams-missing` | An incremental read of a SensorThings server found data streams, Datastreams or MultiDatastreams, its cursor holds a position for that the server no longer lists. Cassiopeia kept their positions and read the rest, and a data stream listed again resumes where it stopped. One warning per server names the cursor, up to three such data streams by their kind and id, such as `MultiDatastream 4`, and their count, and the earliest cycle start since which one is missing. See [Reading new readings](source-formats.md#reading-new-readings). |
| `collect-cursor-selection-changed` | An incremental read of an NGSI-v2 broker found that the selection its input asks for, its `servicePaths`, types, `idPattern` and `q`, differs from the one its cursor recorded. A position is true only for the selection it was read with, so the read ignored it, started again at its `initial` point, or from nothing without one, and replaces the position, and the new selection, once the cycle completes, even when it wrote nothing. Every selected entity modified since `initial`, or every selected entity without it, is sent once more. One warning per cursor and cycle names the cursor and the broker; a cycle that fails or is stopped commits nothing, and the next one warns again. See [Reading what changed](source-formats.md#reading-what-changed). |
| `collect-entities-undated` | A read of an NGSI-v2 broker wrote entities the broker served without the builtin `dateCreated`, or with a user's attribute of that name in its place, so the read had no creation time to seek from. It wrote them and remembered each until it ended, so none was written twice. One warning per broker and cycle names the first such entity, by its id, type and service path, and counts every one. See [What a read sees](source-formats.md#what-a-read-sees). An incremental read counts an entity that carries a user's `dateModified` in the same way, names `dateModified`, and records nothing of it in its cursor. See [Reading what changed](source-formats.md#reading-what-changed). |
| `collect-features-of-interest-unserved` | A read of a SensorThings server with `featuresOfInterest: true` wrote Observations the server served without their FeatureOfInterest, or with it `null`, as a server that ignores a nested `$expand` does. Cassiopeia wrote them as served, their readings have no `featureOfInterest`, and the cycle carried on. One warning per server names the first such Observation by its id and its data stream, such as `Observation 70 of Datastream 7`, and counts every one. See [Features of interest](source-formats.md#features-of-interest). |
| `collect-limit-reached` | A read of a SensorThings server reached `limits.pages` before the last page of a request, or a range or incremental read wrote `limits.observations` Observations, so Cassiopeia kept what it had read and the cycle carried on. One warning per server and limit names the limit and what it left unread: the next link the read did not follow, or the page that holds the first Observation it did not write. See [Reading a server](source-formats.md#reading-a-server). A read of an NGSI-v2 broker that stopped at `limits.pages` or `limits.entities` before a page shorter than `pageSize` ended it is reported the same way, with one warning that names the limit and, for `limits.pages`, the request it did not make. See [Reading a broker](source-formats.md#reading-a-broker). |
| `collect-multi-datastreams-unread` | A read of a SensorThings server whose input reads no MultiDatastreams found that the server holds some: its service root lists the MultiDatastreams collection, and that collection is not empty. The input read what it selects. One warning per server and run names the server and says that `multiDatastreams` selects them. A check that fails reports nothing. See [MultiDatastreams](source-formats.md#multidatastreams). |
| `collect-range-empty` | A range read's range held no reading in its cycle, because its start was not before its end, as for a `from` after the cycle start. Cassiopeia requested nothing and the cycle carried on with no records from that server. One warning per server names the range. See [Reading a time range](source-formats.md#reading-a-time-range). |
| `collect-service-paths-unreported` | A read of an NGSI-v2 broker that spans several service paths, by naming more than one, one that ends in `/#`, or none, wrote entities without the service path they are stored under. Either the broker served no `servicePath`, as a broker older than Orion 3.11.0 serves none, or a user's attribute named `servicePath` stood where the builtin would. Two entities that differ only in their path cannot then be told apart, so each is identified by its id and type alone. One warning per broker and cycle counts them by cause, and names the first entity whose path a user's attribute hid. See [Identity](source-formats.md#identity). |
| `expander-collection-unmatched` | A record's source collection is named by no entry of the input's `mappings` list, so Cassiopeia left the record unmapped and wrote no entity for it. The collections that can go unmatched are the folders of a KML or KMZ document, the layers of a Shapefile, and the entity types of an NGSI-v2 snapshot, which Cassiopeia reads whatever the list names. A read of an NGSI-v2 broker asks only for the types the list names, unless its `types` setting names others or a collection is no type it can select ([Reading a broker](source-formats.md#reading-a-broker)). A JSON input reads only the collections the list names, and a GeoPackage input only the tables the list names, so neither has an unlisted collection to warn about. One warning per unmatched collection names it, however many records it holds, and the `Reasons` block counts every record left unmapped under this code. See [One mapping or many](manifest.md#one-mapping-or-many). |
| `expander-expires-at-unreadable` | An entity `expiresAt` resolved to text Cassiopeia cannot read as a date and time, so the entity is written without it. One warning per entity type names the first entity that lost it, the text, and how many records did. |
| `expander-each-unresolvable` | A format v5 entity template's `each` failed to render for a record, so Cassiopeia wrote no entity of that template for the record. The record's other entities are still written, and a link to an entity of that template is left out. One warning per entity template names it with Tera's reason. See [Produce one entity per item](mapping.md#produce-one-entity-per-item). |
| `expander-expires-at-unresolvable` | An entity `expiresAt` template failed to render, so Cassiopeia did not write that entity. The other entities of the record, the main entity or its synthetic entities, are still written, and a link to the entity that is not written is left out. See [Emit a related entity](mapping-v4.md#emit-a-related-entity). |
| `expander-id-absent` | The record's identity resolved to nothing, so it names no entity and Cassiopeia wrote none for it. The synthetic entities the record declares are still written, and no entity links to them. An identity resolves to nothing when a field it reads is missing, null, or empty, or when its text has no letter or digit, such as `-`. A relationship target, or the identity of a synthetic entity, that resolves to nothing is left out without a warning, and the entity is kept. In a format v5 mapping, an entity's `id` resolves to nothing when an expression in it renders nothing, from a missing, null, or empty field, and text with no letter or digit is an identifier like any other; the record's other entities are still written, a link to the entity is left out, and one warning per entity template names its label, such as `operator`, so an item of an `each` whose `id` resolves to nothing is counted under its template too. See [Choose the entity identity](mapping-v4.md#choose-the-entity-identity) for format v4 and [Choose the entity identity](mapping.md#choose-the-entity-identity) for format v5. |
| `expander-id-not-a-uri` | A format v5 entity's `id` rendered text that is no absolute URI, or a `urn:` URI that is no URN, such as a field read whole that holds `B 12`, so Cassiopeia did not write that entity. The record's other entities are still written. One warning per entity template names the `id` template, such as `operator.id`, and quotes the text. See [Choose the entity identity](mapping.md#choose-the-entity-identity). |
| `expander-id-unresolvable` | An entity's identity, or the identity of a relationship target it declares, could not be minted, so Cassiopeia did not write that entity. This happens when the `identity.entityName` template fails to render, when the identity cannot form a URN, as under an entity type such as `Straße`, and when a `Relationship`, or one of its instances, declares a `target` but no `source`. It also covers a synthetic entity's identity or relationship `source` that fails to render for a record whose main entity is not written, since there is then no link to leave out. The other entities of the record are still written. See [Choose the entity identity](mapping-v4.md#choose-the-entity-identity). |
| `expander-object-not-a-uri` | An object of a format v5 `Relationship`, or an element of a `ListRelationship`, rendered text that is no absolute URI, or a `urn:` URI that is no URN, such as `B 12`, so Cassiopeia left that object out and kept the relationship's other objects and the entity. A whole-expression `objectList` over text gives one object, so `U1 U2` is such text: split it with the `tokens` filter. One warning per relationship names it, the first entity, and the first text. See [Relationship](mapping.md#relationship). |
| `expander-relationship-unresolvable` | A relationship's `source`, or the identity of the synthetic entity it declares, failed to render, so Cassiopeia left out that link and that synthetic entity and kept the entity. This covers a `Relationship`, a `ListRelationship`, each of their instances, and a relationship nested under another attribute. One warning per relationship names it by its path, such as `refRoad` or `hasLeadActor.playsCharacter`, with the first entity that lost it. Run with `-v` to see Tera's reason. |
| `expander-scope-unreadable` | A `scope` resolved to a value that cannot be the entity's scope, so Cassiopeia did not write that entity: text that is not a valid scope, such as `/Novo mesto`, the NGSI-LD Null, or a value that is not text, such as a field read whole that holds a boolean, a number, or an object, a list item that is not text, or a boolean, an array, or an object printed into a longer scope. The warning quotes the rejected scope, or names the field or the list item and what it holds. In a format v5 mapping, one warning per entity template names its label, such as `operator`. A synthetic entity's scope is checked the same way. The other entities of the record are still written, and a link to the entity that is not written is left out. A scope that resolves to nothing is left out without a warning. See [Assign scopes](mapping.md#assign-scopes). |
| `expander-scope-unresolvable` | A `scope` template failed to render, so Cassiopeia did not write that entity, main or synthetic. The other entities of the record are still written, and a link to the entity that is not written is left out. See [When a template fails](templates.md#when-a-template-fails). |
| `expander-uri-value-not-text` | A value inserted into a format v5 `id`, relationship object, or `objectList` element is a boolean, an array, or an object, or a value read whole as one is no text, which no identifier is made of. For an `id`, Cassiopeia did not write that entity and kept the record's other entities; for an object, it left that object out and kept the entity. A number inserted into literal text is its text, such as `7`, `2.5`, `3.0` or `1e16`; read whole, it is no text. The warning names the shape; for an `id`, one warning per entity template also names the `id` template, such as `operator.id`. See [URI templates](templates.md#uri-templates). |
| `extractor-boolean-unreadable` | A value read with the `boolean` transformation spells no boolean, such as `maybe`, an array, or an object, so Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. A missing, null, or blank value produces no warning. The warning names the attribute by its path and the first value it could not read. See [Convert values](mapping.md#convert-values). |
| `extractor-dataset-id-duplicate` | Two instances of a format v5 multi-attribute resolved to the same `datasetId` in one record, or both to the default instance, though NGSI-LD tells the instances of an attribute apart by their `datasetId` (ETSI GS CIM 009 v1.9.1 clause 4.5.5). Cassiopeia kept the first instance, dropped the later ones, and kept the entity. This covers the instances the items of a declaration's `each` give, beside one another and beside the other elements of the array. One warning per attribute names it and the first such dataset, `@none` for the default instance. See [Carry several instances under one name](mapping.md#carry-several-instances-under-one-name). |
| `extractor-dataset-id-has-comma` | The `datasetId` an item of a declaration's `each` rendered is an absolute URI holding a comma, such as `urn:ngsi-ld:Dataset:a,b`. A comma is legal in a URI, but the `datasetId` query parameter of the NGSI-LD API is a comma-separated list of URIs (ETSI GS CIM 009 v1.9.1 clauses 6.4.3.2, 6.5.3.1 and 6.18.3.2), so no consumer could select the instance. Cassiopeia dropped the item's instance and kept the other items and the entity. One warning per attribute names it and the first such `datasetId`, and counts every instance it dropped. See [One instance per item](mapping.md#one-instance-per-item). |
| `extractor-dataset-id-not-a-uri` | An attribute's `datasetId` resolved to a value that is neither an absolute URI nor `@none`, such as `gfs model`, the relative reference `datasets/gfs`, or a number. Written without it, the instance would become the attribute's default instance, so Cassiopeia dropped that instance of a multi-attribute, or the whole attribute when it has a single instance, and kept the entity. A `datasetId` on a sub-attribute drops only that sub-attribute. `@none`, written literally or rendered by a template, and a missing, null, or empty value give the default instance and produce no warning. A URN is written in its normal form, with the `urn:` prefix and namespace identifier lowercased. An item of a declaration's `each` rendering such a `datasetId` gives no instance, and does not become the default instance either. One warning per attribute names the first such value and counts every instance, attribute, or sub-attribute it dropped. See [Carry several instances under one name](mapping.md#carry-several-instances-under-one-name). |
| `extractor-geometry-unreadable` | A value read as a geometry, by a `GeoProperty` or under a geometry transformation such as `point`, is there but spells no GeoJSON geometry, such as text that is not GeoJSON, an object that is not a valid geometry, or a number, so Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. A missing, null, or blank value produces no warning. The warning names the attribute by its path and the first value it could not read as a geometry. See [GeoProperty](mapping.md#geoproperty). |
| `extractor-iri-unreadable` | A value read as an IRI, by a `VocabProperty` or the `iri` transformation, is not an absolute IRI, such as `not an iri` or the relative reference `/a/b`, so Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. The warning names the attribute by its path, such as `temperature.level` for a sub-attribute, and the first value it could not use. A missing, null, or blank value produces no warning. See [VocabProperty](mapping.md#vocabproperty) and [Convert values](mapping.md#convert-values). |
| `extractor-json-payload-misshapen` | A `JsonProperty`'s source is not a JSON object or an array of objects, such as a number, an array of numbers, or text encoding either, so Cassiopeia dropped that attribute and kept the entity. The warning names the attribute and what the source was. See [ListProperty and JsonProperty](mapping.md#listproperty-and-jsonproperty). |
| `extractor-json-text-unreadable` | A value read with the `json` transformation, or by a `JsonProperty` with no transformation, is text that is not JSON, so Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. The warning names the attribute by its path and the first text it could not read. See [Convert values](mapping.md#convert-values). |
| `extractor-language-map-misshapen` | A `LanguageProperty`'s source is not an object of text keyed by language tag, such as plain text or a number, so Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. In format v5, an entry of a `languageMap` declared one language at a time that resolves to anything but text or a list of text costs only that entry, and the warning says which. The warning names the attribute by its path, such as `temperature.label` for a sub-attribute, and the first value it could not use. See [LanguageProperty](mapping.md#languageproperty). |
| `extractor-null-dropped` | An attribute's source value held a `null` inside an array or object, or a [reading filter](templates.md#reading-filters) in its template left one out. NGSI-LD does not allow `null` in an entity, so Cassiopeia wrote the attribute without it. One warning per attribute counts the records that lost a `null`. See [Convert values](mapping.md#convert-values). |
| `extractor-number-unreadable` | A value read with the `integer` or `float` transformation spells no number of that kind, such as `abc`, an array, a number outside the 64-bit range under `integer`, or `NaN` under `float`, so Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. A missing, null, or blank value produces no warning. The warning names the attribute by its path and the first value it could not read. See [Convert values](mapping.md#convert-values). |
| `extractor-object-misshapen` | A value read with the `object` transformation is no JSON object, such as an array, a number, or text that does not read as an object, so Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. The warning names the attribute by its path and the first value it could not use. See [Convert values](mapping.md#convert-values). |
| `extractor-template-unresolvable` | An attribute's template failed to render for one entity. Cassiopeia dropped that attribute and kept the entity. A template of the instance an item of a declaration's `each` gives costs that instance alone, named by the declaration and the item's position counted from 1, such as `station.count[2]`, and an `each` that fails to render costs the instances it would give, named by the attribute, while the other elements of the array are written. The warning names the template, the mapping file, an entity that lost the attribute, and a hint. When the failing template is an `observedAt` that ranks the records of one entity, a record it failed on ranks as carrying no observation time; if other records of the entity win every ranking it took part in, the failing record is discarded and the warning says so, naming an entity and counting the records it cost. |
| `extractor-timestamp-unreadable` | A value read with a `datetime`, `date`, or `time` transformation is text Cassiopeia cannot read as a date and time, so Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. An `observedAt` that does not read is counted under `transform-observed-at-unreadable` instead. |
| `extractor-uri-value-not-text` | A value inserted into a format v5 `vocab` or `datasetId` template is a boolean, an array, or an object, or a value read whole as one is no text, so Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. The warning names the attribute by its path and the shape. See [URI templates](templates.md#uri-templates). |
| `extractor-urn-unreadable` | A value read with the `urn` transformation is not a URN, such as `B-12`, so Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. The warning names the attribute by its path and the first value it could not use. A missing, null, or blank value produces no warning. See [Convert values](mapping.md#convert-values). |
| `extractor-value-only-null` | An attribute's source value was an object or an array holding nothing but `null`, such as `{"maybe":null}` or `[null]`. NGSI-LD does not allow `null` in a Property's value, and nothing would be left without it, so Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. The warning names the attribute by its path and the first value. An empty object or array produces no warning, and a `JsonProperty` keeps the `null`s. See [Convert values](mapping.md#convert-values). |
| `extractor-vocab-unreadable` | A value of a format v5 `VocabProperty` is text that holds whitespace or starts with `@`, such as `two words`, so it is no term, compact IRI, or IRI, and Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. The warning names the attribute by its path and the first value it could not use. See [VocabProperty](mapping.md#vocabproperty). |
| `geometry-coordinates-out-of-range` | A geometry carried a position whose longitude is outside [-180, 180] or whose latitude is outside [-90, 90], so it is no WGS 84 position (RFC 7946 section 4). Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. One warning per attribute names it by its path and the first position refused, with where it sits in the geometry, such as `coordinates[0][2]`, and counts every geometry refused. The usual causes are a source in an undeclared coordinate reference system, swapped longitude and latitude, or a wrong conversion or scale. See [GeoProperty](mapping.md#geoproperty). |
| `geometry-*` | A source geometry could not become the geometry its `GeoProperty` declares, such as a `GeometryCollection` (`geometry-collection-inadmissible`) or a `MultiPolygon` of several surfaces asked for a `Polygon` (`geometry-ambiguous-multi-geometry`). Cassiopeia dropped that attribute, sub-attribute, or instance and kept the entity. One warning per attribute and reason names the attribute by its path, such as `location` or `temperature.footprint` for a sub-attribute, and the reason, so two attributes that each declare a `footprint` sub-attribute are reported separately. |
| `ingest-columns-renamed` | A CSV file's header gave two columns the same field name, so Cassiopeia kept both and renamed each repeat. One warning per file names up to three renamed columns and the field name to read each by, and counts the rest. With `--verbose`, it lists every renamed column. See [CSV](source-formats.md#dialect-detection). |
| `ingest-crs-assumed` | A source's coordinates name no coordinate reference system: a shapefile layer has no `.prj`, or a GeoPackage table has an `undefined` one, as the reserved `srs_id` values `0` and `-1` do. Cassiopeia took them as EPSG:4326, WGS84 longitude and latitude, and kept them as stored, so coordinates in another system land in the wrong place, often with a `geometry-coordinates-out-of-range` warning. A layer or table that gives no geometry, such as an empty one, emits no coordinates and is left out. One warning per source names the file, the first such layer of a bundle, or the first such table, and counts them. See [ESRI Shapefile](source-formats.md#esri-shapefile) and [GeoPackage](source-formats.md#geopackage). |
| `ingest-dates-nonexistent` | A NetCDF time variable in the `360_day` or `all_leap` model calendar holds dates the Gregorian calendar does not have, such as February 30, which name no instant. The records keep them as labelled, and a `datetime` transformation cannot read them. One warning per variable names the variable, the file, the calendar, and the first such date, and counts them. See [NetCDF](source-formats.md#time). |
| `ingest-elements-unassigned` | The counts of a NetCDF contiguous ragged array add up to fewer elements than its sample dimension holds, so the elements past the last station's run belong to no station and gave no records. One warning per file names the count variable and counts the elements. See [Station time series](source-formats.md#station-time-series). |
| `ingest-entities-misshapen` | An NGSI-v2 snapshot holds an entity line whose `id` or `type` is missing or is no text, so it gave no record, or an entity with a member that is no object or has no text `type`, so Cassiopeia left that member out of `attributes`. One warning per source counts every such line and member, and names the first with its line. See [NGSI-v2 records](source-formats.md#ngsi-v2-records). |
| `ingest-features-of-interest-unreadable` | Observations of a SensorThings snapshot have a FeatureOfInterest that is not encoded as GeoJSON, so their readings' `featureOfInterest` has no `feature`. One warning per source names the first such FeatureOfInterest and its `encodingType`, and counts the readings. See [Features of interest](source-formats.md#features-of-interest). |
| `ingest-historical-locations-unreadable` | HistoricalLocations of a SensorThings snapshot have a `time` that names no instant with a date, a time and a UTC offset, or no Location encoded as GeoJSON, so they gave no records. One warning per source names the first such HistoricalLocation, its Thing and what could not be read of it: its `time`, or its Location with the lowest id and that Location's `encodingType`. It counts the HistoricalLocations. See [Historical locations](source-formats.md#historical-locations). |
| `ingest-locations-unreadable` | Things of a SensorThings snapshot have Locations and none encoded as GeoJSON, so their records have no `location`. One warning per source names the first such Thing, its Location with the lowest id and that Location's `encodingType`, and counts the Things. See [Locations](source-formats.md#locations). In an NGSI-v2 snapshot, attributes of a location type hold values that give no GeoJSON geometry, such as a `geo:point` that is not two numbers in range, so they have no `geometry`, and a `GeoProperty` that reads it is left out. One warning per source names the first such attribute with its type, its entity and its line, and counts the attributes. See [NGSI-v2 locations](source-formats.md#ngsi-v2-locations). |
| `ingest-multi-results-unreadable` | Observations of SensorThings MultiDatastreams have a `result` that is not an array with one value per ObservedProperty, so they gave no readings, and in a `range` or `incremental` read their records were dropped. One warning per source names the first such Observation and its MultiDatastream, and counts the Observations. See [MultiDatastreams](source-formats.md#multidatastreams). |
| `ingest-phenomenon-times-unreadable` | Observations of a SensorThings snapshot have a `phenomenonTime` that is neither an instant nor an interval of two instants, so Cassiopeia dropped their readings. One warning per source quotes the first such text and counts the dropped readings. See [Reading times](source-formats.md#reading-times). |
| `ingest-readings-renamed` | Readings of one SensorThings Thing observe a property of the same name, so every one but the first is read by a generated key: Datastreams rank before MultiDatastream elements, then by id, then by position, a later Datastream is keyed `<name>@<data stream id>`, and a later element `<name>@<MultiDatastream id>/<position>`. One warning per source names up to three such readings and the key to read each by, and counts the rest. See [Reading keys](source-formats.md#reading-keys). |
| `ingest-rows-misshapen` | Rows of a CSV file had another number of fields than its table, so Cassiopeia skipped them and kept the rows around them. One warning per file names up to three skipped rows and counts every one. See [CSV](source-formats.md#rows-of-another-width). |
| `ingest-subgroups-unread` | A NetCDF-4 file, a grid or a station file, holds subgroups, which Cassiopeia does not read, so only the variables of its root group gave records. One warning per file names the first subgroup and counts them. See [Limitations](source-formats.md#limitations). |
| `ingest-table-unreadable` | A GeoPackage table failed before Cassiopeia read its first row, such as a view, which has no row id to read its rows by, so Cassiopeia skipped it and read the other tables. One warning per table names the table and the file, and gives the reason. See [GeoPackage](source-formats.md#tables-that-cannot-be-read). |
| `ingest-variables-skipped` | Variables of a NetCDF file could not be read into records, such as a variable on a curvilinear grid, whose index dimensions have no coordinate variable, and the auxiliary coordinates that locate its cells, so Cassiopeia read the file's other variables. One warning per file names the first skipped variable with its reason and counts every one. A file none of whose variables can be read fails, and the warning still says why each was skipped. See [Coordinate roles](source-formats.md#coordinate-roles). |
| `resolver-types-joined` | Entity templates of different `type` or `dataModel` gave the same entity ID, so Cassiopeia wrote one entity of every type they declare, checked against the schemas and written with the `@context` of each (ETSI GS CIM 009 v1.9.1 clause 4.16). One warning per set of templates names their types and models and one ID they gave, and counts every such ID. Give the templates the same `type` and `dataModel` when they describe one kind of entity, or different IDs when they describe different ones. See [Name the entity type](mapping.md#name-the-entity-type). |
| `transform-expires-at-unreadable` | An attribute's `expiresAt` could not be read as a date and time, so the attribute is written without it. |
| `transform-observed-at-unreadable` | An `observedAt` could not be read as a date and time, whether or not it declares a transformation, so the attribute is written without it. The warning names the top-level attribute, also for an `observedAt` declared on one of its sub-attributes or instances. An `observedAt` text of a record that a newer record replaced in current-state output is reported too. |
| `transform-unit-code-unknown` | An attribute's `unitCode` is not a UN/CEFACT Recommendation No. 20 code, such as the symbol `ug/m3` or the typo `GQQ`, so the attribute is written without it. One warning per attribute and text names both and counts the records that carried them. A `unitCode` that is not text, such as a number, is named by its JSON text. The [`cefact_unit`](templates.md#unit-codes) filter translates a unit symbol, name, UCUM code, or QUDT unit IRI into its code. |

A value a template's [reading filter](templates.md#reading-filters), such as `as_integer`, cannot read is counted under the code its transformation's refusal is counted under, such as `extractor-number-unreadable`, wherever the template sits, rather than under `extractor-template-unresolvable` or the `expander-…-unresolvable` code of the place. It still costs what that template's failure costs, as the table describes it under the code of the place, and the warning quotes the value.

The run's warning count adds one for each renamed column of an `ingest-columns-renamed` warning, one for each layer or table of an `ingest-crs-assumed` warning, one for each date of an `ingest-dates-nonexistent` warning, one for each element of an `ingest-elements-unassigned` warning, one for each entity line or member of an `ingest-entities-misshapen` warning, one for each reading of an `ingest-features-of-interest-unreadable` warning, one for each HistoricalLocation of an `ingest-historical-locations-unreadable` warning, one for each Thing or NGSI-v2 location attribute of an `ingest-locations-unreadable` warning, one for each Observation of an `ingest-multi-results-unreadable` warning, one for each dropped reading of an `ingest-phenomenon-times-unreadable` warning, one for each renamed reading of an `ingest-readings-renamed` warning, one for each skipped row of an `ingest-rows-misshapen` warning, one for each subgroup of an `ingest-subgroups-unread` warning, and one for each variable of an `ingest-variables-skipped` warning.

With `--verbose`, each of these also lists its causes, including Tera's own message when Tera reported one. For a template rejected at load time, that message gives the column where Tera stopped. The [templates reference](templates.md#when-a-template-fails) lists what fails at load time and how to guard a template against a missing field.

### Response bodies too large

Every response read for a remote source has a maximum size for its body, `4GiB` unless the input's `maxBodySize` sets another, as [Response size](manifest.md#response-size) describes. A body larger than the maximum fails its input with `collect-body-too-large`:

- A server answered with a `Content-Length` above the maximum, so no byte of the body was read, or with a body that declared no length and went on past the maximum, so the read stopped at its first byte past it and closed the connection.
- It applies to the file a source names, to every page of a SensorThings or NGSI-v2 read, and to every other request of such a read, each response on its own. A remote `schema` is read under the default whatever the input sets.

The error names the URL that answered, masked as every error masks it, the maximum and what showed the body to be larger, and its second line says that `maxBodySize` raises the maximum. The body is not asked for again and nothing of it is kept. The other inputs of the cycle are still read, the cycle fails with the error of the first failed input the manifest lists, and `--on-failure` decides what the run does next, as for any other failure. A scheduled run asks the source again in its next cycle. A refusal, such as a `404`, fails with its status whatever the length of its body, of which only the first 2 KiB are read.

### Cursor problems

An incremental read of either kind keeps its position in a cursor: a SensorThings read its positions per data stream (see [Reading new readings](source-formats.md#reading-new-readings)), and an NGSI-v2 read the position of its broker's selected entities (see [Reading what changed](source-formats.md#reading-what-changed)). A cursor that cannot be used fails with `run-cursor-unusable`:

- When the run is built, before any request: another running job holds the cursor, the cursor records another SensorThings server, another NGSI-v2 API root or tenant, another kind of input, or another store format, the cursors folder holds a file of the cursor's name that is no cursor store, or the cursors folder cannot be created. A cursor of another API root or tenant names both, so a cursor name cannot be reused for another broker by accident.
- In a cycle: the cursor's position cannot be read before the cycle, or cannot be moved after it. A cycle whose cursor could not be moved has already written what it read, so the next cycle writes it again.

An NGSI-v2 cursor that recorded another selection is no problem: it opens, and the read starts again with a `collect-cursor-selection-changed` warning.

Each error names the cursor. A refused second job is reported as `cursor 'rivm-air' is in use by a running job`. `--on-failure` decides what a failed cycle does to the run, as for any other failure. The `cassiopeia sensorthings cursor` and `cassiopeia ngsi-v2 cursor` commands fail with the same code when they cannot use a cursor, so stop a job before you inspect or reset its cursors.

## Control how the run behaves

These settings tune execution rather than describe the run, so they remain valid alongside `--manifest`. Several also have a manifest equivalent.

**Memory profile.** `--low-memory` (equivalent to `memoryProfile: low-memory` in a manifest) selects the low-memory pipeline profile: smaller batches, sequential extraction, and disk-backed (redb) resolver stores. It trades throughput for a smaller peak footprint, allowing a large feed to run on a constrained host. It is the coarse switch. The store and mode options below tune the same trade-off more finely.

**Engine knobs.** Two more settings tune the pipeline and override configuration, with no manifest field of their own:

- `--mode`: `batch` (the default) buffers and processes items in parallel; `single` processes each item immediately as it arrives. Use `single` for the lowest latency or the simplest ordering, and `batch` for throughput.
- `--entity-store` (`-e`) and `--relationship-store`: the resolver's backing stores, `dashmap` (in-memory, the default) or `redb` (disk-backed). Use `redb` when the set of resolved entities or relationships is too large to hold in memory. `--low-memory` selects it for you.

**Log file.** Every command writes a log file into the `logs` folder of the state directory, next to the [feedback notice](feedback-notices.md) state file: `~/.local/state/cassiopeia/logs` on Linux and macOS, and `/var/log/cassiopeia/logs` in the [container image](docker.md). Each day has its own file, such as `cassiopeia.log.2026-12-11`, and the folder keeps the seven newest: as a command starts, and as a long run moves on to the next day's file, Cassiopeia deletes the older ones, by the date in their names. It deletes only files named after the log file and a date, and leaves one it cannot delete, such as a file another user wrote, where it is. It holds what Cassiopeia's components record as they run, as JSON lines at `info` level and above. The warnings and errors a run reports are drawn on the terminal and counted in the run summary instead. The `[logger.file]` section of the configuration file sets `enabled`, `level`, `format`, `directory`, and `file_name`, and each has an environment variable, such as `CASSIOPEIA_LOGGER__FILE__DIRECTORY`. A command whose log folder cannot be created or written to, such as on a read-only file system, runs without a log file and warns once, under the code `run-log-unwritable`, that it writes none; the warning names the folder and is not counted in the run summary. Set `CASSIOPEIA_LOGGER__FILE__ENABLED=false` to turn the log file off, and the warning with it, where none can be written.

The [manifest guide](manifest.md) is the field reference for `memoryProfile` and `onFailure`.

## Schedule a repeating run

The schedule flags (`--every`, `--cron`, `--at`, and the bounds `--repeat`, `--schedule-duration`, `--jitter`, `--retry`, `--retry-backoff`) make a run repeat instead of running once. The [scheduling guide](scheduling.md) covers them, along with cron and timezone details. `--on-failure` governs failed cycles in a schedule, as described under [Handle failures](#handle-failures).

## Global options

`--config` (`-c`) points to a configuration file. It is global, so it applies to any subcommand and remains valid alongside a manifest. Note the case: lowercase `-c` is the config file, while uppercase `-C` is the `@context` mode of a `map` run.

`--verbose` (`-v`) shows the full detail of every problem the run reports. Without it, a problem is one symbol-prefixed headline plus at most two indented lines, enough to know what went wrong and act on it. With it, the same problem lists its whole cause chain and every fact behind it: the status a broker answered with, the endpoint the request went to, the problem type it named, the entities the request carried, and the explanation it gave. It is global, so it applies to any subcommand, and it changes only how much is shown, never what the run does or what it exits with.

Repeated problems are collapsed whether or not the flag is given: an identical failure is drawn once, however many times it happens, and the run summary's `Reasons` block says how often each one fired. See [Read the run summary](#read-the-run-summary).

Whether or not the flag is given, text from outside is printed with every control character escaped, so a terminal shows it rather than acting on it: an escape character shows as `\u{1b}` and a tab as `\t`. That covers what a broker or a source says, such as a broker's explanation, a CSV column name in a warning or a server's error message, and the tables, names and notes that `sensorthings readings`, `ngsi-v2 types`, `ngsi-v2 scaffold`, `sdm list` and `sdm search` print. A line break in a problem's explanation or cause starts a line indented beneath it, as a parser's excerpt of a document needs; anywhere else, such as in a headline or a table cell, it shows as `\n`. A terminal acts on control characters, so such text could otherwise clear earlier lines, retitle the window or write the clipboard.

## Other commands

`map` is the workhorse, but the CLI carries several sibling commands for the jobs around a run:

- `cassiopeia sdm download` fetches the published Smart Data Models catalog. `cassiopeia sdm list` and `cassiopeia sdm search <query>` inspect what it holds. The catalog supplies the schemas used by validation. See the [validation guide](validation.md#where-schemas-come-from).
- `cassiopeia profile <file>` detects and reports a data file's source format without running a pipeline. It is the quickest way to see what `auto` detection will decide. See the [source-format guide](source-formats.md).
- `cassiopeia sensorthings readings <service root>` lists the readings an OGC SensorThings API server offers, with their units and unit codes, so a mapping can be written without browsing the server's JSON. See [Listing a server's readings](source-formats.md#listing-a-servers-readings).
- `cassiopeia ngsi-v2 types <API root>` lists the entity types an NGSI-v2 broker holds, with the number of entities of each and the types of their attributes, so the mappings an input routes them to can be written without querying the broker by hand. See [Listing a broker's types](source-formats.md#listing-a-brokers-types).
- `cassiopeia ngsi-v2 scaffold <API root|snapshot> --output <folder>` writes a first mapping per entity type of an NGSI-v2 broker, from its listing of its types and a sample of each, or of a snapshot, and the `mappings` list that routes each type to its mapping, and prints a note for each thing a person has to check. See [Writing mappings with the scaffold](source-formats.md#writing-mappings-with-the-scaffold).
- `cassiopeia sensorthings cursor list`, `cursor show <cursor>` and `cursor reset <cursor>` list the cursors of incremental SensorThings reads, show how far each data stream has been read, and make the next cycle read again from a chosen point. See [Reading new readings](source-formats.md#reading-new-readings).
- `cassiopeia ngsi-v2 cursor list`, `cursor show <cursor>` and `cursor reset <cursor>` do the same for the cursors of incremental NGSI-v2 reads: they show each cursor's broker, tenant, selection and position, and make the next cycle read the broker again from a chosen point. See [Inspect and reset cursors](source-formats.md#inspect-and-reset-cursors).
- `cassiopeia explorer` opens a terminal browser for a Smart Data Model schema, and `cassiopeia wizard` guides you through authoring a mapping against one. Both take `--light` for a light theme. See the [terminal-interface guide](tui.md).
- `cassiopeia mapping format <file>` pretty-prints a JSON5 mapping, with `--replace` to rewrite it in place. `cassiopeia mapping convert <file> --output <file>` converts a mapping to plain JSON.
- `cassiopeia mapping migrate <file>` converts a format v4 mapping to format v5 and reports what is not converted exactly; `--manifest <manifest>` migrates every mapping a manifest references, and `--check` exits with the verdict without writing. See [Migrate a mapping to format v5](mapping-migration.md).
- `cassiopeia schema dereference <file>` inlines a JSON Schema's external references into a single self-contained schema.
- `cassiopeia manifest generate` writes a manifest file from the same run-shaping flags accepted by `map`. You can build one interactively and then run it with `--manifest`. See the [manifest guide](manifest.md).
- `cassiopeia config generate` creates a fully populated default configuration file at the location a later run discovers automatically.
- `cassiopeia feedback off` turns off the occasional note that asks how you use Cassiopeia, `cassiopeia feedback on` allows it again, and `cassiopeia feedback status` shows whether the next one is due or what holds it back. See [Feedback notices](feedback-notices.md).

## Next steps

- [Manifests](manifest.md): package a run's inputs, output, and schedule into a reusable file.
- [Scheduling](scheduling.md): make a run repeat.
- [Command-line reference](cli.md): see every flag and subcommand with its default.
- [Examples](https://github.com/vela-tools/cassiopeia-examples#the-examples): follow complete runs you can reproduce.

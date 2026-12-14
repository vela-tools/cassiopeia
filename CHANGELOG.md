# Changelog

## [1.4.0](https://github.com/vela-tools/cassiopeia/compare/v1.3.1...v1.4.0) - 2026-12-14

### Highlights

**NGSI-v2 context brokers are read directly.** This is the headline of 1.4.0. A lot of FIWARE data still lives in Orion Context Brokers that speak NGSI-v2, and until now getting it into NGSI-LD with Cassiopeia meant saving the broker's answers to files first, which loses the tenant, the service path and the difference between the broker's own attributes and a user's. Cassiopeia now talks to the broker itself. Point an input at the API root of any Orion Context Broker from 1.13.0 on with `format: "ngsi-v2"`, pick the tenant and service paths, narrow the selection by type, `idPattern` or `q`, and the entities are mapped into NGSI-LD like any other source. A read can take the current state of every selected entity, or, with a cursor, only what changed since the last cycle, so a scheduled run keeps an NGSI-LD broker in step with an NGSI-v2 one. Reads page by seeking, so entities created or deleted mid-read don't cause others to be skipped. A mirror never removes anything, so an entity deleted at the source stays in the destination. For a quick look, `cassiopeia map -t ngsi-v2 -i <API root> -m <mapping> -o out` maps a broker straight from the command line. Examples 52 to 56 in the [examples repository](https://github.com/vela-tools/cassiopeia-examples) show it end to end, including a mirror of the City of Porto's public broker into an NGSI-LD broker. See [NGSI-v2](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/source-formats.md#ngsi-v2).

**`cassiopeia ngsi-v2 types` and `cassiopeia ngsi-v2 scaffold`.** Together they take you from a broker you have never seen to a first working run. `types` lists the entity types a broker holds and how many entities each has. `scaffold` writes a first mapping for each type and leaves a note wherever a person has to finish the job. `ngsi-v2 cursor list`, `show` and `reset` look after the cursors of incremental reads. See [`cassiopeia ngsi-v2 types`](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/cli.md#cassiopeia-ngsi-v2-types), [`cassiopeia ngsi-v2 scaffold`](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/cli.md#cassiopeia-ngsi-v2-scaffold) and [`cassiopeia ngsi-v2 cursor`](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/cli.md#cassiopeia-ngsi-v2-cursor).

**Mapping format v5 is the new mapping format, and format v4 is deprecated.**

- In [mapping format v5](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/mapping.md), each entity a record produces is written out in the shape the entity will have. A v5 mapping can link the entities of one record by their ids, produce one entity per list item, and, with `each`, one attribute instance per list item (see [One instance per item](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/mapping.md#one-instance-per-item)). Format v4 mappings still load, and one run can mix both formats. The mapping wizard now writes v5.
- `cassiopeia mapping migrate` converts v4 mappings to v5, either one file or every mapping a manifest references, and reports anything it couldn't convert exactly. With `--check` it writes nothing and only exits with the verdict. See [Migrate a mapping to format v5](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/mapping-migration.md).
- Format v4 will be removed in Cassiopeia 1.7.0. Until then, every run that loads a v4 mapping warns `mapping-format-deprecated` once per file, with the file name, the removal release and the `mapping migrate` command that converts it. Under the new [mapping format support policy](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/mapping-format-support.md), a format version stays supported for at least two minor releases after its successor ships, its removal is announced at least one release in advance, and it is only removed once no reported gap between the two versions is still open. If v5 can't express something your mapping needs, report it with the [Mapping format v5 gap](https://github.com/vela-tools/cassiopeia/issues/new?template=mapping-format-v5-gap.yaml) form. `mapping migrate` goes away together with v4, so 1.6.x is the last release series that can migrate a mapping. Pin 1.6.x if you need strict semantic versioning.

**Templates gain filters that decode, read and shift values, and that build identifiers, URIs and language maps.**

- **A `percent_decode` template filter.** It decodes percent-encoded text, for sources whose producers encode text before storing it. `{{ name | percent_decode }}` turns `Sensor%20%3CA%3E` into `Sensor <A>`.
- `date_shift` moves a time forward or back, either by an ISO 8601 duration such as `by='PT1H'` or by a whole number of seconds. It accepts every spelling a `DateTime` `valueType` accepts, including the RFC 9557 text `now()` renders, so `{{ now() | date_shift(by='PT1H') }}` is an hour after the fetch. Format v5 templates use `date_shift`, and `date_subtract_seconds` stays for v4 mappings. `mapping migrate` rewrites `date_subtract_seconds(seconds=N)` as `date_shift(seconds=-N)` and lists the entity as changed, because the two filters read some times differently. `date_shift` refuses a time without an offset, such as `2026-04-03T22:00:20`, which `date_subtract_seconds` treated as UTC. Append a `Z` to get UTC again, as in `{{ (t ~ 'Z') | date_shift(by='PT1H') }}`. `date_shift` also reads a whole-number epoch by its magnitude, where `date_subtract_seconds` took every integer as seconds.
- `ascii_id` cleans a value into an identifier segment the same way a v4 `identity.entityName` is cleaned, and `tokens` splits a value into identifiers the same way a v4 `ListRelationship` splits its `source`. A v5 mapping therefore names the same entities a v4 mapping named from the same values.
- The reading filters `as_string`, `as_number`, `as_integer`, `as_boolean`, `as_json`, `as_array`, `as_object`, `as_iri`, `as_urn` and `as_geometry` read a value exactly like the matching transformation, with the same result and the same warning, for example `{{ t | as_number }} °C`.
- `as_datetime`, `as_date` and `as_time` read a local time in a format and time zone the mapping gives, for example `{{ t | as_datetime(format='%d.%m.%Y, %H:%M', timezone='Europe/Ljubljana') }}`.
- `uri_segment` encodes a value exactly the way a URI template encodes an inserted value, so a URI built inside one expression names the same entity a URI template would.
- `language_map` builds the `languageMap` of a `LanguageProperty` from text in a given language, from a list of `{ text, language }` objects, or from an existing language map.

[Cassiopeia filters](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/templates.md#cassiopeia-filters) describes each one.

### Breaking changes

- **1.3.0 split `expander-urn-ungeneratable` into four codes.** The new codes are `expander-id-absent`, `expander-id-unresolvable`, `expander-scope-unresolvable` and `expander-scope-unreadable`. The 1.3.0 release notes left this out, so a filter or alert that still matches the old code needs updating. No diagnostic code has been renamed since then. Separately, a v4 mapping no longer reports `resolver-records-merged` for a field read only by the targets of a `ListRelationship`, because the targets of every record are joined and none is discarded.
- **A file of entities whose type has a prefix is named with the colon encoded.** File output used to write entities of type `ex:Device` to `ex:Device.json`, which Windows opens as an alternate data stream of a file called `ex`. Any character that isn't valid in a file name on every system is now percent-encoded in type names, so these entities go to `ex%3ADevice.json` everywhere. Scripts and downstream jobs that open such a file by name need the encoded name. Type names without a prefix keep their file names. See [Write to files](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/output.md#write-to-files).
- **A template writes a float as the template engine does.** Floats that Cassiopeia inserts into a template or identifier itself, splits with the `tokens` filter, or joins from a field read by a v4 list `source` used to be written as `1e+16`. They are now written as `1e16`, the way the template engine writes them, so they match what an engine-rendered template produces. As a result, a v4 identifier that contains such a float now names a different entity. `3.0` stays `3.0`, and the `string` transformation and `as_string` still write the shortest decimal form, `3` and `10000000000000000`. See [URI templates](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/templates.md#uri-templates).
- **`manifest generate` records the output flags given without `-w`.** Without `-w`, `manifest generate` used to drop every output flag (`-o`, `-C`, `--framing`, `--writer-representation` and the validation flags). `-w` now defaults to `file`, as it does for `map`, and the generated manifest gets an `output` section with those flags. A manifest generated without `-w` and without `-C` now attaches the default `@context`, like `map` does, where it used to attach none. Pass `-C none` to keep it off. Manifests generated earlier don't change. See [Other commands](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/running.md#other-commands).
- **A condition reads a member beneath a missing or null one as missing.** The template engine fails a path when any member before the last one is missing. So `{% if attributes.NO2.metadata.TimeInstant %}` used to fail on a record with no `NO2`, or with an `NO2` that has no `metadata`, and the attribute was dropped under `extractor-template-unresolvable`. Now every `{% if %}` and `{% elif %}` condition treats such a member as missing and evaluates to false, in v4 and v5 mappings alike. Templates that used to be dropped this way now render. They take their `{% else %}` branch, or render nothing and leave the attribute out without a warning. Printing a member the record doesn't have still fails the template. See [Read the record](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/templates.md#read-the-record).
- **A Shapefile's numbers keep the value its `.dbf` stores, and each feature keeps its own attributes** (#110). Numeric fields used to be read as floating point. A stored `1` reached the record as `1.0`, integers beyond 2^53 lost their last digits, and `F` fields were read in single precision, so `46.05690000000` became `46.05690002441406`. Cassiopeia now parses the number from the text stored in the `.dbf`, the same way it reads CSV numbers. A whole number that fits in a 64-bit integer becomes an integer with all its digits, and any other number becomes the double closest to its text. Text and identifiers built from these fields change too. `Stop {{ properties.id }}` now writes `Stop 1` instead of `Stop 1.0`, and a v4 `entityName: "Point-{{ properties.id }}"` names `Point-1` instead of `Point-10`, since the identifier cleaner used to drop the dot. Relationships from other sources that point at these entities, and downstream jobs that store their ids, need the new ids. Records marked deleted in the `.dbf` caused a second bug. Each one shifted every later shape onto the attributes of the next record, and the layer lost the same number of shapes from its end. A feature whose record is deleted is now left out, as GDAL does, and every other feature keeps its own attributes. See [ESRI Shapefile](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/source-formats.md#esri-shapefile).
- **A remote response body larger than 4 GiB fails its input** (#195). Cassiopeia used to read every response body whole and keep it in memory, however big it was. Each response for a remote `source`, including every request of a SensorThings read, may now be at most 4 GiB. A larger body fails the input with `collect-body-too-large`, and when the `Content-Length` header already announces the size, none of the body is read. Set an input's `maxBodySize`, for example `maxBodySize: "8GiB"`, to raise its limit. A one-shot run of a single `-i` source always uses the default. The file a `source` points to is now written to the temporary folder as it arrives, so a large download needs disk space instead of memory. See [Response size](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/manifest.md#response-size).
- **Building Cassiopeia from source takes Rust 1.100.0 or newer.** The minimum Rust version goes up from 1.96.1 to 1.100.0, the first release whose compiler accepts the code generated by the `typed-builder` derive. Release binaries and the container image are not affected.

### Security

**Redirects carried credentials to other hosts and to internal addresses: [GHSA-jphx-g68h-4272](https://github.com/vela-tools/cassiopeia/security/advisories/GHSA-jphx-g68h-4272). High severity (CVSS 4.0: 8.3). Fixed in this release.**

Cassiopeia followed up to ten redirects to any host when it downloaded a source, read a SensorThings server or wrote to a context broker. On a redirect to another host it removed only the `Authorization`, `Cookie`, `Proxy-Authorization` and `WWW-Authenticate` headers. Every other configured header, such as `X-Api-Key` or `apikey`, went along to the new host, and a `Referer` header carried the previous URL with its query string, including any key in it. A redirect could also point at an internal address, such as a cloud metadata service at `169.254.169.254`. Cassiopeia read the answer as source data and could write it to files or a broker. For broker writes, a `307` or `308` sent the batch and its headers on to the new host, and a `301`, `302` or `303` turned the write into a `GET`. If that `GET` succeeded, as a sign-in page does, the batch counted as written. To exploit this, an attacker needs a source or broker the operator configured to answer with a redirect. That can come from an open redirect on that host, a portal that forwards download links, a misconfigured proxy, or someone tampering with a plain `http://` connection.

Every release up to and including 1.3.1 is affected. The `--input-header` and `--output-header` flags were added in 1.2.0. Before that, the same forwarding applies to broker headers set in a manifest and to the `Referer`. SensorThings reads were added in 1.3.0.

**Every way of getting Cassiopeia 1.3.1 or earlier is affected.**

| How you got Cassiopeia | Affected |
| --- | --- |
| Release binary | Yes |
| Container image | Yes |
| Build from source | Yes |

**How it is fixed.** A redirect that stays within the source's origin, or goes from `http` to `https` on the same host, still carries the input's headers. A redirect to another server is only followed if the request carries no headers at all. Cassiopeia then follows it without headers, never from `https` to `http`, and only to a public address, checking every address the host resolves to. This keeps hand-offs such as a portal redirecting to an object store working. These requests connect directly instead of through a proxy, so they fail on a network that can only reach the internet through one. Any other redirect fails the input immediately, and the error says where it pointed. To read from there, use that URL as the `source`. Cassiopeia no longer sends a `Referer`. The broker writer doesn't follow redirects at all. A `3xx` answer fails the batch under `broker-batch-redirected`, and you can point the output `url` at the redirect target to write there. See [Redirects](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/manifest.md#redirects) and [Broker delivery behavior](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/output.md#broker-delivery-behavior).

**What remains.** A source that is read without headers can still redirect to any public address. It could serve the same content itself anyway.

**A JSON Schema reference could read files outside the schema folders: [GHSA-4vjx-p233-mf82](https://github.com/vela-tools/cassiopeia/security/advisories/GHSA-4vjx-p233-mf82). High severity (CVSS 4.0: 8.3). Fixed in this release.**

During validation against JSON Schemas, a `$ref` whose resolved path began with two slashes, such as `http://localhost//etc/example.json`, named an absolute path outside every schema folder, whatever the host. Cassiopeia read that file with no size limit. A `$id` such as `http://localhost//etc/`, or dot segments such as `..//etc/example.json`, produced the same double slash. The file was loaded as a schema, so values the validator quotes, such as those of an `enum`, showed up in validation reports. A JSON pointer such as `#/db/password` put the string it pointed at into the error that stops a run in `fail` or `fail-when-schema` validation mode, and the error also showed whether a file existed. A reference to a device such as `/dev/zero` was read until memory ran out. To exploit this, an attacker needs control of a schema the run validates against, whether it is given with `--validation-schema` or a manifest `schema`, stored in a schema folder, or part of the Smart Data Models catalog.

Every release up to and including 1.3.1 is affected.

**Every way of getting Cassiopeia 1.3.1 or earlier is affected.**

| How you got Cassiopeia | Affected |
| --- | --- |
| Release binary | Yes |
| Container image | Yes |
| Build from source | Yes |

**How it is fixed.** A reference can now only name a file by a path of plain names below a schema folder. On Windows, paths that start with a drive letter or a network share are refused as well. A `localhost` reference that would leave the schema folders makes its schema fail to compile. A reference to any other host gets the empty schema, the same as any other reference the folders don't hold. Only regular files are read, and schema files over 32 MiB are refused. The largest Smart Data Models schema is about 6 MB. See [Where schemas come from](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/validation.md#where-schemas-come-from).

**A crafted KMZ archive could abort the process or exhaust its memory: [GHSA-c84j-wh4j-2fv5](https://github.com/vela-tools/cassiopeia/security/advisories/GHSA-c84j-wh4j-2fv5). High severity (CVSS 4.0: 8.2). Fixed in this release.**

When reading a KMZ archive, Cassiopeia reserved memory for the size the archive declared for its KML file before reading any of it, with no limit. An archive of a few hundred bytes that declared terabytes aborted the process. An honestly declared size was unpacked in full, and bzip2 or zstd can pack gigabytes of one repeated byte into a few kilobytes, so a small archive could exhaust memory. Format detection also unpacked every `.kml` file in the archive in full. Files in a ZIP archive can share compressed data, so an archive of about 100 KB that listed thousands of them stalled the run. Inputs without a declared format are recognised by their content, so any source a run reads, local or remote, could serve such an archive. The abort or stall stops every input of the run, and a scheduled run hits it again on every cycle.

Every release up to and including 1.3.1 is affected.

**Every way of getting Cassiopeia 1.3.1 or earlier is affected.**

| How you got Cassiopeia | Affected |
| --- | --- |
| Release binary | Yes |
| Container image | Yes |
| Build from source | Yes |

**How it is fixed.** Cassiopeia now opens KMZ archives itself and streams the root document, the first file whose name ends in `.kml`, without reserving memory for it up front. The root document may unpack to at most 100 times the archive's size, and never less than 1 MiB. One that declares more is refused before any of it is read. If a legitimate archive hits this limit, unzip it and read the KML file as `kml`. Format detection now reads only the first 64 KiB of the root document, so a KMZ archive whose KML root element comes later needs `format: "kmz"` or `--type kmz`. See [KML and KMZ](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/source-formats.md#kml-and-kmz).

**Deeply nested KML, XML or WKT could overflow the stack and abort the process: [GHSA-37h8-c6r6-98pm](https://github.com/vela-tools/cassiopeia/security/advisories/GHSA-37h8-c6r6-98pm). High severity (CVSS 4.0: 8.2). Fixed in this release.**

KML and KMZ elements, XML elements, and the brackets of WKT coordinate reference system definitions (read from a Shapefile's `.prj` and a GeoPackage's spatial reference table) were parsed with no limit on nesting depth. Deep enough nesting overflowed the stack of the reading thread and aborted the process. A KMZ archive of about 300 bytes was enough, and so was a 9 KB KML file, a 500-byte zipped Shapefile or a 280 KB XML file. Inputs without a declared format are recognised by their content, so any source a run reads could serve such a file, and an input declared as one of these formats reads whatever its source serves. The abort stops every input of the run.

Every release up to and including 1.3.1 is affected. The GeoPackage path exists from 1.2.0, in builds that read GeoPackage files.

**Every way of getting Cassiopeia 1.3.1 or earlier is affected.**

| How you got Cassiopeia | Affected |
| --- | --- |
| Release binary | Yes, through KML, KMZ, XML and Shapefile input (it reads no GeoPackage files) |
| Container image | Yes |
| Build from source | Yes, and through GeoPackage input with the default features |

**How it is fixed.** Cassiopeia now refuses such input before parsing it. XML elements may nest 256 deep, counting the root element. KML and KMZ elements may nest 64 deep, counting the `kml` root, which leaves room for about 60 nested folders, and KML is parsed on a thread with enough stack for that depth. WKT brackets may nest 32 deep. A Shapefile whose `.prj` nests deeper can't be read, and a GeoPackage table whose definition nests deeper is skipped. See [KML and KMZ](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/source-formats.md#kml-and-kmz) and [XML](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/source-formats.md#xml).

**A zipped Shapefile could fill the disk as it was unpacked: [GHSA-gmwj-3qm4-5f83](https://github.com/vela-tools/cassiopeia/security/advisories/GHSA-gmwj-3qm4-5f83). High severity (CVSS 4.0: 8.2). Fixed in this release.**

Before reading a zipped Shapefile, Cassiopeia extracted every file in it into the system temporary folder, including files the Shapefile doesn't need, with no limit on file size or total size. Files in a ZIP archive can share compressed data, so an archive of a few megabytes could declare hundreds of gigabytes and fill the file system holding the temporary folder. That stops the run and can stop other programs writing to the same file system. A run killed during the read left the extracted files behind. Inputs without a declared format are recognised by their content, so any source a run reads could serve such an archive.

Every release up to and including 1.3.1 is affected.

**Every way of getting Cassiopeia 1.3.1 or earlier is affected.**

| How you got Cassiopeia | Affected |
| --- | --- |
| Release binary | Yes |
| Container image | Yes |
| Build from source | Yes |

**How it is fixed.** Cassiopeia now extracts only the files a layer is read from (`.shp`, `.shx`, `.dbf`, `.prj` and `.cpg`) and leaves metadata and spatial index files in the archive. Before extracting anything, it refuses an archive whose files would unpack to more than 1,032 times its size. That is the most deflate, the usual ZIP compression, can expand data. See [ESRI Shapefile](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/source-formats.md#esri-shapefile).

**What remains.** A blank but valid `.dbf` compresses about 1,000 to 1, like a sparse table does, so a 2 MB archive can still put about 2 GiB on disk. If zipped Shapefiles come from sources you don't trust, point `TMPDIR` at a file system that has room for that, or one with a quota that protects other programs.

**A crafted GRIB file could exhaust memory: [GHSA-xqvh-c94r-x2c2](https://github.com/vela-tools/cassiopeia/security/advisories/GHSA-xqvh-c94r-x2c2). High severity (CVSS 4.0: 8.2). Fixed in this release.**

Cassiopeia allocated memory for a GRIB field according to the number of grid points the field declared, with no limit, before it could tell how much data the field actually encodes. A field packed as one constant value takes a few hundred bytes no matter how large its grid is. A 179-byte file declaring billions of points therefore made Cassiopeia allocate tens of gigabytes, and the process aborted or was killed by the operating system. Inputs without a declared format are recognised by their content, so any source a run reads could serve such a file.

Every release up to and including 1.3.1 is affected. Both GRIB decoders allocate this way, the pure-Rust GRIB2 reader in the release binaries and ecCodes in the container image and in builds from source with the default features.

**Every way of getting Cassiopeia 1.3.1 or earlier is affected.**

| How you got Cassiopeia | Affected |
| --- | --- |
| Release binary | Yes |
| Container image | Yes |
| Build from source | Yes |

**How it is fixed.** Cassiopeia now reads how many points each field declares before decoding it, and refuses a file whose fields declare more than 4,194,304 points in total. That is enough for four fields of a quarter-degree global grid. To read a larger file, split it by region or by field first. See [GRIB](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/source-formats.md#grib).

**What remains.** Each point becomes a record and still takes about 1.2 KB, so a file of a few hundred bytes that declares points up to the limit can still use about 5 GB. If GRIB files come from sources you don't trust, run Cassiopeia with a memory limit, such as a container's.

**A `Retry-After` header could stall a run indefinitely: [GHSA-3m77-mqf8-w5jc](https://github.com/vela-tools/cassiopeia/security/advisories/GHSA-3m77-mqf8-w5jc). High severity (CVSS 4.0: 8.2). Fixed in this release.**

When a source, a SensorThings server or a context broker answered `429` or a `5xx` with a `Retry-After` header, Cassiopeia waited as long as the header asked before retrying, with no upper limit. The request timeout doesn't cover that wait. An answer asking for years, such as `Retry-After: 18446744073709551615`, or naming a date far in the future, left the input waiting until someone stopped the process. The run never ended, and a scheduled run never started its next cycle. To exploit this, an attacker needs to control the answers of a source or broker the run talks to, or to answer in its place on a plain `http://` connection.

Releases 1.2.0 to 1.3.1 are affected. Earlier releases never retry a source, and they retry a broker after 1 s and then 2 s regardless of the header.

**Every way of getting Cassiopeia 1.2.0 to 1.3.1 is affected.**

| How you got Cassiopeia | Affected |
| --- | --- |
| Release binary | Yes |
| Container image | Yes |
| Build from source | Yes |

**How it is fixed.** A `Retry-After` longer than 60 seconds now ends the retries, since retrying sooner would ignore what the server asked. A source fails right away with that answer. A broker batch isn't resent, whole or split, and its entities are reported as failed under `broker-retry-after-too-long`. A scheduled run tries again in its next cycle, so a source or broker that asks clients to wait out an hourly quota or a maintenance window will fail each cycle until then. A number of seconds too large to count is now treated as the longest possible wait. It used to be ignored. See [Retried requests](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/manifest.md#retried-requests) and [Broker delivery behavior](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/output.md#broker-delivery-behavior).

**What remains.** A server can still hold each request for up to two minutes by asking for 60 seconds before each of its two retries.

**Control characters from brokers and sources reached the terminal: [GHSA-q3m8-9xcx-pxgx](https://github.com/vela-tools/cassiopeia/security/advisories/GHSA-q3m8-9xcx-pxgx). Low severity (CVSS 4.0: 2.3). Fixed in this release.**

Some of the text Cassiopeia prints to the terminal comes from outside, and its control characters were printed unescaped. This covers the problem details a broker returns when it rejects a request, the CSV column name in the warning about a renamed duplicate column, and the reading names and units that `cassiopeia sensorthings readings` lists. A broker, a SensorThings server, a proxy in front of either, or a CSV source could put terminal escape sequences into that text, and the terminal acted on them when someone viewed the output. Depending on the terminal, that could clear or rewrite earlier lines and hide warnings, change the window title, write to the clipboard, or show a link that opens a different address. Someone has to view the output in a terminal, and the effect stays inside that terminal.

Every release up to and including 1.3.1 is affected, for output shown in a terminal. The broker path is in every release, the CSV column name path since 1.2.0, and the readings listing since 1.3.0, which introduced it.

**Every way of getting Cassiopeia 1.3.1 or earlier is affected.**

| How you got Cassiopeia | Affected |
| --- | --- |
| Release binary | Yes |
| Container image | Yes |
| Build from source | Yes |

**How it is fixed.** Control characters in outside text are now escaped, so the terminal displays them instead of acting on them. An escape character shows as `\u{1b}` and a tab as `\t`. This applies to anything a broker or source says in a problem, warning or message, and to the tables, names and notes printed by `sensorthings readings`, `ngsi-v2 types`, `ngsi-v2 scaffold`, `sdm list` and `sdm search`. A line break in a problem's explanation or cause starts a new, indented line beneath it, which a parser's excerpt of a document needs. Anywhere else, such as in a headline or a table cell, it shows as `\n`. See [Global options](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/running.md#global-options).

**Temporary files that hold source data were readable by other local users: [GHSA-3mxj-4x6q-j3vh](https://github.com/vela-tools/cassiopeia/security/advisories/GHSA-3mxj-4x6q-j3vh). Low severity (CVSS 4.0: 2.0). Fixed in this release.**

Cassiopeia kept source data in folders it created in the system temporary folder with default permissions. That includes downloads and SensorThings snapshots, the extracted files of zipped Shapefiles, downloaded validation schemas, and the databases and sort files of the disk-backed stores, which `--low-memory`, `memoryProfile: low-memory` or a `redb` store turn on. With the common umask of `022`, any local user could list these folders and read the files. Where the temporary folder is shared, as `/tmp` is on most Linux systems, another local user could read the data a run handled, including data downloaded with credentials that user doesn't have. That was possible while the run used the files and after a killed run left them behind. macOS and Windows give each user a private temporary folder by default, which keeps other users out unless `TMPDIR`, or `TMP` and `TEMP`, point at a shared one.

Every release up to and including 1.3.1 is affected.

**Every way of getting Cassiopeia 1.3.1 or earlier is affected where the temporary folder is shared with other users.**

| How you got Cassiopeia | Affected |
| --- | --- |
| Release binary | Yes, on a host whose temporary folder other users share |
| Container image | Yes, where other users share the container's `/tmp` |
| Build from source | Yes, on a host whose temporary folder other users share |

**How it is fixed.** Every folder Cassiopeia creates in the temporary folder is now named `cassiopeia-` plus a random suffix and is accessible only to the user running Cassiopeia (mode `0700` on Linux and macOS). Files inside keep their default mode, since no other user can reach them. See [Choose the source](https://github.com/vela-tools/cassiopeia/blob/v1.4.0/docs/running.md#choose-the-source).

**What remains.** On Windows the folders inherit the permissions of the temporary folder, in 1.4.0 too, so a `TMP` or `TEMP` pointing at a shared folder still exposes them. Keep both pointing at your own temporary folder, which is the default.

### Changes

#### 🔒 Security

- make temporary folders private to the user
- escape control characters in terminal output
- keep schema references inside the schema folders
- limit where a redirect can take a request
- cap the wait a Retry-After can ask for
- limit the grid points a GRIB file declares
- bound what a zipped Shapefile may unpack to
- limit how deep KML, XML and WKT input may nest
- bound what a KMZ archive may unpack to

#### 🗑️ Deprecations

- deprecate mapping format v4 with a warning, a support policy and a gap form

#### 🚀 Features

- place the diagnostic codes reference
- say where to ask for help under a fatal error
- invite feedback with an occasional notice
- scaffold mappings from an NGSI-v2 broker ([#242](https://github.com/vela-tools/cassiopeia/issues/242))
- scaffold mappings from an NGSI-v2 snapshot ([#241](https://github.com/vela-tools/cassiopeia/issues/241))
- list the entity types a broker holds ([#237](https://github.com/vela-tools/cassiopeia/issues/237))
- map an NGSI-v2 broker inline ([#236](https://github.com/vela-tools/cassiopeia/issues/236))
- list, show and reset NGSI-v2 cursors ([#240](https://github.com/vela-tools/cassiopeia/issues/240))
- read only what changed in a broker ([#239](https://github.com/vela-tools/cassiopeia/issues/239))
- bound and pace the read of a broker ([#234](https://github.com/vela-tools/cassiopeia/issues/234))
- read Orion brokers older than 3.1.0 ([#235](https://github.com/vela-tools/cassiopeia/issues/235))
- select the entities an NGSI-v2 input reads ([#233](https://github.com/vela-tools/cassiopeia/issues/233))
- read the current state of an NGSI-v2 broker ([#232](https://github.com/vela-tools/cassiopeia/issues/232))
- read NGSI-v2 locations as geometries ([#231](https://github.com/vela-tools/cassiopeia/issues/231))
- read local NGSI-v2 snapshots ([#230](https://github.com/vela-tools/cassiopeia/issues/230))
- add percent_decode template filter ([#228](https://github.com/vela-tools/cassiopeia/issues/228))
- produce one attribute instance per list item with each ([#201](https://github.com/vela-tools/cassiopeia/issues/201))
- add a language_map filter that builds a languageMap from the record ([#200](https://github.com/vela-tools/cassiopeia/issues/200))
- add a uri_segment filter that encodes as a URI template does ([#199](https://github.com/vela-tools/cassiopeia/issues/199))
- read local times in a stated format and zone ([#149](https://github.com/vela-tools/cassiopeia/issues/149))
- add date_shift and migrate v4 calls to it ([#119](https://github.com/vela-tools/cassiopeia/issues/119))
- rank instances by rendered datasetid in v5 ([#182](https://github.com/vela-tools/cassiopeia/issues/182))
- write mapping format v5 from the mapping wizard ([#143](https://github.com/vela-tools/cassiopeia/issues/143))
- migrate v4 mappings to v5 with mapping migrate ([#142](https://github.com/vela-tools/cassiopeia/issues/142))
- read data model in mapping format v5
- link entities with ids and produce one entity per item in mapping format v5 ([#139](https://github.com/vela-tools/cassiopeia/issues/139))
- read mapping format v5 ([#138](https://github.com/vela-tools/cassiopeia/issues/138))
- add the as_string to as_geometry reading filters ([#136](https://github.com/vela-tools/cassiopeia/issues/136))
- add the ascii_id and tokens template filters ([#135](https://github.com/vela-tools/cassiopeia/issues/135))

#### 🐛 Bug Fixes

- use Option::map_or_default now that the MSRV allows it
- name chrono 0.4.46 in the RUSTSEC-2026-0543 ruling
- type the feedback counts and mailbox, list every help-line code, accept off
- refuse a stated null maxBodySize
- let a feedback notice stderr refuses go instead of panicking
- raise ingest-crs-assumed only for a layer that gave a geometry
- read a NetCDF column over the shared time once per file
- clear the rustdoc warnings and deny them in CI
- leave out a character split where a kept body head ends
- skip the feedback notice when another command holds its lock
- open the feedback notice rotation with the production question
- **docker:** let any user write the feedback notice state
- treat a feedback state file that is not UTF-8 as damaged
- read a refused answer's body no further than the 2 KiB kept
- write a remote download to disk as it arrives
- prune old log files quietly by the date in their names
- warn on an unwritable log folder and keep seven log files
- keep only needed NetCDF station chunks ([#115](https://github.com/vela-tools/cassiopeia/issues/115))
- pair shapefile shapes with their own dbf records past deleted ones ([#110](https://github.com/vela-tools/cassiopeia/issues/110))
- keep feedback notices off stopped runs and lock their state
- bound remote response bodies by maxBodySize ([#195](https://github.com/vela-tools/cassiopeia/issues/195))
- surface reader warnings and write log file
- read a shapefile's numbers from the text its .dbf stores
- read a redirected context from its final URL
- let the image run under any --user
- run trials alone on Orion before 2.5.0
- count delay from the previous answer
- name a user's servicePath in the path warning
- show why a broker body is no JSON
- keep generate's output flags without -w
- address the review of the NGSI-v2 scaffold ([#241](https://github.com/vela-tools/cassiopeia/issues/241))
- stop a types listing a broker does not page ([#236](https://github.com/vela-tools/cassiopeia/issues/236), [#237](https://github.com/vela-tools/cassiopeia/issues/237), [#238](https://github.com/vela-tools/cassiopeia/issues/238))
- keep the time an entity was last written for ([#239](https://github.com/vela-tools/cassiopeia/issues/239))
- read missing members in conditions as false ([#229](https://github.com/vela-tools/cassiopeia/issues/229))
- treat comprehension variables as bound ([#197](https://github.com/vela-tools/cassiopeia/issues/197))
- resolve the nits of the pre-pr check of v5
- exit 2 on an unreadable manifest in --check ([#142](https://github.com/vela-tools/cassiopeia/issues/142))
- key observed relationships by datasetid in v5 ([#182](https://github.com/vela-tools/cassiopeia/issues/182))
- resolve the nits of the review of the minor mapping format v5 fixes
- resolve the findings of the review of the minor mapping format v5 fixes
- resolve the minor findings of the mapping format v5 review
- write a migrated mapping to a .json file as plain JSON
- leave out ascii_id from a gated synthetic peer's idiomatic id
- exit 1 from mapping migrate --check --idiomatic when it applies an alternative
- show why a mapping cannot be migrated under mapping migrate --check
- warn once about a v4 mapping file however its path is written
- report a synthetic peer of other data models as changed in mapping migrate
- name a sub-attribute's qualifier losses by its path
- rank a dataset two declarations of one attribute name as one instance
- write an id several templates give as one entity of all their types
- keep empty text in v5 structured values as a whole value keeps it
- keep a record's repeated objects in a list relationship
- let a later record's value fill a null field when records merge
- rank observed relationship objects with their attribute
- drop a v5 property whose value holds only nulls
- give each series observation its own observed relationship objects
- keep nested relationships apart per datasetid instance
- drop links to unwritten entities and report v5 warnings per entity template ([#139](https://github.com/vela-tools/cassiopeia/issues/139))
- resolve mapping v5 review findings
- count reading filter failures per code and read the same through tera ([#136](https://github.com/vela-tools/cassiopeia/issues/136))

#### ⚡ Performance

- decompress shared station chunks once ([#115](https://github.com/vela-tools/cassiopeia/issues/115))
- decode a shared NetCDF time axis once ([#115](https://github.com/vela-tools/cassiopeia/issues/115))
- read large NetCDF grids and station archives in bounded memory ([#115](https://github.com/vela-tools/cassiopeia/issues/115))
- keep only the record keys an each's template reads
- share one record across an each's entities ([#193](https://github.com/vela-tools/cassiopeia/issues/193))

<details>
<summary>Internal changes (68)</summary>

#### 🔧 Refactor

- drop clones and bools in NetCDF series ([#115](https://github.com/vela-tools/cassiopeia/issues/115))
- address cursor and findings review ([#226](https://github.com/vela-tools/cassiopeia/issues/226), [#227](https://github.com/vela-tools/cassiopeia/issues/227))
- hold cursor stores of any input kind ([#227](https://github.com/vela-tools/cassiopeia/issues/227))
- share pacing, stop check and findings ([#226](https://github.com/vela-tools/cassiopeia/issues/226))
- extract time point and paged-read crates ([#225](https://github.com/vela-tools/cassiopeia/issues/225))
- extract the shared cursor store ([#224](https://github.com/vela-tools/cassiopeia/issues/224))
- compile v4 mappings into one typed model ([#137](https://github.com/vela-tools/cassiopeia/issues/137))

#### 📚 Documentation

- say what feedback status shows instead of when the next notice is due
- say the NetCDF chunk cache fallback is noted in the log file only
- say when mongodb refuses an unindexed sort
- add the broker suite's guide sentences
- a cycle with a failed input writes nothing
- narrow the scaffold's relationship note row
- list tera 2.4 built-ins and tera 1 changes ([#116](https://github.com/vela-tools/cassiopeia/issues/116))
- write the unitCode and tokens examples of the templates guide in format v5
- describe the v5 mapping model in the concepts and architecture pages
- report that a migrated synthetic peer warns when its id renders nothing
- show mapping format v5 in the readme and the guides ([#145](https://github.com/vela-tools/cassiopeia/issues/145))
- say v5 names a smart data model by dataModel, not type ([#194](https://github.com/vela-tools/cassiopeia/issues/194))

#### 📦 Dependencies

- bump rust-toolchain from 1.100.0 to 1.100.1

#### 🏗️ Build

- wait a week before dependabot proposes an update
- fail release notes on an unconventional commit
- run the image's shell steps with pipefail

#### 👷 CI

- test the release build in the broker suite
- build the image only for a release
- run the broker suite only after a merge to main
- run only the gates a change touches
- run every check in one workflow behind ci-ok
- check commit subjects and pull request titles
- scan the history for secrets with gitleaks
- lint the dockerfile with hadolint and buildkit
- check shell scripts with shellcheck
- audit workflows with zizmor
- lint workflows with actionlint
- run the broker suite when its workflow or stacks change
- build the image when the dockerfile changes
- drop caches from release workflows
- keep checkout credentials out of the workspace
- verify the declared msrv on every change
- let the broker suite's workflow parse

#### 🧪 Tests

- let the log file test pass a run that crosses UTC midnight
- run broker-suite stacks side by side
- shorten the broker suite's slowest trials
- record M03's generated manifest snapshot
- run L10 on every Orion before 4.3.0
- make room for F15 in family F
- split F07 by Orion's idPattern answer
- keep G10 snapshots apart by milliseconds
- spell batch actions as each Orion reads
- read held ids in the creDate index's order
- end the ngsiv1 trait before Orion 4.0.0
- suite scenarios for writers and failures
- suite scenarios for cursors and commands
- suite scenarios for values and paging
- add the NGSI-v2 real-broker suite
- record what an NGSI-v2 read writes ([#238](https://github.com/vela-tools/cassiopeia/issues/238))
- prove and document date, before and after ([#198](https://github.com/vela-tools/cassiopeia/issues/198))
- prove tera expression forms keep their type ([#196](https://github.com/vela-tools/cassiopeia/issues/196))
- cover every value and uri row of mapping v5 ([#138](https://github.com/vela-tools/cassiopeia/issues/138))
- compare the files, contexts and schemas of migrated golden runs with v4

#### 🧹 Chores

- update dependencies
- update base images and pinned tools
- update rust to 1.100.1
- raise the MSRV to 1.100.0 for typed-builder 0.24.0
- update dependencies
- update dependencies
- update dependencies
- update dependencies

</details>

## [1.3.1](https://github.com/vela-tools/cassiopeia/compare/v1.3.0...v1.3.1) - 2026-11-25

### Highlights

**This is the first release to come with SBOMs, a VEX document and full licence texts.**

- The release binaries now carry the list of Rust crates they were built from, so a vulnerability scanner can check them directly. Every binary is scanned before it's published.
- Each archive and the container image include the licence texts of every crate they're built from. The image also includes those of the C libraries it compiles in.
- The image carries a signed VEX document that tells scanners which advisories don't affect it, and the same document is attached to the release. [Advisory rulings](https://github.com/vela-tools/cassiopeia/blob/v1.3.1/docs/advisory-rulings.md) explains why each one doesn't apply.
- Each platform image carries signed SPDX and CycloneDX SBOMs, and the CycloneDX ones are attached to the release too.

[Verifying the image](https://github.com/vela-tools/cassiopeia/blob/v1.3.1/docs/docker.md#verifying-the-image) shows how to check the signatures.

### Security

**A crafted SensorThings next link can crash Cassiopeia ([RUSTSEC-2026-0592](https://rustsec.org/advisories/RUSTSEC-2026-0592)). Fixed in this release.**

When a SensorThings server answers with an `@iot.nextLink`, Cassiopeia checks that the link stays on the service root's origin, so a read never sends its input's headers, and the credentials in them, to another host. That check calls `Url::origin()` from the `url` crate. In `url` 2.5.8 and earlier, the function calls itself once for every `blob:` prefix in a URL, with no limit. A next link built from about 10,000 nested `blob:` prefixes, roughly 50 KB, overflows the stack of the thread that reads it, and the process aborts.

The abort stops every input in the run. A scheduled run that keeps reading the same server aborts on every cycle, and `cassiopeia sensorthings readings` crashes the same way. To send such a link, an attacker has to control the server's responses, so it would be the server's operator or someone who can tamper with a plain `http://` connection to it. Cassiopeia aborts before it requests the link, so nothing is sent anywhere, and the crash doesn't read memory or run code.

Every build of Cassiopeia 1.3.0 is affected, including the release binaries, the container image and builds from source. Earlier releases can't read SensorThings servers at all. Until you upgrade, only read SensorThings servers you trust, and only over `https://`.

**How it is fixed.** This release updates `url` to 2.5.9. Its `Url::origin()` only looks inside a `blob:` URL when the inner URL is `http`, `https` or `file`. Any other `blob:` URL gets an opaque origin, and the function never calls itself. A next link of nested `blob:` prefixes now fails the origin check the way a link to another host does, and the input fails without sending the request, as [Reading a server](https://github.com/vela-tools/cassiopeia/blob/v1.3.1/docs/source-formats.md#reading-a-server) describes. SensorThings servers don't page through `blob:` URLs, so the update doesn't refuse anything legitimate.

### Changes

#### 🔒 Security

- bump url dependency

#### 🐛 Bug Fixes

- read the c library licences

This list leaves out 17 internal changes. The [commit history](https://github.com/vela-tools/cassiopeia/compare/v1.3.0...v1.3.1) has them.

## [1.3.0](https://github.com/vela-tools/cassiopeia/compare/v1.2.0...v1.3.0) - 2026-11-19

### Highlights

#### SensorThings API

**Cassiopeia can now read from OGC SensorThings API servers.** Point an input at a server's service root and set its `format` to `sensorthings`. Cassiopeia fetches the Datastreams and MultiDatastreams and attaches each reading to its Thing, location, observed property and sensor, so a mapping gets the same record shape no matter which server it reads. By default it reads the newest value of each data stream. A `range` read gets everything within a time window instead. Each read is written to a snapshot file before it is processed, and you can keep that file as a test fixture or feed it back in later as a local input. To see what a server has before writing a mapping, run `cassiopeia sensorthings readings`. Cassiopeia has been run against FROST-Server, RIVM Samen Meten, 52°North and istSOS4, and the [SensorThings API](https://github.com/vela-tools/cassiopeia/blob/v1.3.0/docs/source-formats.md#sensorthings-api) guide covers where they behave differently.

**Incremental reads pick up where the last cycle left off.** With `read: { incremental }`, a cycle asks each data stream only for the readings added since the last successful cycle, and a cursor keeps track of how far it got. The cursor only advances once the whole cycle has gone through. A scheduled job therefore sends every reading once, and a cycle that fails or gets stopped leaves the cursor alone, so the next cycle reads those readings again. Use `cassiopeia sensorthings cursor` to list, inspect or reset cursors. [Reading new readings](https://github.com/vela-tools/cassiopeia/blob/v1.3.0/docs/source-formats.md#reading-new-readings) explains the details, and [Persisting cursors](https://github.com/vela-tools/cassiopeia/blob/v1.3.0/docs/docker.md#persisting-cursors) shows how to keep cursors on a Docker volume.

**Nine new examples use real SensorThings servers.** Examples 43 to 51 in [cassiopeia-examples](https://github.com/vela-tools/cassiopeia-examples/tree/v1.3.0) all run against public servers. Among them are river gauges in Thuringia, the British Geological Survey's monitoring stations, a bicycle counter in Hamburg, a weather station on a STAplus test server, and Taiwan's Civil IoT air quality, weather, rain and flood services. Every example is a full run with its mapping, the commands, the output you should get, and an explanation of why the mapping is written that way. They begin with [a latest read](https://github.com/vela-tools/cassiopeia-examples/blob/v1.3.0/examples/43-sensorthings-latest-read/example.md) and build up through range and incremental reads, a station inventory, Things with several Locations, MultiDatastreams and HistoricalLocations. [The last one](https://github.com/vela-tools/cassiopeia-examples/blob/v1.3.0/examples/51-sensorthings-taiwan-end-to-end/example.md) keeps a broker's temporal API up to date from five Taiwanese services with a single manifest, and has to cope with sentinel values and services that no longer respond.

#### Running Cassiopeia

**Running the same inputs twice gives the same output.** When several records or inputs contributed to one entity, the value it ended up with, the order of its relationship targets and even its position in an output file could change between runs, depending on which record reached the entity store first. Cassiopeia now goes by source order, input by input as the manifest lists them and record by record within each input. Two runs of the same manifest write identical files, whichever entity store you use. See [Start with the result](https://github.com/vela-tools/cassiopeia/blob/v1.3.0/docs/mapping.md#start-with-the-result).

**Scheduled containers shut down cleanly.** `docker stop`, Kubernetes and systemd all send SIGTERM, which Cassiopeia used to ignore. A container would wait out its grace period and then get killed with exit code 137. SIGTERM and SIGHUP are now handled like Ctrl+C. The current cycle stops at its next stopping point, an atomic broker output sends nothing, no cursor moves, and the process exits with status 0. Each cycle also deletes its downloads when it finishes. Before, every cycle left a folder behind in the temporary directory. See [Stop a run](https://github.com/vela-tools/cassiopeia/blob/v1.3.0/docs/running.md#stop-a-run).

### Breaking changes

- **`yes`, `no`, `on` and `off` in a CSV field now stay text.** They used to be turned into booleans as soon as the row was read, which mangled codes that happen to be spelled that way. Norway's ISO 3166 code `NO` came out as `false`, for instance. Now only `true` and `false` become booleans. If a column really holds yes/no answers, add `transformation: "boolean"` to the attribute that reads it. That transformation still accepts all six words. See [Value inference](https://github.com/vela-tools/cassiopeia/blob/v1.3.0/docs/source-formats.md#value-inference).
- **Attributes can no longer be named after terms NGSI-LD reserves** (#134). A mapping could declare an attribute called `id`, `type`, `scope`, `expiresAt`, `observedAt`, `unitCode`, `datasetId` or another reserved name, and Cassiopeia wrote it like any other attribute. For `id`, `type`, `scope` and `expiresAt`, that left the entity with the same member twice. Such a mapping now fails to load with an error that names the attribute. Either rename it, or move `scope` and `expiresAt` to the top-level keys and `observedAt`, `unitCode` and `datasetId` into the attribute's `properties`. See [Map an attribute](https://github.com/vela-tools/cassiopeia/blob/v1.3.0/docs/mapping.md#map-an-attribute).
- **Targets of a normalized `ListRelationship` are now objects** (#126). The normalized `objectList` used to be a list of bare URI strings. ETSI GS CIM 009 v1.9.1 clause 4.5.22.2 requires each entry to be an object, so it is now written as `{ "object": "<uri>" }`. Concise and simplified output have not changed. If you read normalized files with your own code, take the URI from each entry's `object` member. See [ListRelationship](https://github.com/vela-tools/cassiopeia/blob/v1.3.0/docs/ngsi-ld/attribute-types.md#listrelationship).
- **An instance whose `datasetId` is not a URI is now dropped** (#129). Cassiopeia used to throw such a `datasetId` away without telling anyone, which turned the instance into the attribute's default instance. Now the instance itself is left out and the run warns with `extractor-dataset-id-not-a-uri`. A `datasetId` may also be any absolute URI now, not just a URN. See [Carry several instances under one name](https://github.com/vela-tools/cassiopeia/blob/v1.3.0/docs/mapping.md#carry-several-instances-under-one-name).

### Changes

#### 🚀 Features

- warn about mapping keys without effect ([#133](https://github.com/vela-tools/cassiopeia/issues/133))
- write each entity of a record on its own ([#132](https://github.com/vela-tools/cassiopeia/issues/132))
- decode json text in jsonproperty by default ([#131](https://github.com/vela-tools/cassiopeia/issues/131))
- rank each attribute and instance by its own observedat as an instant ([#128](https://github.com/vela-tools/cassiopeia/issues/128), [#141](https://github.com/vela-tools/cassiopeia/issues/141))
- warn when a sensorthings read gets observations without their feature of interest ([#171](https://github.com/vela-tools/cassiopeia/issues/171))
- read the times and observed area of each sensorthings data stream ([#167](https://github.com/vela-tools/cassiopeia/issues/167))
- read sensorthings things that have no data streams ([#166](https://github.com/vela-tools/cassiopeia/issues/166))
- read where a sensorthings thing has been from its historical locations ([#163](https://github.com/vela-tools/cassiopeia/issues/163))
- read every location of a sensorthings thing ([#162](https://github.com/vela-tools/cassiopeia/issues/162))
- read sensorthings multidatastreams ([#156](https://github.com/vela-tools/cassiopeia/issues/156))
- read the sensor of each sensorthings data stream ([#155](https://github.com/vela-tools/cassiopeia/issues/155))
- read where each sensorthings reading was taken from its feature of interest ([#154](https://github.com/vela-tools/cassiopeia/issues/154))
- inspect and reset sensorthings cursors from the command line ([#102](https://github.com/vela-tools/cassiopeia/issues/102))
- read new sensorthings readings incrementally through a cursor ([#101](https://github.com/vela-tools/cassiopeia/issues/101))
- keep sensorthings read positions in a persistent cursor store ([#106](https://github.com/vela-tools/cassiopeia/issues/106), [#100](https://github.com/vela-tools/cassiopeia/issues/100))
- read a time range of readings from a sensorthings api server ([#99](https://github.com/vela-tools/cassiopeia/issues/99))
- list the readings a sensorthings api server offers ([#98](https://github.com/vela-tools/cassiopeia/issues/98))
- read the latest readings from a sensorthings api server ([#107](https://github.com/vela-tools/cassiopeia/issues/107), [#97](https://github.com/vela-tools/cassiopeia/issues/97))
- read sensorthings snapshot files and refuse range snapshots without series output ([#105](https://github.com/vela-tools/cassiopeia/issues/105), [#96](https://github.com/vela-tools/cassiopeia/issues/96))
- add cefact_unit template filter ([#93](https://github.com/vela-tools/cassiopeia/issues/93))

#### 🐛 Bug Fixes

- report the collector to profiler channel once in the run summary
- show the root cause beside the outermost one in concise diagnostics
- count schema warnings of a series run per entity, not per record
- list cursors only once the run has stopped
- judge polygon winding in the longitude/latitude plane
- retry downloads that fail in transport and stop a cycle stopped during its retry wait
- read only true and false as booleans in csv fields
- take a shared attribute name whole from the first mapping that gives it a value
- **cli:** say what manifest generate records
- give each synthetic entity one mapping id per run
- sort redb ids for hand-off in bounded runs ([#178](https://github.com/vela-tools/cassiopeia/issues/178))
- treat a stop in a retry wait or broker delivery as no error ([#152](https://github.com/vela-tools/cassiopeia/issues/152))
- watch stop signals only in map and readings ([#150](https://github.com/vela-tools/cassiopeia/issues/150))
- report the failure of the first input listed
- merge shared-mapping inputs in manifest order ([#181](https://github.com/vela-tools/cassiopeia/issues/181))
- keep relationship targets in source order ([#180](https://github.com/vela-tools/cassiopeia/issues/180))
- remove each cycle's downloads when it ends ([#151](https://github.com/vela-tools/cassiopeia/issues/151))
- stop on sigterm, report stopped cycles ([#150](https://github.com/vela-tools/cassiopeia/issues/150), [#152](https://github.com/vela-tools/cassiopeia/issues/152))
- refuse attributes named after reserved names ([#134](https://github.com/vela-tools/cassiopeia/issues/134))
- count each reason a record is skipped under its own code ([#130](https://github.com/vela-tools/cassiopeia/issues/130))
- write any absolute uri as a datasetid and drop the instance whose datasetid is no uri with a warning ([#129](https://github.com/vela-tools/cassiopeia/issues/129))
- write the entities of a current-state file in the order of their first records so every run and store writes the same files ([#178](https://github.com/vela-tools/cassiopeia/issues/178))
- keep each entity's records in source order so repeated runs keep the same values and write the same series files ([#170](https://github.com/vela-tools/cassiopeia/issues/170), [#177](https://github.com/vela-tools/cassiopeia/issues/177))
- write each normalized list relationship target as an object holding its uri under object ([#126](https://github.com/vela-tools/cassiopeia/issues/126))
- bundle the data integrity context the core context imports so value type expansion stays offline
- write the page size of a sensorthings discovery before its expansion ([#169](https://github.com/vela-tools/cassiopeia/issues/169))
- check the members a schema requires on the entity a sensorthings series run writes ([#168](https://github.com/vela-tools/cassiopeia/issues/168))
- **cli:** align manifest generate flags with map and correct temporal output docs ([#95](https://github.com/vela-tools/cassiopeia/issues/95))
- report a unitcode that is not a un/cefact code ([#94](https://github.com/vela-tools/cassiopeia/issues/94))

#### ⚡ Performance

- sort redb ids for hand-off through extsort run files
- select only the observation members a sensorthings read uses ([#165](https://github.com/vela-tools/cassiopeia/issues/165))

This list leaves out 33 internal changes. The [commit history](https://github.com/vela-tools/cassiopeia/compare/v1.2.0...v1.3.0) has them.

## [1.2.0](https://github.com/vela-tools/cassiopeia/compare/v1.1.1...v1.2.0) - 2026-11-11

### Highlights

**Two new source formats: GeoPackage and NetCDF.**

- [GeoPackage](https://github.com/vela-tools/cassiopeia/blob/v1.2.0/docs/source-formats.md#geopackage) (`geopackage`) reads every features and attributes table of an OGC GeoPackage as one record per row, with geometries reprojected to WGS 84 and each table routed to its own collection when a file has several. A table that cannot be read, such as a view, is skipped with a warning instead of stopping the run. GeoPackage support needs SQLite, so it is part of the default source build and the Docker image but not the release binaries; see Security below.
- [NetCDF](https://github.com/vela-tools/cassiopeia/blob/v1.2.0/docs/source-formats.md#netcdf) (`netcdf`) reads the classic CDF-1, CDF-2 and CDF-5 formats and NetCDF-4 on HDF5 in pure Rust, so every build has it, the release binaries included. A gridded file, as Copernicus CAMS, CMEMS and ERA5 publish them, gives the same wide location records as GRIB, so one mapping style serves both formats. A CF `timeSeries` station file gives one record per observation in all five CF layouts, and times in non-Gregorian calendars are written as the right Gregorian dates.

**CSV that copes with real-world files.** Cassiopeia now detects a file's character encoding, including byte order marks, spreadsheet UTF-16 exports without one, Windows-1252 and ISO-8859-2, and a server's declared `charset`. It skips title rows above the table, joins stacked header rows into one name per column, skips a row of another width with a warning instead of misreading it, and reads backslash-escaped quotes and CR line endings. When detection still gets a file wrong, a manifest input can state its [`dialect`](https://github.com/vela-tools/cassiopeia/blob/v1.2.0/docs/manifest.md#csv-dialect), and `cassiopeia profile` prints the detected dialect in that same syntax.

**JSON beyond a top-level array.** An input with a `mappings` list reads arrays of objects nested at any depth as collections, and a lone object on a collection path is read as one item. Each GeoJSON feature's record now carries its `FeatureCollection`'s foreign members and `bbox` under `featureCollection`.

**Authenticated, resilient downloads.** A remote input can send its own HTTP [`headers`](https://github.com/vela-tools/cassiopeia/blob/v1.2.0/docs/manifest.md#per-input-headers), or `--input-header` on the command line, for an API key. A manifest reads [environment variables](https://github.com/vela-tools/cassiopeia/blob/v1.2.0/docs/manifest.md#environment-variables) as `${NAME}`, so credentials stay out of the file. A source that answers `429` or a `5xx` is retried with backoff, honouring `Retry-After`.

**Richer, stricter NGSI-LD output.**

- An entity can carry an [`expiresAt`](https://github.com/vela-tools/cassiopeia/blob/v1.2.0/docs/mapping.md#set-an-expiry).
- An attribute can [declare its `valueType`](https://github.com/vela-tools/cassiopeia/blob/v1.2.0/docs/mapping.md#declare-a-values-datatype), and `datetime`, `date` and `time` values are typed. `datetime` reads many more real-world spellings, such as basic-format offsets, RFC 9557 zoned timestamps and Unix epochs, and keeps at most the six fractional digits NGSI-LD admits.
- Entities never carry JSON `null`, which NGSI-LD does not allow.

**New transformations.** `iri` and `urn` read identifiers, and `json` reads JSON text as the value it encodes. A `ListProperty` reads each item with its declared transformation.

**Mappings fail fast.** More mistakes stop a mapping when it loads, naming the attribute, instead of failing on every record: a transformation the attribute type cannot use, `instances` below a top-level attribute, an illegal literal scope, and a misplaced `valueType`. Warnings about a missing field or a failing template now name the field and the attribute by their full path.

### Breaking changes

- **Relative paths in a manifest resolve next to the manifest** (#46), not against the directory Cassiopeia is started from. A manifest whose paths were written relative to the working directory needs them rewritten relative to the manifest file, or made absolute. Paths given on the command line still resolve against the working directory.
- **The null-handling options are gone.** `--writer-skip-null` and `--validation-skip-null` on `cassiopeia map`, `--skip-null` and `--validation-skip-null` on `cassiopeia manifest generate`, and the manifest's `output.skipNull` and `output.validation.skipNull` are removed; delete them from scripts and manifests. Entities never carry JSON `null` (#77): a `null` inside an array or object is left out with a warning, and an attribute whose value is only `null` is dropped. An attribute whose source holds empty text is now written as `""`, where the old default left it out.
- **`--header` is now `--output-header`.** It still sets headers on Context Broker requests; the new `--input-header` sets them on input downloads.
- **A transformation an attribute type cannot use stops the mapping from loading**, naming the attribute, where it used to fail on every record or be ignored. A `Relationship` or `ListRelationship` takes no transformation at all.
- **A `VocabProperty` value must be an absolute IRI.** A value that is not is dropped with an `extractor-iri-unreadable` warning; `transformation: "urn"` admits only a URN.
- **`object` and `array` read JSON text** (#52): text such as `[1,2]` now becomes the array it encodes. A `JsonProperty` whose JSON arrives as text, as every CSV field does, needs `transformation: "json"`. A `JsonProperty` keeps any `null` inside its raw JSON as the source has it, and refuses a value that is not an object or an array of objects.
- **A transformation on an attribute built from nested `mappings` is applied** to the object they build (#61), where it used to be ignored unless it was a geometry transformation.
- **A failing `Relationship` source costs only that relationship** (#54): the entity is still written, with a warning, where the whole record used to be skipped.
- **A geometry outside WGS 84 is refused** (#66). An attribute whose coordinates fall outside longitude ±180 or latitude ±90, as projected coordinates do, is now dropped with a warning naming it, where it used to be written.
- **The Docker image has no shell.** Its runtime is now distroless, so `docker exec` into a shell no longer works; run `cassiopeia` subcommands through `docker run`. The image is now also tagged without the `v` prefix, as `1.2.0`.
- **Building GRIB1 support from source needs different tools.** The build compiles a bundled ecCodes and no longer uses a system one: it needs CMake, a C and C++ compiler, `git`, `libclang` and OpenJPEG. See [Build tools for GRIB1](https://github.com/vela-tools/cassiopeia/blob/v1.2.0/docs/getting-started.md#build-tools-for-grib1).

### Security

**SQLite write-ahead logs in GeoPackages: [RUSTSEC-2026-0459](https://rustsec.org/advisories/RUSTSEC-2026-0459), [CVE-2026-119375](https://nvd.nist.gov/vuln/detail/CVE-2026-119375), [GHSA-72w2-rjgg-q729](https://github.com/advisories/GHSA-72w2-rjgg-q729). Medium severity (CVSS 4.0: 6.8). Mitigated in this release.**

SQLite before 3.54.0 can return leftover bytes of the process's memory as ordinary row data when it opens a database together with a crafted write-ahead log, a `-wal` file beside the database, whose page size differs from the database's. Cassiopeia reads GeoPackages through SQLite, so such a pair of files could make data from Cassiopeia's own memory, which can include other inputs or broker credentials, appear in the entities it writes to files or sends to a context broker. Exploiting it requires someone who can supply both files to a run; the leaked bytes then reach whoever can read the run's output.

GeoPackage support is new in v1.2.0, so no earlier release is affected.

**The release binaries and the Docker image are not affected.**

| How you got Cassiopeia | Affected |
| --- | --- |
| A release binary from this page | No. The release binaries are built without GeoPackage support and contain no SQLite. |
| The Docker image `ghcr.io/vela-tools/cassiopeia:v1.2.0` | No. It links SQLite 3.54.1, which carries the fix, and its new distroless base contains no other SQLite. |
| Built from source without the `geopackage` feature | No. The build contains no SQLite. |
| Built from source against a system SQLite: `geopackage` without `geopackage-bundled` | No, as long as the system SQLite is 3.54.0 or newer, or your distribution has backported the fix to it. |
| Built from source with the bundled SQLite: the default features, as `cargo install` and `cargo build` use | Only in the narrow case described below. |

Run `cassiopeia --version` to see which build you have. Its `features` line shows `-geopackage` for a build without GeoPackage support, `+geopackage · -geopackage-bundled` for a build linked against a system SQLite, as the Docker image is, and `+geopackage · +geopackage-bundled` for a build with the bundled SQLite.

**How it is mitigated.** Every build now refuses a GeoPackage that has a write-ahead log beside it, before SQLite opens the file, and the error names the log. SQLite reads such a log whenever one exists, whatever the GeoPackage itself declares, so the presence of the log is what Cassiopeia refuses. Cassiopeia also hands SQLite the GeoPackage's resolved absolute path, so a symbolic link cannot point SQLite at a log the check did not see. A legitimate log is usually left by a program that still has the GeoPackage open, such as QGIS: close that program and run again. See [Write-ahead logs](https://github.com/vela-tools/cassiopeia/blob/v1.2.0/docs/source-formats.md#write-ahead-logs).

**What remains for builds with the bundled SQLite.** The bundled SQLite is still 3.53.2, because the crates Cassiopeia reads GeoPackages through do not yet bundle 3.54. The refusal covers a log that is present when Cassiopeia opens the GeoPackage, but SQLite looks for the log again at the start of every read transaction. Someone who can write to the GeoPackage's directory while a run is in progress could therefore add a log after the check. Only a patched SQLite closes that gap. If an untrusted party can write to your input directories while Cassiopeia runs, use the Docker image, or build against a system SQLite that carries the fix, as [GeoPackage and SQLite](https://github.com/vela-tools/cassiopeia/blob/v1.2.0/docs/getting-started.md#geopackage-and-sqlite) describes. Check your distribution first: at the time of this release, neither Debian 13 nor Ubuntu 26.04 has shipped a fixed SQLite. A later release will update the bundled SQLite once the upstream crates ship it, and the temporary `geopackage-bundled` feature will be removed then.

**Scanner reports.** The Docker image's binary is now built with `cargo auditable`, so `cargo audit bin` and container scanners such as Trivy and Grype can see the Rust crates inside it. They report RUSTSEC-2026-0459 against the `libsqlite3-sys` crate. That advisory covers the SQLite the crate bundles, which the image does not compile in, so the report does not apply to the image. It goes away with the bundled SQLite update.

### Changes

#### ⚠️ Breaking changes

- add the iri and urn transformations and read a vocab property as an iri
- keep a json property's nulls and warn when a value holds only nulls
- refuse a transformation an attribute type cannot use when the mapping loads
- keep the entity when a relationship source template fails ([#54](https://github.com/vela-tools/cassiopeia/issues/54))
- apply the declared transformation to an object built from nested mappings ([#61](https://github.com/vela-tools/cassiopeia/issues/61))
- read json text in object, array and a new json transformation ([#52](https://github.com/vela-tools/cassiopeia/issues/52))
- resolve a manifest's relative paths next to the manifest ([#46](https://github.com/vela-tools/cassiopeia/issues/46))
- never write json null in an entity ([#77](https://github.com/vela-tools/cassiopeia/issues/77))

#### 🔒 Security

- run the docker image on distroless so it ships no vulnerable system sqlite
- link the docker image against sqlite 3.54.1 built from source instead of the bundled copy
- add a geopackage-bundled feature so a build can link the system sqlite
- refuse a geopackage with a write-ahead log beside it (RUSTSEC-2026-0459)

#### 🚀 Features

- write single-precision netcdf and grib values as their shortest decimal ([#92](https://github.com/vela-tools/cassiopeia/issues/92))
- ingest netcdf grids and cf timeseries station files
- declare the valuetype of an attribute in a mapping ([#48](https://github.com/vela-tools/cassiopeia/issues/48))
- ingest geopackage feature and attribute tables
- refuse a geometry whose coordinates are outside wgs 84 ([#66](https://github.com/vela-tools/cassiopeia/issues/66))
- keep a geometry collection on a property under the geometry transformation
- read each item of a list property with its declared transformation
- read featurecollection members from each geojson feature's record ([#42](https://github.com/vela-tools/cassiopeia/issues/42))
- read a lone json object on a listed collection path as one item ([#34](https://github.com/vela-tools/cassiopeia/issues/34))
- map json records nested below the top level as collections ([#34](https://github.com/vela-tools/cassiopeia/issues/34))
- retry a source that answers 429 or 5xx ([#40](https://github.com/vela-tools/cassiopeia/issues/40))
- read environment variables in a manifest ([#36](https://github.com/vela-tools/cassiopeia/issues/36))
- send request headers when fetching an input ([#35](https://github.com/vela-tools/cassiopeia/issues/35))
- let a manifest input state its csv dialect ([#38](https://github.com/vela-tools/cassiopeia/issues/38))
- join stacked csv header rows into one field name per column ([#37](https://github.com/vela-tools/cassiopeia/issues/37))
- read iso 8601 basic and hour-only offsets in datetime ([#49](https://github.com/vela-tools/cassiopeia/issues/49))
- emit an entity-level expiresat member ([#39](https://github.com/vela-tools/cassiopeia/issues/39))

#### 🐛 Bug Fixes

- write netcdf times in real calendars as gregorian dates ([#91](https://github.com/vela-tools/cassiopeia/issues/91))
- keep the source degrees of a coordinate that reprojection does not move ([#90](https://github.com/vela-tools/cassiopeia/issues/90))
- skip a geopackage table that cannot be read instead of stopping the run ([#89](https://github.com/vela-tools/cassiopeia/issues/89))
- name the surface a netcdf depth is measured below from its data ([#88](https://github.com/vela-tools/cassiopeia/issues/88))
- keep run variables out of the record ([#87](https://github.com/vela-tools/cassiopeia/issues/87))
- read no more of a declared input than its inspector touches ([#86](https://github.com/vela-tools/cassiopeia/issues/86))
- reconcile a broker echo whose urn namespace differs in case
- read any json-ld 1.1 local `@context` ([#50](https://github.com/vela-tools/cassiopeia/issues/50))
- give one scope per item when a scope template reads a list whole ([#80](https://github.com/vela-tools/cassiopeia/issues/80))
- refuse a scope template that reads a boolean ([#79](https://github.com/vela-tools/cassiopeia/issues/79))
- refuse urn:ngsi-ld:null as the scope of a written entity ([#78](https://github.com/vela-tools/cassiopeia/issues/78))
- describe ngsi-ld scope and name rules by unicode letters and numbers, not digits
- give the missing-field hint for a nested field the record lacks, named down to its first missing part ([#56](https://github.com/vela-tools/cassiopeia/issues/56))
- name a failing sub-attribute template by its path from the top-level attribute
- give the missing-field hint when a template prints a field the record lacks
- give no value for a list source when none of the fields it reads is present ([#53](https://github.com/vela-tools/cassiopeia/issues/53))
- leave blank items out of a list gathered from an array, so a split's empty pieces vanish ([#59](https://github.com/vela-tools/cassiopeia/issues/59))
- name a refused geometry by its attribute path and report each declaration apart ([#62](https://github.com/vela-tools/cassiopeia/issues/62))
- refuse instances declared below a top-level attribute when the mapping loads ([#63](https://github.com/vela-tools/cassiopeia/issues/63))
- offer a wizard container only the attribute types its locked object conversion loads as ([#64](https://github.com/vela-tools/cassiopeia/issues/64))
- warn when a boolean, integer or float value cannot be read
- warn when a geo property value spells no geometry
- warn when an object transformation gets a value that is no object
- link each merged relationship target once in first-seen order ([#45](https://github.com/vela-tools/cassiopeia/issues/45))
- warn when a vocab or language property value cannot be used ([#65](https://github.com/vela-tools/cassiopeia/issues/65))
- make non-finite floats unrepresentable in value
- keep language map and vocab members in concise and simplified output
- reject unknown keys in temporal output configuration
- add missing license to allowlist
- download http/2 sources whose gzip bodies carry empty data frames ([#41](https://github.com/vela-tools/cassiopeia/issues/41))
- read csv rows whose only extra or missing fields come from a trailing delimiter
- recognise bomless utf-16 csv files correctly
- fail the profile report when the csv dialect cannot be serialised
- count each renamed csv column in the run's warning total
- name csv sources in errors and warnings and harden dialect and encoding checks
- keep csv data rows with blanks or missing markers out of the header
- detect cr line endings when a quoted cell holds a line feed
- detect a csv header over a single data row
- report a csv's bom encoding over a stated one
- keep csv warnings about different files apart
- detect csv files with cr line endings, one column, or bom-less utf-16
- drop the padding around csv header names
- skip csv rows of another width with a warning
- report a csv's encoding from its byte order mark
- cap the csv renamed-columns headline and list every rename in verbose
- read backslash-escaped csv quotes, detected and stated
- keep csv columns whose header keys collide
- cut the csv dialect sample at a record, not a line
- detect csv encoding from the whole file and reject bytes it cannot decode
- skip csv title rows as wide as the table
- read a remote csv's encoding from its charset and domain
- skip title rows above a csv table as a record-counted preamble ([#37](https://github.com/vela-tools/cassiopeia/issues/37))
- report records discarded for a failing observedat template ([#55](https://github.com/vela-tools/cassiopeia/issues/55))
- type time values with valuetype and cap fractions at six digits ([#43](https://github.com/vela-tools/cassiopeia/issues/43), [#47](https://github.com/vela-tools/cassiopeia/issues/47))
- read rfc 9557 zoned timestamps in datetime ([#44](https://github.com/vela-tools/cassiopeia/issues/44))
- omit entity scope and expiresat from the simplified representation ([#39](https://github.com/vela-tools/cassiopeia/issues/39))
- merge entity expiresat per clause 4.5.5.3 and bound its warnings ([#39](https://github.com/vela-tools/cassiopeia/issues/39))
- emit expiresat as an ngsi-ld qualifier ([#39](https://github.com/vela-tools/cassiopeia/issues/39))

This list leaves out 35 internal changes. The [commit history](https://github.com/vela-tools/cassiopeia/compare/v1.1.1...v1.2.0) has them.

## [1.1.1](https://github.com/vela-tools/cassiopeia/compare/v1.1.0...v1.1.1) - 2026-10-28

### Changes

#### 🐛 Bug Fixes

- clear clippy warnings under rust 1.99.1

This list leaves out 10 internal changes. The [commit history](https://github.com/vela-tools/cassiopeia/compare/v1.1.0...v1.1.1) has them.

## [1.1.0](https://github.com/vela-tools/cassiopeia/compare/v1.0.3...v1.1.0) - 2026-10-02

### Changes

#### ⚠️ Breaking changes

- report every dropped geoproperty and honour its geometry policy at every level. a GeoProperty whose transformation does not produce a
  geometry (`string`, `integer`, `object`, ...) is now refused when the
  mapping loads; drop the transformation, since the default `geometry`
  already reads GeoJSON objects and GeoJSON text.
- convert a geoproperty without a transformation as a geometry. a `geometry` block on an attribute whose value is not
  converted to a geometry is now refused when the mapping loads, instead of
  being silently ignored.
- map a constant identity to one entity and warn when merged records disagree. a mapping whose identity has no template no longer gets
  numbered URNs (`Type-1`, `Type-2`, …); every record maps to the one entity
  the identity names, and records that disagree on a field the mapping reads
  raise a `resolver-records-merged` warning.
- move scope out of identity to the top level of a mapping. a mapping that declares `identity.scope` or an unknown
  top-level key no longer loads. Move `scope` out of `identity` to the
  top level of the mapping and remove any other unknown top-level key.

#### 🚀 Features

- drop only the attribute when its template fails
- keep the type of a single template expression
- temporal properties in kml

#### 🐛 Bug Fixes

- keep the winding of a geometry its geometry policy already normalised
- keep the structure of list and json properties declared without a transformation
- read numeric unix epochs and report unreadable non-text timestamps
- give every template failure a located, actionable message
- route every non-plain template through tera
- resolve a composite template with a missing field to nothing
- reject a mapping whose template does not compile
- treat separator-only identifiers as no target
- carry relationship instance grouping and drop unmintable list tokens
- render arrays and objects as compact text
- array/object transformations stop treating blanks and text as values
- do not emit relationships to null synthetic entities
- union scopes per entity and drop scopes with missing fields

This list leaves out 6 internal changes. The [commit history](https://github.com/vela-tools/cassiopeia/compare/v1.0.3...v1.1.0) has them.

## [1.0.3](https://github.com/vela-tools/cassiopeia/compare/v1.0.2...v1.0.3) - 2026-09-17

### Changes

#### 🐛 Bug Fixes

- eliminate a bug in csv header detection

This list leaves out 3 internal changes. The [commit history](https://github.com/vela-tools/cassiopeia/compare/v1.0.2...v1.0.3) has them.

## [1.0.2](https://github.com/vela-tools/cassiopeia/compare/v1.0.1...v1.0.2) - 2026-09-09

### Changes

This list leaves out 3 internal changes. The [commit history](https://github.com/vela-tools/cassiopeia/compare/v1.0.1...v1.0.2) has them.

## [1.0.1](https://github.com/vela-tools/cassiopeia/compare/v1.0.0...v1.0.1) - 2026-09-08

### Changes

This list leaves out 24 internal changes. The [commit history](https://github.com/vela-tools/cassiopeia/compare/v1.0.0...v1.0.1) has them.

## [1.0.0](https://github.com/vela-tools/cassiopeia/releases/tag/v1.0.0) - 2026-09-07

Initial release.

<!-- generated by git-cliff -->

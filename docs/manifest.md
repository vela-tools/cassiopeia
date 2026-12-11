# Manifests

A manifest turns a command-line run into a reusable description. A mapping answers what one record becomes; a manifest answers which sources to read, which mapping shapes each source, where the entities go, and whether the run repeats. Anything beyond a one-off `cassiopeia map` invocation is easier to maintain in a manifest. The [command-line guide](running.md) covers the inline form and names the corresponding manifest field for each flag.

Run one with `--manifest`:

~~~bash
cassiopeia map --manifest manifest.json5
~~~

Manifests are JSON5 documents, so comments, trailing commas, and unquoted keys are allowed. The `.json5` extension is conventional. Field names use camelCase. The top level, `output`, `output.validation`, and `output.temporal` reject unknown keys, so a misspelled field produces an error instead of being silently ignored.

## Top-level structure

~~~json5
{
    version: "v1",
    inputs: [
        {
            source: "stations.csv",
            mapping: "station.json5",
            format: "csv",
        },
    ],
    output: {
        target: "file",
        directory: "out",
    },
}
~~~

| Field | Required | Value |
| --- | --- | --- |
| `version` | Yes | The manifest schema version. The only accepted value is `"v1"`. |
| `inputs` | Yes | A non-empty array of inputs. See [Inputs](#inputs). |
| `output` | No | Where and how entities are written. Application defaults apply when omitted. See [Output](#output). |
| `onFailure` | No | How the run reacts to a failed cycle and what it exits with: `abort` (the default) stops and exits non-zero, `continue` runs the rest and exits non-zero, `ignore` runs the rest and exits zero. Governs one-shot and scheduled runs alike. See [Handle failures](running.md#handle-failures). |
| `schedule` | No | Repeat the run on a schedule instead of running once. See [Schedule](#schedule). |
| `memoryProfile` | No | `default` (the default) or `low-memory`, which trades throughput for a smaller footprint. |
| `vars` | No | Variables every mapping in the run reads as `{{ vars.NAME }}`. See [Run variables](#run-variables). |

### Relative paths

A relative path in a manifest is resolved against the directory the manifest file is in, not the directory Cassiopeia is started from. This covers each input's `source`, `mapping`, `mappings`, and `context`, and the output's `directory`, `context`, `validation.schema`, and `validation.report`. A manifest therefore runs the same from any working directory, so `cassiopeia map --manifest run/run.json5` reads `run/stations.csv` for a `source: "stations.csv"`. A per-input `schema` is the one exception: it is resolved next to the input's mapping. Absolute paths and URLs are used as written. Paths given on the command line, including `--manifest` itself, are resolved against the working directory.

> [!WARNING]
> Migrating from v1.1.1: relative paths in a manifest used to be resolved against the working directory, except a per-input `schema`. A manifest that was always run from its own directory behaves the same. A manifest run from another directory now reads its files from the manifest's directory instead, so rewrite each of its relative paths to be relative to the manifest file, or make it absolute.

## Inputs

`inputs` is an array of one or more entries, each pairing a source with the mapping that shapes it. Cassiopeia processes multiple inputs independently, then merges their entities at the resolver. One manifest can therefore produce several entity types from the same source or from different sources.

~~~json5
inputs: [
    {
        source: "airports.dat",
        mapping: "airport.json5",
        format: "csv",
    },
    {
        source: "airlines.dat",
        mapping: "airline.json5",
        format: "csv",
    },
],
~~~

| Field | Required | Value |
| --- | --- | --- |
| `source` | Yes | A local file path or an `http`/`https` URL. A `file:` URL is read as a local path. An `ngsi-v2` input's `source` is a broker's API root, or the path of a snapshot file. |
| `mapping` | One of two | The path to a single mapping file. |
| `mappings` | One of two | A list of per-collection mappings, for a source split into named collections. |
| `format` | No | The source format. Detected from the content when omitted. |
| `dialect` | No | What a CSV source looks like, for an input whose `format` is `csv`. See [CSV dialect](#csv-dialect). |
| `context` | No | A per-input `@context` override that wins over the output-level `context` for this input's entities. |
| `schema` | No | A per-input custom validation schema. Use a local path or an `http(s)` URL. It wins over the output-level `output.validation.schema` for the types this input produces. |
| `headers` | No | Extra HTTP headers sent on every request that fetches a remote `source`, such as an API key. See [Per-input headers](#per-input-headers). |
| `maxBodySize` | No | The most bytes one response body read for a remote `source` may hold, such as `"8GiB"`. The default is `4GiB`. See [Response size](#response-size). |
| `vars` | No | Variables for this input's records alone, winning over a top-level variable of the same name. See [Run variables](#run-variables). |
| `sensorthings` | No | How a SensorThings API server is read, for a remote input whose `format` is `sensorthings`. See [SensorThings settings](#sensorthings-settings). |
| `ngsiV2` | No | How an NGSI-v2 broker is read, for a remote input whose `format` is `ngsi-v2`. See [NGSI-v2 settings](#ngsi-v2-settings). |

### One mapping or many

Each input must have exactly one of `mapping` or `mappings`. Use `mapping` for the common case of one source producing one entity type. Use `mappings` when the source divides into named collections that need different mappings, such as the folders of a KML document, the layers of a Shapefile, the tables of a GeoPackage, the nested arrays of a JSON document, or the entity types of an NGSI-v2 snapshot. Only the collection-capable formats, `kml`, `kmz`, `shapefile`, `geopackage`, `json`, and `ngsi-v2`, accept `mappings`. A JSON input with `mappings` reads its nested arrays of objects as collections instead of applying the top-level record rules; see [nested collections](source-formats.md#nested-collections). A GeoPackage input with `mappings` reads only the tables it names; see [multiple tables](source-formats.md#multiple-tables). An NGSI-v2 input with `mappings` names each entity type, verbatim, as a collection; see [NGSI-v2 records](source-formats.md#ngsi-v2-records). A read of a broker with `mappings` asks only for those types, unless its `types` setting names others; see [Reading a broker](source-formats.md#reading-a-broker).

A `mappings` list contains objects that bind collection names to mappings. Cassiopeia matches each collection name verbatim and leaves any collection that is not listed unmapped:

~~~json5
{
    source: "nyc-cycling.kml",
    format: "kml",
    mappings: [
        {
            collection: "Citi Bike Stations",
            mapping: "station.json5",
        },
        {
            collection: "Where to Get Bikes",
            mapping: "rental.json5",
        },
    ],
},
~~~

For the formats that read every collection, Cassiopeia warns about a collection the list does not name under `expander-collection-unmatched`, for the folders of a KML or KMZ document, the layers of a Shapefile, and the entity types of an NGSI-v2 snapshot or of a broker read with `types` or with a collection that is no type it can select: one warning per such collection names it, however many records it holds, and the run summary's `Reasons` block counts every record left unmapped. A JSON input reads only the nested arrays the list names, and a GeoPackage input only the tables it names, so an unlisted collection of either is never read and gives no warning. See [Mapping problems](running.md#mapping-problems).

### Formats

The `format` field accepts one of the following values. When omitted, it defaults to `auto`, which detects the format from the source content.

| Value | Format |
| --- | --- |
| `auto` | Detect from the content. The default. |
| `csv` | Comma-separated values. |
| `json` | JSON. |
| `geojson` | GeoJSON. Also spelled `geo-json`. |
| `kml`, `kmz` | KML, and zipped KML. |
| `xml` | Generic XML. |
| `grib` | GRIB gridded binary. |
| `shapefile` | ESRI Shapefile, plain or zipped. |
| `geopackage` | OGC GeoPackage. Also spelled `geo-package`. |
| `netcdf` | NetCDF, classic or NetCDF-4. Also spelled `net-cdf`. |
| `sensorthings` | OGC SensorThings API: a server's service root, or a snapshot file. Also spelled `sensor-things`. See [SensorThings settings](#sensorthings-settings). |
| `ngsi-v2` | An NGSI-v2 context broker: its API root, or a snapshot file of the entities one read of it collected, saved as JSON Lines. See [NGSI-v2 settings](#ngsi-v2-settings) and [NGSI-v2](source-formats.md#ngsi-v2). |

The [source-format guide](source-formats.md) describes the records each format produces.

### CSV dialect

`dialect` states what a CSV source looks like, for a file whose dialect detection gets wrong or cannot see at all. Only an input that declares `format: "csv"` accepts it.

~~~json5
{
    source: "https://www.wien.gv.at/ma22-lgb/umweltgut/lumesakt-v2.csv",
    format: "csv",
    mapping: "air-quality.json5",
    dialect: {
        delimiter: ";",
        encoding: "latin1",
        skipRows: 1,
        headerRows: 3,
        decimalSeparator: ",",
        nullValues: ["NE", "---"],
        timezone: "Europe/Vienna",
    },
},
~~~

Every member is optional. A member you state wins, and Cassiopeia still detects the ones you leave out. When `delimiter`, `quote`, `skipRows`, `headerRows` (or `header: false`), `terminator`, and `encoding` are all stated, Cassiopeia detects nothing, so the run no longer depends on detection. An `escape` left out of such a dialect is `"double"`, the RFC 4180 default.

| Member | Value |
| --- | --- |
| `delimiter` | The one character that separates fields, such as `","`, `";"`, or `"\t"`. |
| `quote` | The one character that encloses a field, or `"none"` to turn quoting off. It must differ from the delimiter. |
| `escape` | How a quote inside a quoted field is written: `"double"` for a doubled quote (`""`), as RFC 4180 has it, or the one character written in front of it, such as `"\\"` for `\"`. Under an escape character, a doubled quote is still read as one quote, and the character after the escape is always taken literally, so `\\` reads as `\` and `\n` as `n`. |
| `skipRows` | The number of rows above the header to skip. Rows are counted as CSV records, so a quoted title that spans two lines is one row. A blank line is not a record and is never counted, so a title, a blank line, and the header below them is `skipRows: 1`; `skipRows: 2` would skip the header too. |
| `header` | `false` for a file without a header, whose columns are then read by position. `true` states that the file has a header and leaves its row count to detection. |
| `headerRows` | The number of rows the header spans. Each column's non-blank header cells are joined with a space, so `NO2` over `HMW` over `µg/m³` becomes the field `NO2 HMW µg/m³`. A lower header row of another width is joined over the columns it reaches. |
| `terminator` | `"lf"`, `"crlf"`, or `"cr"` (a lone carriage return, as classic Mac OS ends lines). |
| `encoding` | A label from the WHATWG Encoding Standard, such as `"utf-8"`, `"windows-1252"`, or `"iso-8859-2"`. The standard reads `"latin1"` as `windows-1252`. A label the standard maps to its `replacement` encoding, such as `"iso-2022-kr"` or `"hz-gb-2312"`, is rejected, since that encoding decodes any file to a single replacement character. A byte order mark at the start of the file wins over it. |
| `decimalSeparator` | `"."`, the default, or `","`, which reads `12,45` as the number 12.45. Under `","`, a value with a full stop, such as the date `25.10.2026`, stays a string. |
| `nullValues` | Values read as missing, such as `["NE", "---"]`, besides an empty field and `\N`. |
| `timezone` | The IANA time zone, such as `"Europe/Vienna"`, that every time the file writes without an offset or zone of its own is in. Every reader of a time reads it there: a `valueType` of `DateTime` or `Time`, an `observedAt` or `expiresAt`, and a [time filter](templates.md#time-filters) that states no `timezone` of its own. A local time is resolved through the zone's rules, summer time included, and a date and time with a `T` and no zone, such as `2026-11-06T22:30`, which is unreadable without a zone, reads in it. A time with its own offset or zone keeps it, and a `Date` is the day the time is written on. A name the IANA Time Zone Database lacks is rejected. |

> [!NOTE]
> A stated `encoding` wins over a `charset` the server declares, over the source's domain, and over detection, with one exception: a byte order mark. A file that starts with a UTF-8, UTF-16LE, or UTF-16BE byte order mark is always read in the encoding the mark names, and the run reports that encoding, even when `encoding` states another. Every decoder of the WHATWG encodings reads a marked file this way, so a stated encoding cannot change how its bytes are decoded. Cassiopeia does not warn when the two disagree.

Cassiopeia rejects `header: false` together with a `headerRows` above 0, and `header: true` together with `headerRows: 0`. It also rejects a `delimiter` equal to the `quote` or to the `escape`, since the character could not both split fields and quote or escape them. A stated `delimiter` is never paired with a detected quote or escape of the same character either. It rejects an `escape` together with `quote: "none"`, since no field is quoted, and an `escape` character equal to the quote, since a quote escaped by itself is a doubled quote, stated as `"double"`. Detection never sets `decimalSeparator`, `nullValues`, or `timezone`, because nothing in a file tells a decimal comma, a missing-value token, or the zone of a local time apart from text.

`cassiopeia profile` prints the detected dialect in these member names and in manifest syntax, so a member it got wrong can be copied into `dialect` and corrected there. The [source-format guide](source-formats.md#csv) describes how each member is detected.

### Per-input context

`context` sets how this input's entities obtain their `@context`. Cassiopeia reads the value as a plain string: `none` attaches no context, `default` resolves it from the local Smart Data Models catalog, an `http`/`https` URL is used directly, and any other value is treated as a path to a local `.jsonld` file (see [local context files](output.md#local-context-files) for what it must hold). A per-input `context` overrides the output-level `context` for entities from that input.

### Per-input schema

`schema` names a custom validation schema for the types this input produces, using the same value rules as `context`. Its value can be a local file path or an `http(s)` URL. A per-input `schema` overrides the run-wide `output.validation.schema` for that input's types, and both override the Smart Data Models convention. Like `context`, the schema is never declared in the mapping document. A relative path is resolved next to the input's mapping. The [validation guide](validation.md#custom-schemas) describes the precedence in full.

### Per-input headers

`headers` adds HTTP headers to the request that fetches a remote `source`. Use it for an API key, a client identifier, or any other header an open data API needs before it answers. It has the same shape and handling as a broker output's [`headers`](output.md#send-to-a-context-broker):

~~~json5
inputs: [
    {
        source: "https://api.example/records",
        format: "json",
        mapping: "record.json5",
        headers: {
            Authorization: "Apikey replace-me",
            "X-Client-Name": "replace-me",
        },
    },
],
~~~

Cassiopeia sends every configured header on every request for that input, in every cycle of a scheduled run. The headers never go to the broker the run writes to, to another input, or to a server a remote `context` or `schema` is fetched from. A redirect carries them only within the source's own origin, or from `http` to `https` on the same host, and an input with `headers` whose source redirects to another server fails rather than send them there (see [Redirects](#redirects)). Header values are treated as secrets and are not included in debug output. Keep them out of files that will be committed or shared by reading them from the environment, as [Environment variables](#environment-variables) describes. A local `source`, including a `file:` URL, is read without any request, so an input that pairs one with `headers` is refused. On the command line, `--input-header` sets the same headers for the `-i` input.

An `ngsi-v2` input that reads a broker refuses `Fiware-Service` and `Fiware-ServicePath` in its `headers`, in any case. The tenant and the service paths are its `tenant` and `servicePaths` [NGSI-v2 settings](#ngsi-v2-settings), which the read sends with every request, so the snapshot and every record name them too.

### Retried requests

A remote `source` that answers `429 Too Many Requests` or a `5xx` is asked again with backoff, the same way the broker writer retries the broker: up to three attempts in all, 1s and then 2s apart. When the answer carries a `Retry-After` header (RFC 9110 section 10.2.3), in seconds or as a date, the next attempt waits at least that long, even past the backoff. A request that gets no answer, such as one whose connection is refused or reset, or a `200` whose body is cut short, is asked again in the same way. Only when the attempts are spent does the input fail, with the source's last answer or transport failure, and with it the cycle under [`onFailure`](#top-level-structure). A `Retry-After` that asks for more than 60 seconds is not waited out: the source is not asked again, and the input fails at once with that answer, so one answer cannot hold up a run. Any other `4xx` fails the input at once, since it points at a wrong URL, a missing key, or a refused request that asking again cannot change. A `200` whose body is larger than the input may read fails at once too, since asking again meets the same body ([Response size](#response-size)). A remote `schema`, every request to a SensorThings server, and every request to an NGSI-v2 broker, the request for the registrations of a broker older than Orion 3.1.0 included ([Brokers older than Orion 3.1.0](source-formats.md#brokers-older-than-orion-310)), are fetched under the same rule. Stopping the run with Ctrl+C, SIGTERM or SIGHUP ends a wait at once. A stop is not a failure, so the input does not fail and the cycle is reported as stopped (see [Stop a run](running.md#stop-a-run)).

### Response size

Every response read for a remote `source` has a maximum size for its body: by default 4 GiB, `4GiB`, which is 4294967296 bytes. The maximum is per response. Each request of a read has its own, so the bodies of a SensorThings or NGSI-v2 read's several requests are not added together. A body of exactly the maximum is read, and a body of one byte more is refused. `maxBodySize` changes the maximum for one input:

~~~json5
inputs: [
    {
        source: "https://data.example/archive/era5-2025.nc",
        format: "netcdf",
        mapping: "era5.json5",
        maxBodySize: "8GiB",
    },
],
~~~

A size is a whole number above zero followed by a unit, with no space between them: `B`, `KiB`, `MiB`, `GiB` or `TiB`, each 1024 times the one before, such as `"512MiB"` or `"8GiB"`. It is text, so a number such as `1024` is refused, and so is `null`, a size of zero, a size with no unit, a size with a fraction such as `"1.5GiB"`, and a unit that is none of the five, such as `"10MB"`. The error names the input and the form a size takes. `maxBodySize` sets the maximum for every response read for the input's `source`: the file the source names, or every request of a SensorThings or NGSI-v2 read. It does not set the maximum for the input's remote `schema`, which is read under the default, just as the input's `headers` are not sent to the server a schema comes from. A local `source`, including a `file:` URL, is read without any request, so an input that pairs one with `maxBodySize` is refused. A one-shot run of a single `-i` source reads under the default; a manifest sets another.

**How a body is counted.** When the answer declares a `Content-Length` (RFC 9110 section 8.6) above the maximum, the request fails at once, before any byte of the body is read. When it declares none, because its body is chunked (RFC 9112 section 7.1) or ends where the connection closes, the bytes are counted as they arrive, and the read stops at the first byte past the maximum, so a body that never ends is not waited on. The bytes counted are the body's content as the server sent it: after the framing of the transfer is removed, so the sizes of chunks are not counted, and before any content coding (RFC 9110 section 8.4) is undone. Cassiopeia asks for no compressed encoding and undoes none, so a body the server compresses anyway is counted, and stored, at its compressed size, which is also what its `Content-Length` declares. A body shorter than its `Content-Length` is cut short and asked for again, as [Retried requests](#retried-requests) describes, and each attempt is counted from zero.

**Where a body is kept.** The file a `source` names is written to a file in the temporary folder as it arrives, and so is a remote `schema`, so a body near the maximum needs that much room on disk, not in memory ([Choose the source](running.md#choose-the-source)). Each attempt writes a file of its own and removes it when it fails, so a body cut short and asked for again is written from its start, and a download that fails leaves nothing behind. A file that cannot be written, as when the temporary folder is full, fails the download at once, naming its URL, and is not asked for again; for a `source`, the input fails with `ingest-source-unavailable`. The pages of a SensorThings or NGSI-v2 read, and its other requests, are held in memory, since each is read whole.

**When a body passes the maximum.** The read stops and the connection is closed, so no more of the body is read. The input fails with the code `collect-body-too-large`, and nothing of the body reaches the next stage. The body is not asked for again, since asking again meets the same body. The error names the source, masked as every error masks it, the maximum as it is written, and what Cassiopeia saw, and its second line says that `maxBodySize` raises the maximum:

~~~text
× 'https://data.example/archive.nc' is larger than the 4GiB an input may read: it declares a Content-Length of 5368709120 bytes
  ╰─ An input's `maxBodySize` raises the maximum for every response read for its `source`, as in `maxBodySize: "8GiB"`
~~~

A body that declared no length ends its first line with `it went on past 4294967296 bytes` instead. The other inputs of the cycle are read as they are when any input fails, and the cycle fails with the error of the first failed input the manifest lists, as [Handle failures](running.md#handle-failures) describes. `onFailure` decides what the run does next, and a scheduled run asks the source again in its next cycle. A non-success answer's body is read only as far as its first 2 KiB, or the maximum when that is less, which the error keeps; the read stops there, however much more the server has to send. The input fails with the status the server answered, never with `collect-body-too-large`, since the status is what needs fixing, and a `429` or `5xx` is asked again as any other, whatever the length of its body.

### Redirects

A remote `source` that redirects is followed for up to ten redirects. A redirect within the source's own origin, the same scheme, host and port, or from `http` to `https` on the same host, carries the input's `headers`. A redirect to another server is followed only by a request that carries no headers, and then without any, never from `https` to `http`, and only to a public address, so a source cannot point the run at a loopback, private or link-local address, such as a cloud metadata service, in the network it runs in. A host name is checked against every address it resolves to, and a request to another server connects directly rather than through a proxy, since a proxy would resolve the name itself. Any other redirect, and an eleventh, fails the input at once, naming where it led, since asking again cannot change it: to read from there, make that URL the `source`. A remote `schema`, every request to a SensorThings server, and every request to an NGSI-v2 broker are redirected under the same rule.

### SensorThings settings

A remote input with `format: "sensorthings"` reads an OGC SensorThings API server. Its `source` is the server's service root, such as `https://api-samenmeten.rivm.nl/v1.0`, and its optional `sensorthings` block selects the data streams, Datastreams and MultiDatastreams, and limits the read:

~~~json5
inputs: [
    {
        source: "https://api-samenmeten.rivm.nl/v1.0",
        format: "sensorthings",
        mapping: "air-quality-observed.json5",
        sensorthings: {
            datastreams: "startswith(name,'ILM_I67-') or startswith(name,'ILM_I68-')",
            read: "latest",
            pageSize: 10,
            limits: { pages: 1000, observations: 500000 },
            delay: "200ms",
        },
    },
],
~~~

| Field | Value |
| --- | --- |
| `datastreams` | An OData `$filter` expression over Datastreams that selects the Datastreams read, such as `ObservedProperty/name eq 'pm10'` or `endswith(name,'-pm10')`. It is sent to the server as written, and must be one line with text on it. When omitted, every Datastream is read. It selects no MultiDatastream. |
| `multiDatastreams` | The MultiDatastreams read, for a server with the MultiDatastream extension: `false` for none, the default; `true` for every one; or an OData `$filter` expression over MultiDatastreams, such as `startswith(name,'ws-')`, sent and checked as `datastreams` is. A MultiDatastream has `ObservedProperties` where a Datastream has an `ObservedProperty`, so each has a filter of its own. Below. |
| `read` | `"latest"`, the default: the newest reading of every selected data stream. Or `{ range: { ... } }`: every reading of a time range. Or `{ incremental: { ... } }`: every reading gained since the last successful cycle. Both are below. |
| `pageSize` | The `$top` of every request, 1 to 10000. The default is 1000. A server may serve fewer items a page. |
| `limits.pages` | The most pages one request is followed for, at least 1. The default is 1000. A latest read sends one request for each kind of data stream it reads, and with `things` one for the Things; a range or incremental read sends one for each kind's discovery and one for each data stream, and with `historicalLocations: true` one for each Thing. |
| `limits.observations` | The most Observations one cycle writes, at least 1, of Datastreams and MultiDatastreams together. The default is 500000. A range or incremental read stops reading Observations when it has written this many. HistoricalLocations are not counted, and are read after it stops. A latest read collects at most one Observation per data stream, so `limits.pages` alone bounds it. |
| `delay` | A wait between consecutive requests, counted from the answer to the one before, such as `"200ms"`, at most `"60s"`. The default is none. |
| `featuresOfInterest` | `true` to read every Observation with its FeatureOfInterest, the place the reading was taken at. The default is `false`. Below. |
| `historicalLocations` | `true` to read, in a range or incremental read, the HistoricalLocations of every Thing a listed data stream belongs to: the places the Thing was known at, and when. The default is `false`. A latest read refuses it. Below. |
| `things` | The Things a latest read lists by themselves, besides the Things of the data streams it reads, which finds a Thing that has no data stream: `false` for none, the default; `true` for every one; or an OData `$filter` expression over Things, such as `startswith(name,'ILM_')`, sent and checked as `datastreams` is. A range or incremental read refuses it. Below. |

A range read takes one of two forms:

~~~json5
read: { range: { last: "24h" } },
read: { range: { from: "2026-11-01T00:00:00Z", to: "2026-11-02T00:00:00Z" } },
~~~

| Field | Value |
| --- | --- |
| `range.last` | The span before the cycle start that is read, such as `"24h"` or `"7days"`, longer than zero. |
| `range.from` | The first instant read, an RFC 3339 date and time with a UTC offset, such as `2026-11-01T00:00:00Z`. |
| `range.to` | The first instant past the range, in the same form. Allowed only beside `from`. Without it, the range ends at the cycle start. |

A range states `last` or `from`, never both. [Reading a time range](source-formats.md#reading-a-time-range) describes the bounds, the requests, and what each cycle sends.

An incremental read names the cursor that keeps how far it has read each data stream:

~~~json5
read: { incremental: { cursor: "rivm-air" } },
read: { incremental: { cursor: "rivm-air", initial: "2026-11-01T00:00:00Z", lookback: "2h" } },
~~~

| Field | Value |
| --- | --- |
| `incremental.cursor` | The cursor's name: 1 to 64 characters of `a-z`, `0-9` and `-`, neither starting nor ending with `-`. It names the cursor's store, `<cursor>.redb` in the cursors folder. |
| `incremental.initial` | Where a data stream the cursor holds no position for starts: an RFC 3339 date and time with a UTC offset, or a span before the cycle start, such as `"7d"`, longer than zero. Any text that is no RFC 3339 instant is read as a span. The default is `"24h"`. |
| `incremental.lookback` | How far behind its high-water mark each data stream is read again, to find readings a server uploads late, such as `"1h"`. At most `"7d"`. The default is `"1h"`. |

[Reading new readings](source-formats.md#reading-new-readings) describes the positions a cursor keeps, when they move, and what each destination receives.

`featuresOfInterest: true` reads each reading with the place it was taken at, for a Thing that moves, such as a sensor on a bus:

~~~json5
sensorthings: {
    datastreams: "startswith(name,'bus-')",
    read: { range: { last: "24h" } },
    featuresOfInterest: true,
},
~~~

A range or incremental read then expands each Observation's FeatureOfInterest in each data stream's Observations request, selecting the members a reading reads from a version 1.1 server (see [Features of interest](source-formats.md#features-of-interest)), and a latest read adds `;$expand=FeatureOfInterest` inside the newest Observation's expansion. Each reading carries a `featureOfInterest` with the FeatureOfInterest's `id`, `name`, `description` and `properties`, and the GeoJSON geometry of its `feature`. A FeatureOfInterest that is not GeoJSON gives no `feature`, and one `ingest-features-of-interest-unreadable` warning per source names the first one and counts the readings. A mapping places each reading where it was taken, and series output then writes one `location` instance per reading:

~~~json5
location: {
    type: "GeoProperty",
    value: "{{ readings.pm10.featureOfInterest.feature }}",
    observedAt: "{{ readings.pm10.time }}",
},
~~~

[Features of interest](source-formats.md#features-of-interest) gives the requests, the member, and the servers that ignore the latest read's expansion.

`multiDatastreams` reads the MultiDatastreams of a server with the MultiDatastream extension, each of which groups properties measured together, such as the wind speed and wind direction of a weather station:

~~~json5
sensorthings: {
    datastreams: "startswith(name,'ws-')",
    multiDatastreams: "startswith(name,'ws-')",
    read: { range: { last: "24h" } },
},
~~~

A read then sends the requests it sends for Datastreams to the MultiDatastreams collection as well, and each value of a MultiDatastream Observation becomes a reading of its own, keyed by the name of the ObservedProperty at its position. A server without the extension answers the MultiDatastreams requests with an error, and the input fails. A run whose input reads no MultiDatastreams checks once whether its server holds any, and one `collect-multi-datastreams-unread` warning names a server that does. [MultiDatastreams](source-formats.md#multidatastreams) gives the requests, the readings, and their keys.

`historicalLocations: true` reads where each Thing has been, for a Thing that moves, such as a bus:

~~~json5
sensorthings: {
    datastreams: "startswith(name,'bus-')",
    read: { range: { last: "24h" } },
    historicalLocations: true,
},
~~~

A range or incremental read then requests, after the Observations, the HistoricalLocations of each Thing a listed data stream belongs to, by ascending Thing id, each with its Locations, within the read's bounds. Each HistoricalLocation gives a record with the Thing's members and a `historicalLocation`: its `id`, its `time`, and the geometry of its GeoJSON Location with the lowest id as `location`. An incremental read keeps a position for each Thing beside those of its data streams. A HistoricalLocation whose `time` names no instant, or that has no GeoJSON Location, gives no record, and one `ingest-historical-locations-unreadable` warning per source names the first one. A latest read reads none, because its record's `location` already is the Thing's last known place, so `historicalLocations: true` with `read: "latest"`, or without `read`, is refused. [Historical locations](source-formats.md#historical-locations) gives the requests, the records, and a mapping that writes a Thing's track.

`things` lists the Things that have no data stream, such as a station whose sensors are not connected yet, for a mapping that keeps an inventory of a server's stations:

~~~json5
sensorthings: {
    datastreams: "startswith(name,'ILM_')",
    things: "startswith(name,'ILM_')",
},
~~~

A latest read then lists the Things after its data streams, each with its Locations, and each Thing that no data stream names gives a record with `server`, `thing`, `location` and `locations`, without `readings`, after the others. A Thing a data stream names gives one record, as without `things`. A range or incremental read lists no Thing, because it gives one record per Observation and a Thing without data streams has none, so `things: true` or an expression with a range or incremental read is refused. [Things without data streams](source-formats.md#things-without-data-streams) gives the request, the snapshot line, the records, and an inventory mapping.

Without a `sensorthings` block, a remote SensorThings input reads every Datastream and no MultiDatastream with the defaults. An unknown key in the block is refused. Credentials for a server go in [`headers`](#per-input-headers). [Reading a server](source-formats.md#reading-a-server) describes the requests, the paging, and how servers differ.

These are refused when the manifest loads:

- a `sensorthings` block on an input whose `format` is not `sensorthings`;
- a `sensorthings` block on a local snapshot, which is read as it was collected;
- a remote `source` with `format: "sensorthings"` that is no service root: one without a version as its last path segment, with a version other than `v1.0` or `v1.1`, with a user name or password, a query, or a fragment, or with a scheme other than `http` or `https`;
- a service root that reads an environment variable (`${NAME}`), so that no URL a read requests, logs, or writes carries a secret;
- a `range` without `last` or `from`, with both, with `to` beside `last` or alone, with a `last` of zero, or with a `from` that is not before its `to`;
- an `incremental` read without a `cursor`, with a cursor name outside its characters or length, with an unknown key, with an `initial` that is neither an RFC 3339 instant nor a span, or a span of zero, or with a `lookback` longer than `"7d"`;
- a `featuresOfInterest` or a `historicalLocations` other than `true` or `false`;
- `historicalLocations: true` on a latest read, which reads no HistoricalLocations. The error names the setting;
- `things: true` or an expression on a range or incremental read, which lists no Thing. The error names the setting and the read;
- a `datastreams` that is blank or holds a line break or another control character, and a `multiDatastreams` or a `things` that is not `true`, `false`, or such an expression. The error names the setting;
- two inputs whose incremental reads name the same cursor, because each would move the positions the other resumes from. The error names the cursor.

A SensorThings range or incremental read without `output.temporal.representation: "series"` is refused when the run is built, before any request. It gives one record per Observation, and current-state output keeps one record per entity, so it would keep one reading of each Thing. A scheduled `read: "latest"` into a broker with `operation: "temporal"` is refused when the run is built, and so is a scheduled current read of an NGSI-v2 broker ([NGSI-v2 settings](#ngsi-v2-settings)); an incremental read of a broker is allowed, since it sends only what changed. Every cycle would send everything it reads again, the newest reading of every data stream or every entity, and the temporal API would store each unchanged value once more. The error names the read, `latest` or `current`. A one-shot read of either into the temporal API is allowed, and so is a scheduled one into a broker with `operation: "upsert"`.

### NGSI-v2 settings

A remote input with `format: "ngsi-v2"` reads an NGSI-v2 context broker. Its `source` is the broker's API root, such as `https://orion.example.org/v2`, and its optional `ngsiV2` block names the tenant and the service paths it reads, the entities it selects in them, the size of a page, how far one cycle reads, the wait between two requests, and whether each cycle reads every selected entity or only those that changed:

~~~json5
inputs: [
    {
        source: "https://orion.example.org/v2",
        format: "ngsi-v2",
        headers: { "X-Auth-Token": "${ORION_TOKEN}" },
        mappings: [
            { collection: "AirQualityObserved", mapping: "air-quality-observed.json5" },
            { collection: "Device", mapping: "device.json5" },
        ],
        ngsiV2: {
            tenant: "smartcity",
            servicePaths: ["/Madrid/#"],
            idPattern: "^Madrid-.*",
            pageSize: 500,
            limits: { pages: 1000, entities: 500000 },
            delay: "200ms",
            read: { incremental: { cursor: "madrid-air", initial: "24h" } },
        },
    },
],
~~~

| Member | Value | Default |
| --- | --- | --- |
| `tenant` | The tenant to read, sent as `Fiware-Service`: 1 to 50 lowercase letters, digits and underscores. The broker reads a tenant in lower case. | None: the broker's default tenant. |
| `servicePaths` | One to ten service paths without repeats, sent as `Fiware-ServicePath` joined by commas. Each is `/`, or one to ten levels of 1 to 50 letters, digits and underscores, and may end in `/#` to include every path below it. A final `#` counts as one of the ten levels. | None: every path. |
| `types` | The entity types to read: a non-empty list without repeats. Each is 1 to 256 characters the broker admits in an identifier, and holds no comma. | With `mappings`, the collections they name. With `mapping`, every type. |
| `idPattern` | A regular expression an entity's id must match. A non-blank text without control characters, passed to the broker as written. | None. |
| `q` | A Simple Query Language expression an entity must satisfy. A non-blank text without control characters that does not end in `;`, passed to the broker as written. | None. |
| `pageSize` | The `limit` of every request, 1 to 1000. | 1000, the broker's maximum |
| `limits.pages` | The most pages one read reads: 1 or more. A page is a request answered with entities; a page whose every entity an incremental read dropped as seen does not count. | 1000 |
| `limits.entities` | The most entities one cycle collects: 1 or more. | 500000 |
| `delay` | A wait between two consecutive requests of a read, counted from the answer to the one before, such as `"200ms"`, at most `"60s"`. Nothing waits before the first. | None. |
| `read` | `"current"`, every selected entity in every cycle, or `{ incremental: { … } }`, the entities modified since the last successful cycle, resumed from a cursor. | `"current"` |

Every member is optional, and an unknown member refuses the manifest. The tenant and the service paths are settings rather than `headers`, because the snapshot's header names them and every record carries the tenant. The input's tenant is not the output's: `output.tenant` names the tenant written to. `types` beside `mappings` is allowed and wins: it is what the read asks for, and the entries route what comes back. Without `types`, a collection that holds a comma, is longer than 256 characters, or holds a character the broker refuses in an identifier turns the type filter off, and every type is read. An input without the block reads with the defaults. A local `source` is a snapshot, which is read as it was collected, so it takes no `ngsiV2` block. A limit that is reached stops the read, and the cycle goes on with what it collected, with one `collect-limit-reached` warning. [Reading a broker](source-formats.md#reading-a-broker) gives the requests, the paging, the limits and the failures, and [What a read sees](source-formats.md#what-a-read-sees) what a read of a changing broker guarantees.

An incremental read names its cursor and where it starts:

| Member of `incremental` | Value | Default |
| --- | --- | --- |
| `cursor` | The name of the cursor that keeps the read's position: 1 to 64 characters of `a-z`, `0-9` and `-`, not starting or ending with `-`. Required. | |
| `initial` | Where a cursor without a position starts: an RFC 3339 instant, or a span longer than zero before the start of the cycle, such as `"24h"`. | None: every selected entity is read once. |
| `lookback` | How far behind its high-water mark the read starts again, at most `"7d"`. | `"1m"` |

A cursor name is unique across the inputs of a manifest, whatever their kind, so an `ngsi-v2` and a `sensorthings` input cannot share one. The cursor records the selection it was read with, and a changed selection starts the read again from `initial`. [Reading what changed](source-formats.md#reading-what-changed) gives the position, the lookback, the selection and what each output does with a changed entity.

Each of these refuses the manifest before anything is fetched, and the error names the input and the field:

- an `ngsiV2` block on an input whose `format` is not `ngsi-v2`;
- an `ngsiV2` block beside a local `source`, which is a snapshot read as it is. The error names the path;
- a remote `source` with `format: "ngsi-v2"` that is no API root: a last path segment other than `v2`, a user name or password, a query, a fragment, or a scheme other than `http` or `https`. The error names the URL and which of those it has;
- an API root that reads an environment variable (`${NAME}`), so that no URL a read requests, logs, or writes carries a secret;
- `headers` that name `Fiware-Service` or `Fiware-ServicePath`, in any case. The error names the header and the setting to use;
- a `tenant` that is empty, longer than 50 characters, or holds an upper-case letter or another character. The error names the value, and for an upper-case letter that the broker reads a tenant in lower case;
- `servicePaths` that is empty, holds more than ten paths, repeats one, or holds a path that is not absolute, has more than ten levels with a final `#` counted, an empty level or one longer than 50 characters, another character, or `#` anywhere but as the whole last level. The error names the path;
- `types` that is empty or names a type twice. The error names the member;
- a type that is empty, longer than 256 characters, or holds a comma, a control character, whitespace, a character outside ASCII, or one of `& ? / # < > " ' = ; ( )`. The error names the type;
- an `idPattern` or a `q` that is blank or holds a control character, a line break included. The error names the member;
- a `q` whose last character is `;`: the broker drops one `;` at the end of an expression and refuses two in a row, so the expression would be refused once the read joins its own statement to it. The error names the member;
- a `pageSize` of 0 or above 1000. The error names the value and the range;
- a `limits.pages` or a `limits.entities` of 0, or a member of `limits` other than these two. The error names the value and the range, or the member;
- a `delay` above 60 seconds. The error names the value and the range;
- a `read` other than `"current"` or `{ incremental: { … } }`, an `incremental` without `cursor`, a `cursor` that is no cursor name, an `initial` that is neither an RFC 3339 instant nor a span longer than zero, a `lookback` above seven days, or a member of `incremental` other than these three. The error names the member and the value;
- service paths so long that the header line of the snapshot, which names them, would not end within the first 4 KiB of the file, as with nine paths of ten levels of 50 characters. The error names the URL and the length.

A current read reads and sends every entity the input selects in every cycle, up to its limits, so a scheduled current read into a broker with `operation: "temporal"` is refused when the run is built, and the error names the `current` read. A run without a schedule, and a scheduled run with any other operation, are allowed. An incremental read sends only what changed, so it may write to the temporal API on a schedule, and to any other output.

## Output

The `output` block selects a destination and controls how entities are serialized. `target` is required and picks the destination. The remaining fields are shared across destinations.

~~~json5
output: {
    target: "context-broker",
    url: "http://localhost:1026/",
    operation: "upsert",
    context: "default",
    representation: "normalized",
    validation: {
        mode: "fail-when-schema",
    },
},
~~~

| Field | Value |
| --- | --- |
| `target` | `file` or `context-broker`. Required. |
| `representation` | `normalized` (the default), `concise`, or `simplified`. See [Representations](representation.md). |
| `context` | The `@context` mode, read the same way as a per-input `context`. |
| `validation` | An object grouping the validation knobs: `mode` (`warn`, `fail-when-schema` the default, or `fail`), `schema` (a custom schema source), `representation`, and `report` (a report path). Each is optional. See [Validation](validation.md). |
| `temporal` | The temporal output shape. Set its `representation` to `"series"` for a folded EntityTemporal, or omit it for current-state output (the default). See [Output](output.md#temporal-output). |

A `file` target adds `directory` and `framing`. A `context-broker` target adds a required `url` and broker delivery settings: `operation`, `atomicity`, `contextDelivery`, `tenant`, `userAgent`, `headers`, and the operation refinements `upsertMode` and `attributeOverwrite`. The [output guide](output.md) documents every destination field, the framing and extension rules, and broker delivery in full.

## Run variables

`vars` holds values a mapping reads but the source does not, such as a network name, a dataset identifier, or a validity instant. It is an object of names to values. At the top level of the manifest it applies to every input, and on an input it applies to that input's records alone:

~~~json5
{
    version: "v1",
    vars: {
        districts: ["Center", "Bežigrad"],
    },
    inputs: [
        {
            source: "bikes.csv",
            mapping: "station.json5",
            vars: {
                network: "bikes",
            },
        },
        {
            source: "scooters.csv",
            mapping: "station.json5",
            vars: {
                network: "scooters",
            },
        },
    ],
}
~~~

A mapping reads a variable as `{{ vars.NAME }}`, so both inputs share one mapping:

~~~json5
{
    version: "v5",
    entities: {
        station: {
            id: "urn:ngsi-ld:Station:{{ vars.network }}-{{ id }}",
            type: "Station",
            name: { value: "{{ name }}" },
            network: { value: "{{ vars.network }}" },
            district: { value: "{{ vars.districts[0] }}" },
        },
    },
}
~~~

A record with `id` 1 in `bikes.csv` becomes `urn:ngsi-ld:Station:bikes-1`, with `network` set to `bikes`. The same `id` in `scooters.csv` becomes `urn:ngsi-ld:Station:scooters-1`, so the two sources label their entities differently and never collide on an ID.

A value written in the manifest keeps its JSON type. A template can index an array, as `{{ vars.districts[0] }}` does, follow an object's members with dot access, and do arithmetic on a number. A variable is read like any source field, so [Keep a value's type](templates.md#keep-a-values-type) decides whether an attribute receives an array or a number as it is or as text. A variable that no level sets is a missing field, by the rules in [Read the record](templates.md#read-the-record).

`--var NAME=VALUE` on the command line sets a variable too, on an inline run and alongside `--manifest`. Its value is always text. A reading such as `as: "integer"` still reads a number from it, but a template that treats it as a number, such as `{{ vars.capacity + 1 }}`, fails to render and drops its attribute.

When the same name is set in more than one place, the value is taken from the first of these that sets it:

1. The input's own `vars`.
2. `--var` on the command line. A repeated `--var` keeps its last value.
3. The top-level `vars`.

So `--var` overrides a top-level variable for the whole run, but never a variable an input sets for itself.

A mapping reads the variables beside each record, never as part of it, in the main mapping and in a [`syntheticEntity`](mapping-v4.md#emit-a-related-entity) alike. `{{ context }}` and `this` hold only the fields the source gave, so a variable reaches an entity only through an attribute that reads it. A bare `vars` always names the variables, so a source field called `vars` is read as `{{ this['vars'] }}`, or as `this.vars.NAME` inside an expression.

`${NAME}` is ordinary text in `vars` at either level, so a variable never carries an environment value into an entity. A credential belongs in a field that reads the environment, as [Environment variables](#environment-variables) describes.

## Environment variables

A manifest can read a value from the environment as `${NAME}`, so a credential never has to be written into the file. Cassiopeia fills each one when it loads the manifest, from the environment of the process it runs in:

~~~json5
{
    version: "v1",
    inputs: [
        {
            source: "https://api.example/records?apikey=${API_KEY}",
            mapping: "record.json5",
        },
    ],
    output: {
        target: "context-broker",
        url: "https://broker.example/",
        headers: {
            Authorization: "Bearer ${BROKER_TOKEN}",
        },
    },
}
~~~

`${NAME}` works only in the fields that carry credentials: an input's `source` and `headers` values, and the output's `url` and `headers` values. Anywhere else, including [`vars`](#run-variables) and every mapping, `${NAME}` is ordinary text, so a mapping can never read an environment value into an entity. A name is letters, digits, and underscores, and does not start with a digit. Write `$${` for a literal `${`. A `$` that does not open a placeholder is ordinary text.

A variable that is not set stops the run before anything is fetched. The error names the variable and the field it sits in, such as `the output header 'authorization': the environment variable 'BROKER_TOKEN' is not set`, and never shows a value. A `source` that reads the environment must be a URL: a local path that reads a variable is refused, since a path is shown as it is wherever a message names the file.

Every value read from the environment is treated as a secret. A URL that carries one is shown with the value replaced by its placeholder, as `https://api.example/records?apikey=${API_KEY}`, in errors, diagnostics, and logs, including after a redirect and on every broker endpoint built from the output `url`. As a backstop, every log line, diagnostic, and error Cassiopeia writes has each value read replaced the same way, in the form it was read and in each percent-encoded form a URL can hold it in. A very short value can therefore mask unrelated text that happens to contain it, so prefer credentials of a realistic length.

## Schedule

A `schedule` makes the run repeat instead of running once and exiting. `mode` and `value` set the trigger. The remaining fields limit and control the repetition. The [scheduling guide](scheduling.md) covers the triggers in depth, including the cron seconds-precision format and the timezone rules. This section summarizes the fields.

~~~json5
schedule: {
    mode: "every",
    value: "5m",
    jitter: "20s",
    retry: {
        maxAttempts: 3,
        backoff: "15s",
    },
},
~~~

| Field | Required | Value |
| --- | --- | --- |
| `mode` | Yes | The trigger type: `every`, `cron`, or `at`. |
| `value` | Yes | The trigger value, matched to `mode` (below). |
| `repeat` | No | The maximum number of runs. At least 1. Unbounded when omitted. |
| `duration` | No | The maximum total running time, such as `"24h"`. Stops after this regardless of `repeat`. |
| `jitter` | No | A random extra delay before each run, such as `"10s"`, to spread load when many deployments start together. |
| `retry` | No | A retry policy for a run that fails. |

The top-level [`onFailure`](#top-level-structure) field controls how a failed cycle is handled, including whether it stops the schedule and what exit status the run returns. It is not a `schedule` field, and its default is `abort`.

The trigger value depends on the mode:

| Mode | `value` | Example |
| --- | --- | --- |
| `every` | An interval | `"30s"`, `"5m"`, `"2h"` |
| `cron` | A six-field cron expression, evaluated in UTC | `"0 0 9 * * *"` |
| `at` | An array of daily local times, `HH:MM` | For example, `06:00` and `18:00` |

`duration`, `jitter`, and an interval `value` are duration strings. The `retry` policy requires a `maxAttempts` of at least 1 and accepts an optional `backoff` duration between attempts. The default is `5s`:

~~~json5
retry: {
    maxAttempts: 3,
    backoff: "5s",
},
~~~

## Examples

- [Example 9](https://github.com/vela-tools/cassiopeia-examples/blob/main/examples/09-csv-manifest/example.md) pairs two CSV sources with two mappings in one file-output run.
- [Example 23](https://github.com/vela-tools/cassiopeia-examples/blob/main/examples/23-json-scheduling/example.md) polls a live JSON feed every five minutes and upserts to a broker, using `schedule`, `retry`, and `onFailure`.
- [Example 17](https://github.com/vela-tools/cassiopeia-examples/blob/main/examples/17-kml-folder-collections/example.md) routes one KML source's folders to four mappings with `mappings`.

## What makes a manifest invalid

Cassiopeia rejects a manifest when `inputs` is empty, an input has both or neither of `mapping` and `mappings`, `mappings` is empty or names the same collection twice, `mappings` is used with a format that does not support collections, `dialect` is used on an input that does not declare `format: "csv"`, `headers` or `maxBodySize` is used on an input with a local `source`, `maxBodySize` is no size as [Response size](#response-size) describes it, a `sensorthings` block or a SensorThings `source` breaks a rule of [SensorThings settings](#sensorthings-settings), an `ngsiV2` block sits on an input whose `format` is not `ngsi-v2` or beside a local `source`, an NGSI-v2 `source` is no API root or reads an environment variable, its `headers` name `Fiware-Service` or `Fiware-ServicePath`, its `tenant`, `servicePaths`, `pageSize`, `limits`, `delay` or `read` breaks a rule of [NGSI-v2 settings](#ngsi-v2-settings), its `types` is empty, names a type twice, or names one that is empty, longer than 256 characters, or holds a comma or a character the broker refuses in an identifier, its `idPattern` or `q` is blank or holds a control character, its `q` ends in `;`, its service paths are too long for the header of its snapshot, two inputs read through the same cursor, whatever their kinds, a `${NAME}` is malformed or names a variable that is not set, a local `source` reads an environment variable, or any field has a value outside its accepted set. Because the top level, each input with its `sensorthings` and `ngsiV2` blocks, `output`, `output.validation`, and `output.temporal` reject unknown keys, a stray or misspelled field there is also an error, and so is a setting of the other destination, such as `directory` on a `context-broker` output.

## Next steps

- [Scheduling](scheduling.md): learn about the `schedule` block, including the cron format and timezone rules.
- [Running Cassiopeia](running.md): use the inline command-line form and see how flags map to fields.
- [Output](output.md): see every `output` destination and serialization field.
- [Validation](validation.md#custom-schemas): learn about the per-input and run-wide `schema` fields.

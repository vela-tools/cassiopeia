# Migrate a mapping to format v5

`cassiopeia mapping migrate` converts a mapping written in format v4 into format v5. It reads the v4 document exactly as a v4 run reads it, lowers it into the model every run executes, converts each construct that exists only for v4 into its v5 form, and prints the result. The printed text is read back with the v5 reader before anything is written, and it has to read as the converted document, so a migrated mapping runs what the migration converted. Anything that is not converted exactly is listed in a report.

[Write a mapping](mapping.md) describes format v5, and [Write a mapping in format v4](mapping-v4.md) describes format v4.

## Run the command

```text
cassiopeia mapping migrate <MAPPING> [--output <PATH> | --replace] [--idiomatic] [--check]
cassiopeia mapping migrate --manifest <MANIFEST> (--replace | --check) [--idiomatic]
```

| Option | Effect |
| --- | --- |
| none | Prints the v5 mapping to standard output and the report to standard error. |
| `--output <PATH>` (`-o`) | Writes the v5 mapping to `PATH`, a file that must not exist yet, as `mapping convert --output` does. |
| `--replace` (`-r`) | Overwrites the mapping file with its v5 form, as `mapping format --replace` does. |
| `--manifest <MANIFEST>` | Migrates every mapping the manifest references, each once. It needs `--replace` or `--check`, since several mappings cannot be printed as one document. Every mapping is migrated before any file is written, so one that cannot be migrated leaves every file as it was. |
| `--idiomatic` | Applies every idiomatic alternative the report suggests, and lists the output difference each causes. |
| `--check` | Writes nothing, and exits with the verdict below. |

A file already in format v5 is reported as such and left unchanged.

The v5 mapping is written as JSON5, except to a file whose name ends in `.json`, which `--output` or `--replace` writes as plain JSON, its keys in the same order, so that whatever reads the file as JSON keeps reading it.

Without `--check`, the command exits `0` once every mapping is migrated, and non-zero when one cannot be read. With `--check`, it exits `0` when every mapping migrates exactly, `1` when the report lists a `changed` finding, or with `--idiomatic` an `applied` one, since each writes other output, and `2` when the manifest or a mapping cannot be read, which is reported rather than stopping the check.

## Read the report

The report starts each file with a line of counts, then lists one line per finding:

```text
stations.json5: 5 exact, 1 rewritten, 0 changed, 1 dropped
dropped the document: its JSON5 comments are not kept.
rewritten `weatherObserved.name`: v4 reads a Property declaring no `transformation` as text, which `as: "string"` keeps. Idiomatic: leave out `as`, where a value that is no text, such as a JSON number, is written as it is instead of as its text.
```

Each finding names the declaration of the v5 document by its entity label and path, such as `` `weatherObserved.name` ``, or, for a key of the v4 document, the v4 declaration that holds it.

| Kind | Meaning |
| --- | --- |
| `exact` | An entity template or declaration converted with no difference in output. Counted, not listed. |
| `rewritten` | Converted exactly, but more wordily than a v5 author would write it. The report gives the idiomatic form and what writing it would change. |
| `changed` | The output differs from v4's. The report says how. |
| `dropped` | Left out: a key v4 ignored, or a construct that had no effect in v4. Nothing changes. |
| `applied` | With `--idiomatic`, an idiomatic alternative written in place of the exact form, with the difference it causes. |

`--idiomatic` applies every `rewritten` finding's idiomatic form, and every alternative an exact form carries, such as leaving out the `ascii_id` filter on an identifier's one reference. Each one is listed as `applied`.

JSON5 comments are not kept. A file that had any gets one `dropped` finding for the document.

Under `--check`, a manifest or a mapping that cannot be read is listed as `cannot be migrated`, with what went wrong, and the lines beneath it say why, as a failing command would: its outermost and its root cause, or every cause with `-v`.

## How each construct converts

Every construct converts exactly unless its row says otherwise.

### The document

| v4 | v5 |
| --- | --- |
| `dataModel`, `identity`, `scope`, `expiresAt`, `attributes` | One entity template under `entities`, labelled after the type with its first letter lowercased, such as `weatherObserved`. `scope` and `expiresAt` keep their templates. |
| `dataModel: "dataModel.Weather/WeatherObserved"` | `dataModel: "dataModel.Weather/WeatherObserved"`, with `type` left out, since v5 reads the model's type. |
| `dataModel: "WeatherObserved"` | `type: "WeatherObserved"`. |
| A qualified `dataModel` of a repository not named `dataModel.<Subject>`, such as `acme.Sensors/Thing` | `type: "Thing"`, with no `dataModel`, `changed`: Smart Data Models names every repository it publishes `dataModel.<Subject>`, so v5 refuses another, and the entities are checked against `Thing.json` at the schemas folder root, where v4 looked for `acme.Sensors/Thing.json`. |
| A name that is no label | Transliterated to ASCII, then each character other than an ASCII letter, a digit or `_` written as `_`: `ex:hasOwner` gives `ex_hasOwner`, `čas` gives `cas`, and the type `Čas`, whose label has its first letter lowercased, gives `cas`. An `e` is put first on the rare name whose transliteration does not start with a letter. |
| A label that collides | The first entity template keeps it, and the others take `_2`, `_3`, and so on. |

### Templates

| v4 | v5 |
| --- | --- |
| `{{ context }}` alone in a value | `{{ this }}`. |
| A field named `ids`, `item`, `let` or `request` read at the top level | `{{ this['ids'] }}`, since v5 reads `ids` and `item` as namespaces and reserves `let` and `request`. |
| The `json_decode` filter | `as_json`, which decodes the same way. |

### Identifiers

An entity's `entityName` and a relationship's object convert by what the template is made of. `T` stands for the type.

| v4 template | v5 `id` |
| --- | --- |
| Literal text, such as `Owner 1` | Cleaned now: `urn:ngsi-ld:T:Owner1`. |
| Literal text that keeps no letter or digit, such as `--` | The filter section, which still names no entity for any record, as in v4. Not listed, since the output does not differ. |
| One plain reference, among literal text that keeps no letter or digit | `urn:ngsi-ld:T:{{ station_id \| ascii_id }}`, the literal text kept as cleaned: `-{{ x }}` gives `urn:ngsi-ld:T:-{{ x \| ascii_id }}`, and `.{{ x }}` gives `urn:ngsi-ld:T:{{ x \| ascii_id }}`. Its idiomatic alternative leaves out the `ascii_id`. |
| Any other template | `urn:ngsi-ld:T:{% filter ascii_id %}Station-{{ station_id \| safe }}{% endfilter %}`, every expression marked `safe`, `rewritten`. The idiomatic form `urn:ngsi-ld:T:Station-{{ station_id }}` encodes each value instead of cleaning the whole. |
| A template holding a comment or whitespace control | The filter section, which v5 renders whole, encoding each value: `changed`. |
| A type that is no URI text | The prefix inserted raw, `{{ "urn:ngsi-ld:Ö:" \| safe }}`, so the identifier is still refused for each record. |

### Relationships

| v4 | v5 |
| --- | --- |
| `Relationship` with `source` and `target: { entity }` | `object` with the identifier written out as above, and `objectType`. A list `source` is joined into one template first, which is exact when every part is literal text or plain references, and `changed` otherwise. |
| `ListRelationship` with `source: "{{ codes }}"` | `objectList: { each: "{{ codes \| tokens }}", object: "urn:ngsi-ld:T:{{ item \| ascii_id }}" }`. |
| `ListRelationship` with a list `source`, or a `source` that is not one plain reference | The parts joined into the `each` template without `tokens`, which reads one expression's value: `changed`. |

### Synthetic entities

| v4 | v5 |
| --- | --- |
| `syntheticEntity` on a `Relationship` | A peer entity template labelled after the attribute, placed before the document's own, and `object: "{{ ids.<label> }}"`. |
| A gating `source` and `target` on that `Relationship` | The gate folded into the peer's `id` as a guard, `{% if <every field present and the gate and the name not cleaning to nothing> %}urn:ngsi-ld:T:{{ (<name>) \| ascii_id }}{% endif %}`, `rewritten`. The idiomatic form leaves out the guard, so the peer is written for every record, and is otherwise the idiomatic form of the `id`, such as `urn:ngsi-ld:T:{{ owner_id }}` without the `ascii_id` filter. A record the guard refuses warns `expander-id-absent`, where v4 was silent (see [Differences in what a run reports](#differences-in-what-a-run-reports)). A gate or name that is not literal text and plain references cannot be guarded: `changed`. |
| `syntheticEntity` on a `ListRelationship` with a `target` | A peer with `each: "{{ <source> \| tokens }}"`, its `{{ this[0] }}` written as `{{ item }}`, and `objectList: "{{ ids.<label> }}"`. Any other read of the record in that peer is `changed`, since v4 replaced the record by the token. |
| A peer that declares `observedAt` | `changed`, since v4 never ranks a synthetic entity's records, and v5 ranks every entity template's. |
| A peer whose data models are not those of the document's own entity, a qualified `dataModel` such as `dataModel.Device/Device` naming one and an unqualified one none | `changed`, since v4 writes a synthetic entity with the `@context` of the document's own entity, and v5 writes the peer with that of its own data models, which under the `default` context mode can differ, and with it the extension of the file the entity is written to. |
| A relationship of a synthetic entity | Left out, `dropped`, since v4 builds no object for it. |
| A `ListRelationship` declaring a synthetic entity without a `source` | Its link is left out, `dropped`, since v4 writes the synthetic entity for no record. |
| `syntheticEntity` anywhere else | Left out, `dropped`. |

### Attributes and values

| v4 | v5 |
| --- | --- |
| `source` | The type's value member: `value`, `languageMap`, `vocab`, `valueList`, `json` or `object`. |
| No `source` | The attribute is left out, `dropped`, since v4 writes no value for it. |
| A list `source` read as text, a time, an identifier, an object or JSON | One template with Tera guards, `rewritten`: each part that reads a field is written only when every field it reads is present, not null and not empty text, literal parts are written as they are, and the whole is absent when no part that reads a field is present. Presence is tested, not truthiness, so `0` and `false` are kept. The idiomatic form is the plain join, which is absent as soon as one field is. |
| A list `source` read as a number or a boolean | The guarded join, `changed`, since v4 reads the first part present. |
| A list `source` under `array`, on a `ListProperty`, or on a `JsonProperty` under `array` | A value array of the parts. A list mixing literal parts and parts that read a field is `changed`, since v4 writes no list when no field is present. |
| A list `source` read as a geometry type, with two or three parts | On a `Property` or `ListProperty`, a bare coordinate array, `value: ["{{ lon }}", "{{ lat }}"], as: "geometry", geometry: { type: "Point" }`. On a `GeoProperty`, a `GeoJSON` point, `value: { type: "Point", coordinates: ["{{ lon }}", "{{ lat }}"] }`. Another count of parts is `changed`. |
| A list `source` read as a geometry kept as read | Left out, `dropped`, since v4 never writes it. |
| `mappings` | A structured `value`, each member's template filtered by its reading: `boolean`, `integer`, `float`, `string`, `iri`, `urn`, `array`, `object` and `json` give `as_boolean` to `as_json`, a geometry kept as read gives `as_geometry`, and `datetime`, `date` and `time` give `as_datetime`, `as_date` and `as_time`, which read every spelling the transformation reads. A literal or composite member read as text stays as written. A member read as one of the six geometry types, or as a list or language map, has no filter, and neither has a literal or composite member read as a time: it is written as the source holds it and is `changed`. |
| A literal `source` holding an empty object or array, such as `{}` or `{ a: 1, b: [] }`, on any type but a `JsonProperty` | The empty object or array left out, `changed`, since v5 refuses one in such a value. An object or array left with nothing, as `{ b: [] }` or `{ a: null }` is, is left out too, `dropped`, and so is a value left with nothing. A `JsonProperty` keeps an empty object or array as written. |
| `mappings` left with no member, such as one of relationships alone, or a `languageMap` left with no entry | Left out, `dropped`, on every type, since v4 builds no value from an object with no member or a map with no entry. |
| `instances` | An array of declarations, each with the shared keys copied and the instance's own entries winning. |
| A declaration whose `datasetId` is a template and which has an `observedAt` of its own, written once or as an `instances` entry | `changed`, naming the attribute: in current-state output v4 keeps one instance per declaration, while v5 keeps one per `datasetId` the records of an entity render. |
| Several default instances, or two of one literal `datasetId` | The first kept, each further one left out, `changed` at its own path, such as `sensor.forecast[3]`, since v5 refuses them. |
| An attribute named `each` or `dataModel` | Left out, `changed`, since v5 reads the key as a member of the entity template. |
| `location`, `observationSpace` or `operationSpace` that is no `GeoProperty` | Left out, `changed`, since v5 requires a `GeoProperty` there. |
| A sub-attribute named as a member or directive, such as `as`, `value` or `geometry` | Left out, `changed`. |

### Readings

| v4 `transformation` | `Property` | `ListProperty` | `JsonProperty` | `GeoProperty` | `VocabProperty` | `LanguageProperty` |
| --- | --- | --- | --- | --- | --- | --- |
| none | `as: "string"`, `rewritten`: the idiomatic form leaves out `as`, writing a value that is no text as it is | none | none | none | `as: "iri"` | none |
| `boolean`, `bool`; `integer`, `int`; `float`; `string` | `as: "boolean"`; `"integer"`; `"number"`; `"string"` | the same | | | | |
| `iri`, `urn` | `as: "iri"`, `"urn"` | the same | | | the same | |
| `array`; `object`; `json` | `as: "array"`; `"object"`; `"json"` | none; `"object"`; `"json"` | `"array"`; `"object"`; none | | | none for `object` |
| `datetime`, `date`, `time` | `valueType: "DateTime"`, `"Date"`, `"Time"`, or the declared `valueType` kept | the same, `changed` when no `valueType` was declared, since v4 wrote none on a list | | | | |
| `geometry`; `point` and the other five | `as: "geometry"`; with `geometry: { type: "Point" }` | the same | | none; `geometry: { type: "Point" }` | | |

A `geometry` block's `convert`, `winding` and `altitude` are kept in the `geometry` directive, each left out where it is the default. A time `valueType` that names no time beside a time `transformation` is read as text, `changed`.

A `VocabProperty` literal is read as its identifier when the mapping is migrated; one that is not that identifier, which v4 refused for every record, is left out and `changed`. Any other `vocab` template inserts each value raw, as v4 reads the text it renders. A `LanguageProperty` entry that is one expression is read as text by an `as_string` filter.

### Qualifiers

| v4 | v5 |
| --- | --- |
| `properties.observedAt`, `.expiresAt` | The members of the same name. A `datetime`, `date` or `time` transformation is left out as implied; any other transformation is `changed`, since v5 reads them as text. |
| `properties.unitCode` | `unitCode`, its template kept. |
| `properties.datasetId` | `datasetId`: `@none` is the default instance, a literal URI is kept, a lone expression gives the URI as written, and any other template inserts each value raw. A literal that is no URI, which v4 refused for every record, is left out and `changed`. |
| Every other entry of `properties` | A sub-attribute beside the value member. |

### Keys without effect

Every key v4 ignores, such as a misspelled `transformaton`, `target.sourceField` or `target.idPattern`, is left out and listed as `dropped`, with the sentence a v4 run reports it with.

## Differences on edge inputs

A conversion listed as exact writes what v4 writes for every value a mapping is meant for. A few inputs it was not meant for are read differently:

- A declared `languageMap` entry whose value is whitespace-only text, such as `"   "`, is written by v4 and left out by v5, which writes no blank localized text.
- A whole `languageMap` read from one value keeps an entry keyed `@none` and an entry holding an array of strings in v5, where v4 left both out. A declared entry is read as text in both, a number included.
- Coordinates that are text inside a `GeoJSON` object are read as the numbers they spell in v5, where v4 refused the geometry.
- `{{ context }}` over a headerless record gives the record as an object of its columns in v4, while `{{ this }}` gives it as an array of its values in v5.
- A guarded join writes a part that is a number as Tera writes it, which matches the JSON text v4 writes for integers and the usual decimals, and differs for a part that is an array or an object. A part reading a nested field beneath a value that is no object fails the template, where v4 read nothing.
- A nested read of a field named after a v5 namespace, such as `{{ this['ids'].x }}` for v4's `{{ ids.x }}`, fails the template for a record without that field, where v4 read nothing.

## Differences in what a run reports

A migrated mapping writes what v4 writes, but reports some diagnostics differently:

- A synthetic entity's failures are its own in v5, where v4 attributed them to the declaring relationship, and v5 reports records that merge into it.
- A peer whose `id` renders nothing for a record warns `expander-id-absent`, once per entity template with a count of the records, where v4 left a synthetic entity out without a warning. A guarded `id` renders nothing for each record whose relationship names no entity, so a gated peer warns for every such record.

## Differences under run options

A v4 run resolves no `@context` and no custom validation schema for a synthetic entity, while v5 resolves both for every entity template, its peer included. A peer converted exactly therefore writes what v4 writes except under two run settings:

- A custom validation schema, from an input's `schema`, `output.validation.schema` or `--validation-schema`, checks the peer when it covers the peer's type. v4 checked a synthetic entity against such a schema only when the schema covered its type for an entity template that is not synthetic, and otherwise by the convention (see [Custom schemas](validation.md#custom-schemas)).
- In a run whose other entity templates are written with different contexts, such as two mappings of different data models under the `default` mode, or two inputs with different `context` settings, the peer is written with the context its own template resolves to. v4 wrote a synthetic entity with none, unless it had the type and data models of one of those templates.

## Next steps

- [Write a mapping](mapping.md): the format v5 guide.
- [Write a mapping in format v4](mapping-v4.md): the format v4 guide.
- [Command-line reference](cli.md#cassiopeia-mapping-migrate): every option of `mapping migrate`.

# Templates

A template reads values from a record. Wherever a mapping accepts a template, in a value or URI position of a format v5 mapping or in a `source` of a format v4 one, `{{ field }}` pulls a value, while any surrounding text stays literal. Cassiopeia uses the [Tera](https://keats.github.io/tera/) template language, version 2.4, and adds its own filters and functions. This page covers the Tera syntax used by mappings and the complete Cassiopeia vocabulary. For the rest of Tera, follow the links to its documentation. A template written for Tera 1 may need changes; see [Coming from Tera 1](#coming-from-tera-1).

## Read the record

A record's fields are available by name. Use dot access to follow a path into nested objects:

~~~text
{{ name }}
{{ properties.name }}
~~~

A `{{ }}` that holds nothing but a field reference, optionally followed by the [`ascii_id`](#identifier-segments), [`tokens`](#tokens), [`uri_segment`](#uri-segments), [`percent_decode`](#percent-decoding), or [`language_map`](#language-maps) filter or a [reading filter](#reading-filters), is a plain reference, and Cassiopeia reads it straight from the record without Tera. Whitespace inside the braces does not matter. The field reference is one of these:

- A name, or a dotted path of names such as `properties.name`. A name starts with a letter or `_` and continues with letters, digits, and `_`. Letters outside ASCII count, so `{{ čas }}` and `{{ ulica.številka }}` are plain references.
- `this['key']`, a single-quoted key that contains no `.` and no `\`.
- `this[n]`, a column number, for a source without a header row.

Tera reads `true`, `false`, `none`, `null`, `not`, and a bare `this` as keywords, so `{{ none }}` is not a reference to a field called `none`. Read such a field as `{{ this['none'] }}`.

The field reference may be followed by `| ascii_id`, `| tokens`, `| uri_segment`, `| percent_decode`, `| language_map`, a reading filter such as `| as_number`, or a chain of them, as in `{{ code | ascii_id }}`, `{{ codes | tokens }}`, `{{ id | uri_segment }}`, `{{ name | percent_decode }}`, or `{{ t | as_number }}`, written without arguments. `language_map` may also carry its one argument, `language`, written as a language in single or double quotes or as a field reference: `{{ name | language_map(language='en') }}`, `{{ name | language_map(language=lang) }}`. Any other filter, or another argument, makes the `{{ }}` a template Tera evaluates.

A template made only of literal text and plain references, such as `Station-{{ id }}`, `{{ first }} {{ last }}`, `urn:ngsi-ld:Dataset:{{ name | ascii_id }}`, or `{{ t | as_number }} °C`, joins them as text. Tera evaluates every other template: one with another filter, an operator, a literal, a tag, a comment, or whitespace control.

For a field name that is not a valid identifier, such as one with spaces, parentheses, hyphens, or punctuation, index it through `this`, which is the current record:

~~~text
{{ this['CO(GT)'] }}
~~~

A bracket read beneath another field, such as `attributes['temperature-max'].value` for a member whose name has a hyphen, is no plain reference, since only `this['key']` and `this[n]` read a field through brackets without Tera. Tera evaluates it, and printing a member the record does not have fails the template. Guard it, so that a record without the member leaves the attribute out without a warning:

~~~text
{% if attributes['temperature-max'] %}{{ attributes['temperature-max'].value }}{% endif %}
~~~

Behind the guard the expression keeps its type (see [Keep a value's type](#keep-a-values-type)), so a `value` of `41.5` gives the number `41.5`.

Inside a filter, an operator, or a tag, Tera reads only ASCII names. Write a field with a non-ASCII name through `this` there as well, as in `{{ this['čas'] | upper }}`, or `{{ ulica['številka'] | upper }}` for a nested one. Cassiopeia rejects `{{ čas | upper }}` when it loads the mapping.

In a format v4 mapping, `{{ context }}`, written as the whole `source` string and spaced any way, resolves to the whole current record as a value: the fields the source gave, without the run variables. Use it when a transformation needs the entire source object, such as when passing a structured geometry straight through. In a format v5 mapping, `context` is a field like any other, so `{{ context }}` reads a field called `context`.

A run's variables are read the same way, as `{{ vars.NAME }}`, from the `vars` a manifest sets or from `--var` on the command line. A bare `vars` always names them, so a source field called `vars` is read through `this`, as `{{ this['vars'] }}`. See [Run variables](manifest.md#run-variables).

A plain reference to a field the record does not have, or holds as null, resolves to nothing, and Cassiopeia omits the attribute. With `ascii_id`, `tokens`, `uri_segment`, `percent_decode`, `language_map`, or a reading filter other than `as_string`, it also resolves to nothing over a field that holds empty text, without a warning, and with `language_map` over blank text and an empty list too; `as_string` keeps the empty text, as the `string` transformation does. Without a filter, a field that holds empty text resolves to empty text, and Cassiopeia writes the attribute, or the member of a structured value, with that empty value (see [Handle null and empty values](output.md#handle-null-and-empty-values)). A template of literal text and plain references resolves to nothing as soon as any of its fields is missing, null, or empty, so `{{ first }} {{ last }}` over a record with no `last` omits the attribute rather than writing `John null` or `John `.

Inside a template that Tera evaluates, the operation decides what a missing or null field does. A filter such as `upper` or `split` fails on a missing or null field. Arithmetic, an ordering comparison such as `>`, and printing a field the record does not have fail on a missing field. Other operations treat the field as empty: `~` joins it as empty text, `==` compares it as unequal, and printing a null field prints nothing. Guard or default a field that can be absent, as in `{% if code %}{{ code | split(pat=' ') }}{% endif %}`. A condition of `{% if %}` or `{% elif %}` reads a member beneath a missing or null one as missing rather than failing, so `{% if attributes.NO2.metadata.TimeInstant %}` is false over a record without `NO2` and over an `NO2` without `metadata`.

A template that fails to render costs only the attribute it belongs to. [When a template fails](#when-a-template-fails) covers what Cassiopeia reports and how to fix it.

## Template namespaces

A bare name reads a field of the record, so `{{ name }}` is `{{ this.name }}`. A few names are namespaces instead. Which names a template reads as namespaces is fixed when the mapping loads, by the format of the mapping, so a source field never changes meaning because a run declares a variable:

| Name | In a format v5 mapping | In a format v4 mapping |
| --- | --- | --- |
| `this` | The current record. | The current record. |
| `vars` | The run variables. | The run variables. |
| `ids` | The identifiers of the entities the record produces, keyed by the label of their entity template: `{{ ids.operator }}` is one identifier, and `{{ ids.models }}`, for a template with `each`, the list of its items' identifiers. A template reading a label the document does not declare does not load, and neither does an `id` or an `each` that reads `ids`, since every `each` and `id` is resolved before the identifiers are known. See [Link the entities of a record](mapping.md#link-the-entities-of-a-record). | A field. |
| `item` | The current item: in every template of an entity template with `each` but the `each` itself; in every template of an attribute declaration with `each` but the `each` itself, at any depth beneath it, where it is the declaration's item (see [One instance per item](mapping.md#one-instance-per-item)); and in the `object` of a `ListRelationship` `objectList` element with `each`, where it is that element's item. The `each` of a declaration reads the item of the entity, or of the declaration holding it, when there is one. A template that reads it anywhere else does not load. | A field. |
| `let`, `request` | Reserved: a template that reads one does not load. | Fields. |
| `context` | A field. | The whole record, where it is the whole `source`. |

A field whose name is a namespace is read through `this`, as `{{ this['ids'] }}`, `{{ this['item'] }}`, or `{{ this['vars'] }}`. The error that refuses a reserved name says so. A name the template binds itself, as the loop variable of `{% for item in this.rows %}`, the variable of a list comprehension, as `item` in `{{ [ item.x for item in rows ] }}`, or the variable of `{% set ids = code | upper %}`, is the template's own variable wherever the template reads it. It reads no namespace and no field of the record, and is never refused, so `{{ [ item.x for item in rows ] }}` loads outside `each` and gives the `x` of every row, even over a record with a field called `item`.

## Control flow

Templates can branch and loop. Conditionals choose text by a test on the record:

~~~text
{% if status == 'active' %}available{% elif status == 'idle' %}waiting{% else %}offline{% endif %}
~~~

Loops walk a list value. Every iteration is rendered, so a list holding `a` and `b` gives `a b `:

~~~text
{% for code in codes %}{{ code }} {% endfor %}
~~~

The usual operators work inside `{{ }}` without a filter: comparison (`==`, `!=`, `<`, `<=`, `>`, `>=`), logic (`and`, `or`, `not`), arithmetic (`+`, `-`, `*`, `/`, `%`), and `~` to join text, as in `{{ n + 1 }}` or `{{ code ~ '-' ~ id }}`.

Put a space on at least one side of a `-` between two names. `{{ a - b }}` subtracts, while `{{ a-b }}` is rejected because it reads like a field called `a-b`. Next to a number, `{{ n-1 }}` subtracts as written. To read a field whose name has a hyphen, use `{{ this['station-id'] }}`.

`{# … #}` is a comment and renders nothing. A `-` just inside a delimiter, as in `{{- name -}}` or `{%- if code -%}`, trims the whitespace on that side. To keep `{{`, `{%`, or `{#` as literal text, wrap it in a raw block: `{% raw %}{{ id }}{% endraw %}` renders `{{ id }}`.

## Keep a value's type

When a template's whole output is one `{{ }}` expression, the attribute receives that expression's value with its type intact:

- `split` gives an array, and `json_decode`, in a format v4 mapping, gives whatever the text encodes.
- `pairs` gives an array of a map's entries as `[key, value]` pairs, in the order of the map: `{{ m | pairs }}` with `m` holding `{"bike": 8, "ebike": 8}` gives `[["bike", 8], ["ebike", 8]]`.
- A list comprehension gives an array: `{{ [ {'a': r.x} for r in rows ] }}` with `rows` holding `[{"x": 1}, {"x": 2}]` gives `[{"a": 1}, {"a": 2}]`. An `if` keeps only the items it admits, so `{{ [ r.x for r in rows if r.x > 1 ] }}` gives `[2]`.
- A map literal gives an object, and `...` spreads another map into it. `{{ [ {'a': r.x, ...({'b': r.y} if r.y is defined else {}) } for r in rows ] }}` with `rows` holding `[{"x": 1}, {"x": 2, "y": 3}]` gives `[{"a": 1}, {"a": 2, "b": 3}]`: the first item has no `b` member, not even a `null` one.
- A conditional expression gives the value of the branch it takes: `{{ (t | lower) if t is defined else '' }}` gives `key` with `t` holding `KEY`, and blank text over a record without `t`. In a format v5 mapping, a `Property` without `as` writes that blank text as `""` (see [Convert values](mapping.md#convert-values)).
- Arithmetic such as `{{ n + 1 }}` gives a number, and so do `round`, `int`, `float`, `length`, the math filters, and the math functions.
- A comparison such as `{{ n > 1 }}`, or a test such as `{{ code is string }}`, gives a boolean.
- `get` gives the entry with its own type.
- `geo_convert`, `geo_centroid`, and `geo_bbox` give a GeoJSON geometry object.
- `dms_point` and `geohash` give text.
- A [reading filter](#reading-filters) gives the value it read: `as_number` and `as_integer` a number, `as_boolean` a boolean, `as_array` an array, `as_object` an object, `as_json` whatever the text encodes, and `as_geometry` a GeoJSON geometry object.

This is how a text source such as CSV builds a list value from one cell:

~~~text
{{ this[2] | split(pat=' ') }}
~~~

A cell holding `BS IN` becomes `["BS", "IN"]`. A cell holding the JSON text `["BS","IN"]` needs no `split` at all: `as: "array"` reads JSON text as the array it encodes, so `{{ this[2] }}` with `as: "array"` gives the same result.

In a format v5 mapping the value keeps that type unless the attribute's `as` names a reading (see [Convert values](mapping.md#convert-values)). In a format v4 mapping, the attribute's `transformation` still applies to the value. When none is named, the attribute's type picks the default. On a `Property`, the default is `string`: a number becomes its text and an array or object becomes its compact JSON text, so `{{ this[2] | split(pat=' ') }}` with no transformation gives the string `["BS","IN"]`. To keep the type, name it: `integer` or `float` for a number, `boolean` for a boolean, `array` for an array, `object` for an object, or a geometry transformation such as `point` for a geometry. A `GeoProperty` defaults to `geometry`, a `ListProperty` to `array`, and a `JsonProperty` to `json`, so none of them needs a transformation to keep a geometry, a list, or a structured value; [Convert values](mapping-v4.md#convert-values) lists the default of every type. A `GeoProperty` takes only a geometry transformation: any other is rejected when the mapping loads. Every transformation reads its type from text: `integer` turns `"12"` into `12`, `array` and `object` read JSON text as the array or object it encodes, `json` reads JSON text as whatever value it encodes, and the geometry transformations read a GeoJSON geometry written as JSON text. So a CSV cell holding JSON needs no `json_decode`, and a `JsonProperty` reads one with no transformation at all, since its default is `json`.

The expression may sit behind `{% if %}`, `{% elif %}`, `{% else %}`, and `{% set %}` tags and `{# #}` comments, with only whitespace around them, as long as the template holds one `{{ }}` in total. A condition that skips the expression gives no value, so the attribute is omitted:

~~~text
{% if this[2] %}{{ this[2] | split(pat=' ') }}{% endif %}
~~~

Anything else renders to text. That covers literal text around or between the tags, more than one expression, and a loop. For example, `{% if code %}{{ code }}{% else %}none{% endif %}` always gives a string. A reading such as `integer` still reads a number out of that text.

Two closing braces outside a string end an expression, even where they close a nested map literal, so `{{ {'outer': {'inner': x}} }}` stops the mapping from loading. Inside an expression, write two closing braces with a space between them, `} }`:

~~~text
{{ {'outer': {'inner': x} } }}
~~~

With `x` holding `1`, this gives the object `{"outer": {"inner": 1}}`.

## URI templates

A format v5 mapping renders a URI from a template wherever NGSI-LD expects one: an entity's `id`, a Relationship's `object`, the elements of a ListRelationship's `objectList`, an instance's `datasetId`, and a VocabProperty's `vocab`. Such a template takes one of four forms:

| Form | Example | Result |
| --- | --- | --- |
| Literal | `urn:ngsi-ld:Device:gateway` | The same URI for every record. A literal that is no absolute URI stops the mapping from loading. |
| Whole expression | `{{ building_uri }}` | The value, used as written, as the complete URI. A value that is no text, a number included, is refused. In a list position, an `object` array or an `objectList`, an array gives one URI per item. |
| Literal text with expressions | `urn:ngsi-ld:WeatherObserved:Station-{{ station_id }}` | The literal text kept verbatim, with each expression's value encoded by the encoding rule below. The literal text holds only characters a URI can, so a space in it stops the mapping from loading. |
| Raw insertion | `https://data.example.org/{{ path \| safe }}` | The value inserted without encoding, as RFC 6570's `{+var}` inserts one. Use it only for a field that holds URI syntax on purpose, such as a path with its own `/` separators. |

A template with tags, such as `{% if %}`, is rendered whole, and every value it prints is encoded by the same rule. A value marked `safe` is inserted as it is, so one template can keep an identifier that is a URI already and wrap any other:

~~~text
{% if entity.id is starting_with(pat='urn:ngsi-ld:') %}{{ entity.id | safe }}{% else %}urn:ngsi-ld:Device:{{ entity.id }}{% endif %}
~~~

With `entity.id` holding `d-17`, this gives `urn:ngsi-ld:Device:d-17`, and with `urn:ngsi-ld:Device:a%20b`, it gives `urn:ngsi-ld:Device:a%20b`, not encoded a second time. `starting_with` compares the text as written, so `URN:NGSI-LD:Device:d-20` is wrapped, as `urn:ngsi-ld:Device:URN:NGSI-LD:Device:d-20`. A value inserted as it is still has to give a URI that passes the check below: `urn:ngsi-ld:Device:a{b` is no URN.

A `{% filter %}` section whose every expression is marked `safe`, such as `urn:ngsi-ld:T:{% filter ascii_id %}Station-{{ station_id | safe }}{% endfilter %}`, joins its text, applies the filter to the whole of it, and inserts what the filter gives as it is, a number as its text. The filter is `ascii_id`, `uri_segment`, `percent_decode`, `as_string`, `as_number`, `as_integer`, `as_json`, `as_iri`, or `as_urn`; `tokens`, `as_array`, `as_object`, `as_geometry`, and `as_boolean` give no text, so a section of them stops the mapping from loading, and a value `as_json` decodes that is no text is refused as an inserted value is. Text the filter cannot read fails the section as a [reading filter](#reading-filters) fails a template: the run counts it under the reading's code, and it costs what the template's failure costs where it stands. Text `percent_decode` cannot decode fails the section as its template, at the same cost. A `percent_decode` section inserts the decoded text unencoded, so `%2F`, `%3F`, and `%23` become a `/`, `?`, and `#` that change the URI's structure, and `%20` a space no URI holds. To decode a value and insert it as one segment, decode it in an expression instead: `urn:ngsi-ld:Device:{{ name | percent_decode }}` decodes `name`, then encodes the result as every inserted value is encoded.

A value inserted into literal text is turned into text and encoded:

1. A string is used as it is, and a number is its text, such as `7` or `2.5`, a float written as the template engine writes one, with `.0` kept on an integral value and an exponent from the seventeenth digit on, such as `3.0` or `1e16`. A boolean, an array, or an object is refused, with a warning naming the field and the shape.
2. The text is NFC-normalized, so composed and decomposed spellings of one character give one identifier.
3. Every byte of the UTF-8 text is percent-encoded with uppercase hex, except the characters RFC 3986 admits unencoded in a path segment (`pchar`): the unreserved `A`-`Z`, `a`-`z`, `0`-`9`, `-`, `.`, `_`, and `~`; the sub-delimiters `!`, `$`, `&`, `'`, `(`, `)`, `*`, `+`, `,`, `;`, and `=`; and `:` and `@`.

| Inserted value | Inserted text |
| --- | --- |
| `A-17` | `A-17` |
| `A 17` | `A%2017` |
| `A/17` | `A%2F17` |
| `München` | `M%C3%BCnchen` |
| `50%` | `50%25` |
| `a:b` | `a:b` |
| `x?y#z` | `x%3Fy%23z` |
| the number `7` | `7` |

Because `/`, `?`, `#`, and `%` are always encoded, an inserted value never adds a path segment, a query, or a fragment, and never forms a percent-encoding by accident. Two different values never give the same text. Text inserted into `urn:ngsi-ld:<Type>:` always forms a valid URN, since RFC 8141 builds the namespace-specific string from `pchar`.

A whole expression is used as written, so nothing encodes what it builds. To build a URI from a list of values inside one expression, such as one relationship target for each id in a list, encode each value with [`uri_segment`](#uri-segments), which gives the text a value inserted into literal text gives: `{{ 'urn:ngsi-ld:Station:' ~ (id | uri_segment) }}` names the same URI as `urn:ngsi-ld:Station:{{ id }}`. A value inserted into literal text is encoded whatever it holds, the text `uri_segment` gives included, so `urn:ngsi-ld:Station:{{ id | uri_segment }}` encodes `id` twice. Mark it `safe` to insert text that is encoded already:

~~~text
urn:ngsi-ld:Dataset:T:{{ system }}:{{ [ t | uri_segment for t in type_ids | sort ] | join(sep='/') | safe }}
~~~

With `system` holding `A B` and `type_ids` holding `["b/1", "a"]`, this gives `urn:ngsi-ld:Dataset:T:A%20B:a/b%2F1`: each id is encoded, and the `/` the join writes between the sorted ids stays a separator. Without `| safe`, the joined text is encoded again and gives `urn:ngsi-ld:Dataset:T:A%20B:a%2Fb%252F1`. [URI segments](#uri-segments) gives every case.

A URI template resolves to nothing when an expression in literal text renders nothing, from a missing, null, or empty field or a filter whose output is empty, when a template with tags renders empty output, or when a whole expression reads a missing, null, or empty field. What that costs depends on where the template stands: an entity whose `id` resolves to nothing is not produced, an object or `objectList` element is left out, a `datasetId` makes the instance the default instance, and a `vocab` value is left out.

The rendered text is then checked. An `id`, an `object`, an `objectList` element, and a `datasetId` must be an absolute URI (RFC 3986), and one whose scheme is `urn` must also be a URN (RFC 8141), written in its normal form: the `urn:` prefix and the namespace identifier lowercased and percent-encodings in uppercase hex, the rest keeping its case. A `vocab` value follows its own rule (see [VocabProperty](mapping.md#vocabproperty)). Text that fails the check costs an `id` its entity and an object itself, as an absent value does, with a warning: `expander-id-not-a-uri` for an `id` and `expander-object-not-a-uri` for an object. A `datasetId` that fails it drops its instance under `extractor-dataset-id-not-a-uri`, where an absent one names the default instance. A boolean, an array, or an object inserted into an `id` or an object warns under `expander-uri-value-not-text`, and inserted into a `vocab` or a `datasetId` under `extractor-uri-value-not-text`.

## Built-in filters

A filter transforms a value inside a template and follows a pipe: `{{ value | filter }}`. Tera provides many filters; these are the ones mappings use most often:

| Filter | Effect |
| --- | --- |
| `default(value=...)` | Substitute a fallback when the field is missing. Add `boolean=true` to also substitute it for a null or empty value. |
| `upper`, `lower` | Change case. |
| `trim` | Remove surrounding whitespace. |
| `replace(from=..., to=...)` | Replace every occurrence of a substring. |
| `length` | The length of a string or list. |
| `truncate(length=...)` | Shorten a string to a maximum length. |

Tera 2.4 has these built-in filters: `safe`, `default`, `upper`, `lower`, `wordcount`, `escape`, `escape_html`, `escape_xml`, `newlines_to_br`, `pluralize`, `trim`, `trim_start`, `trim_end`, `replace`, `capitalize`, `title`, `truncate`, `indent`, `str`, `int`, `float`, `length`, `reverse`, `split`, `abs`, `round`, `first`, `last`, `nth`, `join`, `sort`, `unique`, `get`, `values`, `keys`, `pairs`, and `group_by`. Cassiopeia replaces Tera's `get` with its own, listed under [Cassiopeia filters](#cassiopeia-filters). Tera's [filter reference](https://keats.github.io/tera/#built-in-filters) describes each one. A filter's arguments are named, as `pat` in `{{ codes | split(pat=' ') }}`.

## Built-in tests

A test checks a value, in a condition as `{% if value is <test> %}`, or as the whole expression, which gives a boolean (see [Keep a value's type](#keep-a-values-type)). Tera 2.4 has these built-in tests: `string`, `number`, `map`, `bool`, `array`, `integer`, `float`, `none`, `iterable`, `defined`, `undefined`, `odd`, `even`, `divisible_by`, `starting_with`, `ending_with`, and `containing`. A test's arguments are named too, as in `{% if k is starting_with(pat='Zeit-') %}`. Tera's [test reference](https://keats.github.io/tera/#built-in-tests) describes each one.

## Built-in functions

Tera 2.4 has two built-in functions: `range(end=..., start=..., step_by=...)`, which gives a list of integers, and `throw(message=...)`, which fails the template with `message`. Tera's [function reference](https://keats.github.io/tera/#built-in-functions) describes both.

Beside these built-ins, Cassiopeia adds the [Cassiopeia filters](#cassiopeia-filters) and [Cassiopeia functions](#cassiopeia-functions), and enables the parts of Tera's contributed set listed under [Additional filters, functions, and tests](#additional-filters-functions-and-tests).

## Coming from Tera 1

Tera 2 changed a few things a Tera 1 template relies on:

- There is no `filter`, `map`, or `concat` filter. A [list comprehension](https://keats.github.io/tera/#list-comprehension) replaces `map` and `filter`: `{{ [s.code for s in stations] }}` gives the `code` of every station, and `{{ [x for x in items if x.line == 'U1'] }}` keeps the items on line `U1`. [Spread](https://keats.github.io/tera/#spread) replaces `concat`: `{{ [...a, ...b] }}` gives the items of `a` followed by those of `b`. As the whole expression, each keeps its type (see [Keep a value's type](#keep-a-values-type)).
- `+` adds numbers only, so `{{ a + b }}` over two lists fails the template. Join lists with spread.
- `unique` takes no arguments and ignores any it is given, so Tera 1's `attribute` and `case_sensitive` change nothing: it keeps the first of each equal value, and `a` and `A` are different values.
- A test's arguments are named. `{% if k is starting_with(pat='Zeit-') %}` works, and Tera 1's positional `{% if k is starting_with('Zeit-') %}` stops the mapping from loading with an error that says the template `is not valid template syntax` at a column. Run with `-v` to see Tera's reason, `Found string but expected identifier.`

## Cassiopeia filters

Cassiopeia adds these filters to the built-in set.

| Filter | Effect |
| --- | --- |
| `cefact_unit` | Translate a unit notation into the UN/CEFACT code that `unitCode` holds. `temperature: { value: "{{ t }}", as: "number", unitCode: "{{ unit \| cefact_unit }}" }`. A text such as `µg/m³`, `ug/m3`, `https://qudt.org/vocab/unit/MicroGM-PER-M3`, or `microgram per cubic metre` becomes `GQ`. A SensorThings `unitOfMeasurement` object is read through its `definition`, then its `symbol`, then its `name`, and the first that resolves gives the code. A text that resolves to no code is written unchanged, and so is an object's `symbol`, else its `name`, else its `definition`, when none of them resolves. Null yields nothing. A number, boolean, or array fails the template. See [Unit codes](#unit-codes). |
| `ascii_id` | Clean a value into an identifier segment exactly as a format v4 `identity.entityName` is cleaned, so an identifier keeps the segment a format v4 mapping minted from the same value. `{{ name \| ascii_id }}`. See [Identifier segments](#identifier-segments). |
| `as_string`, `as_number`, `as_integer`, `as_boolean`, `as_json`, `as_array`, `as_object`, `as_iri`, `as_urn`, `as_geometry` | Read a value the way the matching transformation reads it, with the same result and the same warning: `as_number` as `float` does, `as_integer` as `integer` does, and so on. `{{ t \| as_number }} °C`. See [Reading filters](#reading-filters). |
| `as_datetime(format=..., timezone=...)`, `as_date(format=...)`, `as_time(format=..., timezone=...)` | Read a value as a `DateTime`, `Date`, or `Time`, as a `valueType` of that name reads it, optionally in a stated format and zone, and write it in the form ETSI GS CIM 009 v1.9.1 clause 4.6.3 gives. `{{ t \| as_datetime(format='%d.%m.%Y, %H:%M', timezone='Europe/Vienna') }}`. See [Time filters](#time-filters). |
| `clean` | Fold every run of whitespace to a single space and trim the ends. `{{ name \| clean }}`. |
| `get(key=..., default=...)` | Read `key` from a map value. It returns the entry, `default` if given, or nothing when the key is absent. Unlike Tera's built-in `get`, a missing key does not cause an error. |
| `json_decode` | A format v4 filter: a format v5 template that calls it, after a `\|` or as a `{% filter json_decode %}` block, does not load, and the error names `as_json`. Parse a JSON string into a structured value the template can index and iterate, the decode counterpart of `json_encode`. `{{ cast \| json_decode \| first \| get(key='id') }}`. As the whole expression, it gives the decoded value itself, which `transformation: "object"` or `"array"` keeps, as do a `ListProperty` and a `JsonProperty` with no transformation. To read a whole field that holds JSON text, name the `json`, `object`, or `array` transformation instead, or declare a `JsonProperty`, which reads it with none. A non-string passes through unchanged, and empty text yields nothing. A non-empty, malformed string fails the template, so the attribute is dropped with a warning. `as_json` decodes the same way, but counts malformed text under `extractor-json-text-unreadable`, as the `json` transformation does. |
| `date_shift(by=..., seconds=..., format=...)` | Move a time by `by`, an ISO 8601 duration such as `PT1H`, or `-P1D` for a negative one, or by `seconds`, a whole number of either sign, and write it in `format`: `{{ now() \| date_shift(by='PT1H') }}` is an hour after the fetch. Give exactly one of `by` and `seconds`. The time is read as a `valueType` of `DateTime` reads one (see [Read dates and times](mapping.md#read-dates-and-times)), so RFC 9557 text, an epoch as a number or as text, read by its magnitude, and every other spelling read there can be shifted. A time without an offset, such as `2026-04-03T22:00:20`, cannot: append a `Z` to read it as UTC, as in `{{ (t ~ 'Z') \| date_shift(by='PT1H') }}`. The shift is applied in UTC, so `P1D` is 24 hours and `P1M` follows the UTC calendar. `format` is a strftime pattern, as for [`date`](#the-date-filter), and defaults to `%Y-%m-%dT%H:%M:%SZ`, which drops a fraction of a second. A call with neither `by` nor `seconds`, with both, with a literal `by` that is no ISO 8601 duration, or with a literal `seconds` that is no whole number stops the mapping from loading. A time it cannot read, or a `by` or `seconds` read from the record that is not valid, fails the template, and `-v` quotes the value. |
| `date_subtract_seconds(seconds=..., format=...)` | A format v4 filter: a format v5 template that calls it does not load, and the error names `date_shift`, which `mapping migrate` writes in its place, as `date_shift(seconds=-N)` for `date_subtract_seconds(seconds=N)`. Shift a timestamp backwards by `seconds` and format it. `seconds` defaults to 0, and `format` defaults to `%Y-%m-%dT%H:%M:%SZ`. The input may be an epoch number or a textual date-time. |
| `tokens` | Split a value into a list of identifiers exactly as a format v4 `ListRelationship` splits its `source`. `{{ codes \| tokens }}`. See [Tokens](#tokens). |
| `uri_segment` | Encode a value exactly as a [URI template](#uri-templates) encodes a value it inserts into its literal text, so a URI built in one expression names the entity a URI template identifies. `{{ 'urn:ngsi-ld:Station:' ~ (id \| uri_segment) }}`. See [URI segments](#uri-segments). |
| `percent_decode` | Turn percent-encoded text back into the text it encodes, for a source whose producers encode text before storing it: `{{ name \| percent_decode }}` over `Sensor%20%3CA%3E` gives `Sensor <A>`. See [Percent-decoding](#percent-decoding). |
| `language_map(language=...)` | Build the `languageMap` of a `LanguageProperty` from text in the language `language` names, from a list of `{ text, language }` objects, or from a language map. `languageMap: "{{ name \| language_map(language=lang) }}"`. See [Language maps](#language-maps). |

### Identifier segments

`ascii_id` applies the cleaning a format v4 `identity.entityName` gets before it becomes the `<name>` of `urn:ngsi-ld:<Type>:<name>`. A format v5 `id` encodes each value it inserts instead (see [URI templates](#uri-templates)), so `ascii_id` is what keeps a cleaned segment, as in `id: "urn:ngsi-ld:Station:{{ name | ascii_id }}"`. A `datasetId`, a Property that holds another entity's URN, or an IRI a mapping builds from the same field then names the same segment, as in `urn:ngsi-ld:Dataset:{{ name | ascii_id }}`.

- Text that is all ASCII keeps only `A`-`Z`, `a`-`z`, `0`-`9`, `-`, and `_`. Every other character is dropped.
- Other text is transliterated to ASCII, normalized, and filtered the same way.
- Text with no letter or digit left gives empty text, as an identity gives no entity for it.
- A value that is not text is cleaned as its JSON text, as an identity cleans it.

| Input | Output |
| --- | --- |
| `E7W` | `E7W` |
| `E 7/W` | `E7W` |
| `München Hbf` | `MunchenHbf` |
| `A—B` | `A--B` |
| `-a`, `_7_` | `-a`, `_7_` |
| `-`, `—`, `!?`, `_` | empty |
| the number `1.5`, the boolean `true` | `15`, `true` |

### Tokens

`tokens` applies the splitting a format v4 `ListRelationship` gives its `source`, so an `objectList`, a `ListProperty`'s `valueList`, an `each`, or any other template reads a list the same way.

- Text is split on runs of whitespace and commas, and blank tokens are dropped.
- An array contributes its items: a text item is split the same way, a number gives its text, a nested array its own items, and a null, boolean, or object item nothing.
- A number gives its text as one token.
- Text with no token in it, such as `" , "`, gives an empty list.

| Input | Output |
| --- | --- |
| `"744 777"` | `["744", "777"]` |
| `"744,777"`, `" 744 ,, 777 "` | `["744", "777"]` |
| `["a b", "c"]` | `["a", "b", "c"]` |
| `["744", 320, null, true]` | `["744", "320"]` |
| `" , "` | `[]` |

A `ListProperty` declaring `valueList: "{{ codes | tokens }}"` over `744 777, 320` writes `["744", "777", "320"]`.

As a plain reference, `{{ code | ascii_id }}` and `{{ codes | tokens }}` resolve to nothing, with no warning, when the field is missing, null, or empty, as a plain reference does. Inside a template Tera evaluates, such as `{{ code | ascii_id | lower }}`, Tera's rules apply: a missing field fails the template, and the hint names it, while null gives empty text or an empty list.

### URI segments

`uri_segment` encodes one value exactly as a [URI template](#uri-templates) encodes a value it inserts into its literal text, so a value the filter encodes and the same value inserted into a URI template give one text. A whole expression is used as written, which makes the filter the way to build a URI from a list of values, such as one relationship target for each id in a list, or one `datasetId` from a group of ids, that names the entity whose `id` a URI template writes. It takes no argument:

~~~text
{{ id | uri_segment }}
{{ 'urn:ngsi-ld:Station:' ~ (id | uri_segment) }}
{{ [ 'urn:ngsi-ld:Station:' ~ (s | uri_segment) for s in station_ids ] }}
~~~

- Text is used as it is. A number is its JSON text, such as `7` or `2.5`.
- A boolean, an array, or an object fails the template, as inserting one into a URI template does. The failure costs what a template failure costs where the template sits (see [When a template fails](#when-a-template-fails)): on a `Property` value it drops the attribute under `extractor-template-unresolvable`, and `-v` names the shape that was given.
- `null` gives nothing, as it does for `cefact_unit`. Empty text gives empty text.

The text is normalized to Unicode normalization form C, so composed and decomposed spellings of one character give one result. Every byte of its UTF-8 form is then percent-encoded, written with uppercase hexadecimal digits (RFC 3986 section 2.1), except the characters that RFC 3986 section 3.3 admits unencoded in a path segment as `pchar`:

| Left as they are | RFC 3986 |
| --- | --- |
| `A` to `Z`, `a` to `z`, `0` to `9`, `-`, `.`, `_`, `~` | Section 2.3, unreserved characters |
| `!`, `$`, `&`, `'`, `(`, `)`, `*`, `+`, `,`, `;`, `=` | Section 2.2, sub-delimiters |
| `:`, `@` | Section 3.3, `pchar` |

Every other byte is encoded, among them the space (`%20`), `"` (`%22`), `#` (`%23`), `%` (`%25`), `/` (`%2F`), `<` (`%3C`), `>` (`%3E`), `?` (`%3F`), `[` (`%5B`), `\` (`%5C`), `]` (`%5D`), `^` (`%5E`), `` ` `` (`%60`), `{` (`%7B`), `|` (`%7C`), `}` (`%7D`), and every byte of a non-ASCII character. So the result never adds a path segment, a query, or a fragment, never forms a percent-encoding by accident, and never holds a character a URN's namespace-specific string cannot (RFC 8141).

| Value | Result |
| --- | --- |
| `A-17` | `A-17` |
| `A 17` | `A%2017` |
| `A/17` | `A%2F17` |
| `München` | `M%C3%BCnchen` |
| `é` as U+00E9, and `e` followed by U+0301 | `%C3%A9` for both |
| `50%` | `50%25` |
| `a:b` | `a:b` |
| `x?y#z` | `x%3Fy%23z` |
| the number `7`, the number `2.5` | `7`, `2.5` |

As the whole expression, `{{ id | uri_segment }}` is a plain reference, as `{{ id | ascii_id }}` is: over a record with no `id`, with a null `id`, or with empty text, it resolves to nothing, with no warning. Inside a larger Tera expression, the filter follows Tera's rules, so `{{ 'urn:ngsi-ld:Station:' ~ (id | uri_segment) }}` over a record with no `id` fails to render, and the hint names `id`.

The filter returns ordinary text, which is not exempt from encoding, so what happens to it follows the rule of [URI templates](#uri-templates) for the template it sits in:

| Template | Record | Gives |
| --- | --- | --- |
| `urn:ngsi-ld:Station:{{ id }}` | `id` is `A/17` | `urn:ngsi-ld:Station:A%2F17` |
| `{{ 'urn:ngsi-ld:Station:' ~ (id \| uri_segment) }}` | `id` is `A/17` | `urn:ngsi-ld:Station:A%2F17`: a whole expression is used as written, so nothing encodes it again |
| `urn:ngsi-ld:Station:{{ id \| uri_segment }}` | `id` is `A/17` | `urn:ngsi-ld:Station:A%252F17`: a value inserted into literal text is encoded, `%` included |
| `urn:ngsi-ld:Station:{{ id \| uri_segment \| safe }}` | `id` is `A/17` | `urn:ngsi-ld:Station:A%2F17`: `safe` inserts the text without encoding |
| `urn:ngsi-ld:Dataset:T:{{ system }}:{{ [ t \| uri_segment for t in type_ids \| sort ] \| join(sep='/') \| safe }}` | `system` is `A B`, `type_ids` is `["b/1", "a"]` | `urn:ngsi-ld:Dataset:T:A%20B:a/b%2F1`: each id is encoded, the sorted ids are joined with a `/` that stays a separator, and `safe` keeps the join from being encoded again |
| The same template without `\| safe` | the same | `urn:ngsi-ld:Dataset:T:A%20B:a%2Fb%252F1` |

The rendered text is then checked as for any URI template: an `id`, an `object`, or a `datasetId` must be an absolute URI, and one whose scheme is `urn` must be a URN in its normal form. `{{ id | uri_segment }}` alone as an `object` over `A/17` gives `A%2F17`, which is no absolute URI, so the target is left out with an `expander-object-not-a-uri` warning.

Tera's `urlencode` and `urlencode_strict` (see [Additional filters, functions, and tests](#additional-filters-functions-and-tests)) encode other characters than a URI template does, and neither normalizes: `urlencode` keeps `/` and encodes `:`, `@`, and the sub-delimiters, and `urlencode_strict` also encodes `-`, `.`, `_`, and `~`. A link built with either names a different URI than the `id` a URI template writes for the same value, whenever the value holds a character that needs encoding.

### Percent-decoding

Some sources hold text that its producer percent-encoded before storing it, so a device called `Sensor <A>` is stored, and served, as `Sensor%20%3CA%3E`. An NGSI-v2 context broker is the common case: Orion refuses characters such as `<`, `>`, and `=` in an attribute's value, and its documentation tells producers to encode them first. `percent_decode` turns such text back into the text it encodes, so the entity Cassiopeia writes holds the value its provider meant, which NGSI-LD keeps as it was sent (ETSI GS CIM 009 v1.9.1 clause 4.6.4). It takes no argument:

~~~text
{{ name | percent_decode }}
{{ attributes.name.value | percent_decode }}
~~~

- Text is decoded as described below.
- `null` gives nothing, as it does for `cefact_unit`. Empty text gives empty text.
- A number, a boolean, an array, or an object fails the template: the filter reads text. The failure costs what a template failure costs where the template sits (see [When a template fails](#when-a-template-fails)): on a `Property` value it drops the attribute under `extractor-template-unresolvable`, and `-v` names the shape that was given.

Every `%` followed by two hexadecimal digits, of either case, is replaced by the byte the digits name (RFC 3986 section 2.1). The bytes that result, together with the bytes that were never encoded, are read as UTF-8.

- A `%` that is not followed by two hexadecimal digits is kept as it is.
- The text is decoded once, so `%2541` gives `%41`, not `A`.
- `+` stays `+`: it is not read as a space. A `+` stands for a space only in form encoding, which is another convention, and reading it as a space would corrupt every value that holds one.
- The decoded text is not normalized, so it keeps the characters its producer encoded, as they were.
- Bytes that are no UTF-8 fail the template at the same cost as a value that is no text, and `-v` names `percent_decode` and quotes the text.

| Value | Result |
| --- | --- |
| `Sensor%20%3CA%3E` | `Sensor <A>` |
| `Espa%C3%B1a` | `España` |
| `espa%c3%b1a` | `españa` |
| `Sensor B` | `Sensor B` |
| `a+b` | `a+b` |
| `100%` | `100%` |
| `50%zz` | `50%zz` |
| `%4` | `%4` |
| `%2541` | `%41` |
| `%FF` | The template fails: the bytes are no UTF-8 |

As the whole expression, `{{ name | percent_decode }}` is a plain reference, as `{{ id | ascii_id }}` is: over a record with no `name`, with a null `name`, or with empty text, it resolves to nothing, with no warning. Inside a larger Tera expression, the filter follows Tera's rules, so `{{ 'Device ' ~ (name | percent_decode) }}` over a record with no `name` fails to render, and the hint names `name`.

Whether a source's values are encoded is a convention of its producers. Cassiopeia cannot tell `50%25` written by a producer that encodes from the same five characters written by one that does not, so it decodes only where a template asks. The filter reads text, so a structured value is not decoded as a whole: decode each member a template reads.

### Language maps

A `LanguageProperty` holds its text as a `languageMap`, an object of language tag to text (ETSI GS CIM 009 v1.9.1 clause 4.5.18, Table 5.2.32-1). The object form of a `languageMap` takes literal keys (see [LanguageProperty](mapping.md#languageproperty)), and so does a Tera map literal, so neither can write a text under a language the record names. `language_map` builds the map from such a source, whether it writes each text as a list of `{ text, language }` objects, as GBFS v3 writes every name and description (GBFS "Field Types", Localized String), or writes plain text and names its language elsewhere, as GBFS v2 names it in the `language` of `system_information`. It is the whole template of a `languageMap`:

~~~json5
name: { type: "LanguageProperty", languageMap: "{{ name | language_map }}" },
label: { type: "LanguageProperty", languageMap: "{{ label | language_map(language=lang) }}" },
~~~

It takes one value, and one optional argument, `language`, which names the language of a text:

| Input | Result |
| --- | --- |
| Text, with `language='en'` | `{"en": "Center"}` for the text `Center` |
| Text, without `language` | `{"@none": "Center"}` |
| A list of objects that each have a `text` and a `language` | A map of each `language` to its `text`: `[{"text":"Center","language":"en"},{"text":"Središče","language":"sl"}]` gives `{"en":"Center","sl":"Središče"}` |
| The same, with a language named twice | A language named twice holds the list of its texts, in the order of the list: `[{"text":"A","language":"en"},{"text":"B","language":"en"}]` gives `{"en":["A","B"]}` |
| A list item without a `language` | The item goes under `@none`: `[{"text":"A"}]` gives `{"@none":"A"}` |
| A list item that is no object | The item is its own text in no language: `["Center","Zentrum"]` gives `{"@none":["Center","Zentrum"]}` |
| A list item whose `text` is missing, `null`, or blank | Nothing for that item: `[{"language":"en"},{"text":"B","language":"sl"}]` gives `{"sl":"B"}` |
| An object | The object, unchanged: `{"en":"Center"}` gives `{"en":"Center"}` |
| Missing, `null`, blank text, an empty list, a list no item of which gives a text | Nothing |
| A number or a boolean | The template fails |

- The keys of the map are the `language` values as the list writes them, and the map keeps the order in which each language first appears. A `language` that is missing, `null`, or blank names no language, so its text goes under `@none`; one that is no text is written as its JSON text.
- `language` applies to a text. For a list and for an object it has no effect. Written as a field reference, as in `language=lang` or `language=system.language`, it is read from the record, and a field the record does not have, or holds as `null` or blank text, names no language, so the text goes under `@none`.
- The filter does not check that a key is a language tag, nor that a text is text. It builds the map, and the reader of `languageMap` decides what to keep, as [LanguageProperty](mapping.md#languageproperty) says: a key that is neither an IETF RFC 5646 language tag nor `@none` (clause 4.5.18.2), and a value that is neither text nor a list of text, are left out, and a value that leaves no entry drops the attribute under `extractor-language-map-misshapen`. So `[{"text":"A","language":"not a tag"}]` as a `languageMap` leaves the attribute out under `extractor-language-map-misshapen`, and `[{"text":"A","language":"en"},{"text":"B","language":"not a tag"}]` writes `{"en":"A"}`.
- A number or a boolean fails the template. The failure costs what a template failure costs where the template sits (see [When a template fails](#when-a-template-fails)): on a `languageMap` it drops the attribute under `extractor-template-unresolvable`, and `-v` names the shape that was given.
- As the whole expression, `{{ name | language_map }}`, with or without `language`, is a plain reference (see [Read the record](#read-the-record)): over a record with no `name`, with a `null` `name`, with blank text, or with `[]`, it resolves to nothing, with no warning, and the attribute is left out. Inside a larger Tera expression the filter follows Tera's rules for a missing field: the template fails to render over a record with no `name`, and the hint names `name`.
- The filter raises no diagnostic code of its own.

With `name` holding `[{"text":"Center","language":"en"},{"text":"Središče","language":"sl"}]`, `name: { type: "LanguageProperty", languageMap: "{{ name | language_map }}" }` writes, in the normalized representation:

~~~json
{ "type": "LanguageProperty", "languageMap": { "en": "Center", "sl": "Središče" } }
~~~

### Reading filters

A reading reads a declaration's whole value: `as: "number"` reads `"21,5"` as `21.5`, and `as: "boolean"` reads `"yes"` as `true`. A reading filter reads one value inside a template the same way, before the template goes on with it: one expression of a composite, as in `{{ t | as_number }} °C`, the condition of a tag, as in `{% if open | as_boolean %}`, or each item of a list a filter produced. Each filter runs the reader of its reading, with the same results and the same warnings.

| Filter | Reads | Warns under |
| --- | --- | --- |
| `as_string` | Text as it is; a number or boolean as its text, a float in its shortest decimal form, such as `3` or `10000000000000000`, where a template inserts `3.0` or `1e16`; an array or object as its compact JSON text. The reader of `string`. | `extractor-null-dropped`, for a `null` left out of an array or object |
| `as_number` | A JSON number; a boolean as `1` or `0`; decimal text with `.` or `,`, trimmed and with one pair of surrounding quotes removed. The reader of `float`. | `extractor-number-unreadable` |
| `as_integer` | Integer text, trimmed and with one pair of surrounding quotes removed; a fraction, as a number or as text with `.` or `,`, truncated toward zero; a boolean as `0` or `1`; 64-bit range. The reader of `integer`. | `extractor-number-unreadable` |
| `as_boolean` | `true`, `yes`, `on`, `1` and `false`, `no`, `off`, `0` in any case; a number as true unless zero. The reader of `boolean`. | `extractor-boolean-unreadable` |
| `as_json` | Text as the JSON it encodes; a value that is not text as it is. The reader of `json`. | `extractor-json-text-unreadable` |
| `as_array` | Its parts gathered into one array: an array contributes its items, JSON array text its decoded items, a null or blank part nothing. The reader of `array`. | `extractor-null-dropped`; `extractor-value-only-null` when nothing but `null` was in it |
| `as_object` | A JSON object, or text that reads as one. The reader of `object`. | `extractor-object-misshapen` |
| `as_iri` | An absolute IRI (RFC 3987), trimmed, written in its normal form. The reader of `iri`. | `extractor-iri-unreadable` |
| `as_urn` | A URN (RFC 8141), trimmed, written in its normal form. The reader of `urn`. | `extractor-urn-unreadable` |
| `as_geometry` | A GeoJSON geometry, as an object or as its JSON text. The reader of `geometry`. | `extractor-geometry-unreadable`, or the code a `geometry` transformation counts a geometry it cannot hold under |

- **Lists.** `as_number`, `as_integer`, `as_boolean`, `as_iri`, and `as_urn` read an array item by item, as a `ListProperty` declaring that transformation reads its items: `{{ stops | split(pat=',') | as_integer }}` gives an array of integers. A blank item is left out, and a `null` item is left out under `extractor-null-dropped`. The other filters read an array as the table says.
- **Unreadable values.** A value the filter cannot read fails the template, so it costs what a template failure costs where the template sits (see [When a template fails](#when-a-template-fails)). The run warns under the reader's code, quoting the value, instead of `extractor-template-unresolvable`.
- **Absent values.** A plain reference followed only by reading filters, such as `{{ t | as_number }}`, resolves to nothing, with no warning, when the field is missing or null, as the plain reference alone does. Empty text is read as the matching transformation reads it: `as_string` keeps it, and every other filter gives nothing. A filter that reads nothing in a chain, as `as_integer` reads nothing in blank text, makes the whole reference give nothing, so `{{ t | as_integer | ascii_id }}` over blank text gives nothing rather than empty text. The empty text `as_string` keeps is a value of a whole `source` and of one item of a list-form `source`; joined into text with other parts, as in `Station-{{ t | as_string }}`, it still makes the template give nothing, as an empty field does. A reading filter inside a larger Tera expression follows Tera's rules, so `{{ (t + 1) | as_number }}` over a record with no `t` fails to render. The filter itself reads a field the record does not have as nothing, as its transformation reads a missing value, so `{% if open | as_boolean %}open{% else %}closed{% endif %}` over a record with no `open` gives `closed`, without a warning.
- **The declaration still reads the result.** As for any template whose whole output is one expression (see [Keep a value's type](#keep-a-values-type)), the declaration's `as`, or its type's default, then reads what the filter gave. A `Property` or `ListProperty` without `as` keeps what the filter gave as it is. In format v4, the declaration's `transformation` reads it instead, and a `Property` without one writes a number or a boolean as its text.
- **Nulls.** A null a reading filter leaves out is counted under `extractor-null-dropped` for the attribute whose template ran the filter, once each time the filter runs, so a template that reads the same value twice, as a guard and then as the expression it guards, counts its nulls twice. A null left out of an identity, a scope, a relationship target, or an `expiresAt` or `observedAt` template is not counted, since no attribute holds it.
- **No arguments.** A reading filter takes no arguments, as `ascii_id`, `tokens`, `uri_segment`, and `percent_decode` take none. A filter given one, as in `{{ t | as_integer(base=2) }}`, is rendered by Tera and fails the template. The [time filters](#time-filters) are the exception: they take a `format`, and all but `as_date` a `timezone`.
- **`json_decode` keeps working in format v4.** A format v5 mapping that calls `json_decode` is refused, and `as_json` replaces it: it is the reading-filter form of the same decoding. It differs only in that malformed text is counted under `extractor-json-text-unreadable`, where `json_decode` counts it under `extractor-template-unresolvable`.

| Template | Record | Gives |
| --- | --- | --- |
| `{{ t \| as_number }}` | `t` is `"21,5"` | `21.5` |
| `{{ t \| as_integer }}` | `t` is `"7.9"` | `7` |
| `{{ t \| as_boolean }}` | `t` is `"Yes"` | `true` |
| `{{ t \| as_string }}` | `t` is `""` | `""` |
| `{{ t \| as_number }}` | no `t`, or `t` is `""` | nothing |
| `{{ t \| as_number }} °C` | `t` is `"21,5"` | `"21.5 °C"` |
| `{{ t \| as_number }} °C` | `t` is `5` | `"5.0 °C"` |
| `{% if open \| as_boolean %}open{% else %}closed{% endif %}` | `open` is `"no"` | `"closed"` |
| `{{ s \| split(pat=',') \| as_integer }}` | `s` is `"5,12"` | `[5, 12]` |
| `{{ payload \| as_json }}` | `payload` is `"{\"a\":1}"` or `{"a": 1}` | `{"a": 1}` |
| `{{ t \| as_integer }}` | `t` is `"abc"` | fails, under `extractor-number-unreadable` |

### Time filters

`as_datetime`, `as_date`, and `as_time` read a value as a time, each with the reader of the `valueType` of its name (see [Read dates and times](mapping.md#read-dates-and-times)), and write it in the form clause 4.6.3 gives. They join the reading filters: a null or blank value gives nothing, an array is read item by item, and a value that does not read fails the template under `extractor-timestamp-unreadable`, quoting the value. Each takes two optional arguments, which make a source's own spelling and zone readable:

~~~json5
no2: {
    value: "{{ this['NO2'] }}",
    as: "number",
    observedAt: "{{ this['Zeit-NO2 MESZ'] | as_datetime(format='%d.%m.%Y, %H:%M', timezone='Europe/Vienna') }}",
},
~~~

| Filter | Writes | Arguments |
| --- | --- | --- |
| `as_datetime` | A `DateTime` in UTC, such as `2026-11-06T21:30:00Z` | `format`, `timezone` |
| `as_date` | A `Date`, such as `2026-11-06` | `format` |
| `as_time` | A `Time` in UTC, such as `21:30:00Z` | `format`, `timezone` |

- **Without arguments,** each filter reads every spelling its `valueType` reads.
- **`format`** is the format the value is written in, not the one it is written out in, which is always the form the table gives. It uses the strftime syntax the [`date`](#the-date-filter) filter writes with, such as `%d.%m.%Y, %H:%M`. With a `format`, only that format is tried, so `2026-11-06 22:30` is unreadable under `%d.%m.%Y, %H:%M`. A number is read as the digits it is written with, so `20261106` reads under `%Y%m%d`. A format that reads no time of day reads midnight, and a format that reads no part of a date reads a time of day alone, which only `as_time` writes.
- **`timezone`** is an IANA time zone name, such as `Europe/Vienna` or `UTC`. It applies to a value written without an offset or zone of its own, a date and time with a `T` and no zone, such as `2026-11-06T22:30`, included: without a zone, such a value is unreadable, while a space-separated one, such as `2026-11-06 22:30`, reads as UTC. A local time is resolved through the zone's rules, summer time included, as a bracketed zone without an offset is: a time the change to summer time skips is moved on by the length of the gap, so `29.03.2026, 02:30` in Vienna is `2026-03-29T01:30:00Z`, and a time the change back passes twice takes the earlier offset, so `25.10.2026, 02:30` is `2026-10-25T00:30:00Z`. A value with its own offset or zone keeps it. A zone's offset depends on the date, so `as_time` applies `timezone` only to a value that holds a date, and a time alone, such as `22:30`, is unreadable under one. `as_date` takes no `timezone`: a date is the day a time is written on, whatever its zone.
- **The input's zone.** A CSV input may state the zone every time without one is written in, as [`dialect.timezone`](manifest.md#csv-dialect). A time filter without a `timezone` of its own reads in that zone; `timezone='UTC'` reads a time without a zone as UTC there.
- **`24:00`** is the end of its day, so `06.11.2026, 24:00` in Vienna is `2026-11-07T00:00` local time, `2026-11-06T23:00:00Z` (ISO 8601:2004 clause 4.2.3). This holds wherever a time is read, with or without a `format`. Any other time past `24:00`, such as `24:30`, is unreadable.
- **Checked when the mapping loads.** A `format` or `timezone` written as a literal is checked when the mapping loads: an unknown zone, a format the strftime syntax does not parse, or an argument the filter does not take, such as `timezone` for `as_date`, stops the mapping, naming the template. One read from the record, as in `timezone=zone`, is checked per value, and an unknown zone or an unparsable format makes that value unreadable. Zone names are those of the IANA Time Zone Database, from the copy Cassiopeia bundles.
- **In a qualifier.** A value that does not read in an attribute's `observedAt` or `expiresAt` costs the attribute that qualifier alone: the attribute is written without it, under `transform-observed-at-unreadable` or `transform-expires-at-unreadable`. In an entity's `expiresAt`, the entity is written without it, under `expander-expires-at-unreadable`. Everywhere else, the declaration holding the template is dropped under `extractor-timestamp-unreadable`.

| Template | Record | Gives |
| --- | --- | --- |
| `{{ t \| as_datetime(format='%d.%m.%Y, %H:%M', timezone='Europe/Vienna') }}` | `t` is `"06.11.2026, 22:30"` | `"2026-11-06T21:30:00Z"` |
| the same | `t` is `"06.07.2026, 22:30"` | `"2026-07-06T20:30:00Z"`, under summer time |
| the same | `t` is `"06.11.2026, 24:00"` | `"2026-11-06T23:00:00Z"` |
| the same | `t` is `"06.11.2026, 24:30"` or `"2026-11-06 22:30"` | fails, under `extractor-timestamp-unreadable` |
| `{{ t \| as_datetime(timezone='Europe/Vienna') }}` | `t` is `"2026-11-06 22:30:00"` or `"2026-11-06T22:30"` | `"2026-11-06T21:30:00Z"` |
| the same | `t` is `"2026-11-06T22:30:00+00:00"` | `"2026-11-06T22:30:00Z"` |
| `{{ t \| as_time(timezone='Europe/Vienna') }}` | `t` is `"2026-11-06 22:30:00"` | `"21:30:00Z"` |
| `{{ t \| as_time(format='%H:%M', timezone='Europe/Vienna') }}` | `t` is `"22:30"` | fails, under `extractor-timestamp-unreadable` |
| `{{ d \| as_date(format='%d.%m.%Y') }}` | `d` is `"06.11.2026"` | `"2026-11-06"` |

### Unit codes

NGSI-LD records the unit of a `Property` value as a UN/CEFACT Recommendation No. 20 common code in `unitCode` (ETSI GS CIM 009 v1.9.1 clause 4.5.2): `GQ` for microgram per cubic metre, `CEL` for degree Celsius. Sources rarely send one, so `cefact_unit` reads the notation a source does send and tries it, in order, as:

1. a QUDT unit IRI, over `http` or `https`, with or without a trailing `/`;
2. a symbol, UCUM code, or UDUNITS code, such as `µg/m³`, `ug.m-3`, or `degC`;
3. a unit name, such as `microgram per cubic metre` or `Degree Celsius`;
4. a Recommendation No. 20 code, such as `GQ`.

Symbols and codes are case-sensitive, since `Mm` is the megametre and `mm` the millimetre. Spellings that differ only in characters with no meaning of their own are one notation: the micro sign, the Greek mu, and the `u` UCUM writes; `m³`, `m^3`, and `m3`; a middle dot and the `.` UCUM multiplies with. Names ignore ASCII case, and surrounding whitespace is ignored.

The notations come from Recommendation No. 20 itself, which gives a name to every code and a symbol to most, and from the QUDT unit vocabulary, which gives the IRI, symbols, UCUM and UDUNITS codes, and English labels of each unit that carries a Recommendation No. 20 code. Where QUDT gives a unit the code of a different unit, Cassiopeia reads it with the right code or with none. A notation that names more than one unit in common use, such as `kt` (knot or kilotonne) or `st` (stere or stone), resolves to no code rather than to a guess. A code current in the latest revision of Recommendation No. 20 is preferred. A deprecated code, which the recommendation still lists but not for new data, is written only for a unit that has no current code, such as the hectare (`HAR`) or the millimetre of mercury (`HN`). A deleted code is never written.

A notation that resolves to no code reaches `unitCode` unchanged. It is no code there either, so the attribute is written without `unitCode`, and the run warns under the `transform-unit-code-unknown` code, naming the attribute and the text.

`cassiopeia sensorthings readings` shows the code the filter gives each unit a SensorThings server uses, before a mapping is written (see [Listing a server's readings](source-formats.md#listing-a-servers-readings)).

### Math filters

Cassiopeia adds mathematical filters for deriving a target quantity from the numbers a source stores. Each filter takes the one piped value, which may be a number or the numeric string carried by a text source:

| Filter | Result |
| --- | --- |
| `sqrt`, `cbrt` | Square root, cube root. |
| `sign` | `-1`, `0`, or `1` by the value's sign. |
| `exp`, `ln`, `log10`, `log2` | The exponential and the natural, base-10, and base-2 logarithms. |
| `floor`, `ceil`, `trunc` | Round toward negative infinity, toward positive infinity, and toward zero. |
| `sin`, `cos`, `tan` | Circular functions of an angle in radians. |
| `asin`, `acos`, `atan` | Inverse circular functions, returning radians. |
| `radians`, `degrees` | Convert degrees to radians and back. |

## Cassiopeia functions

A function takes named arguments: `{{ function(arg=..., ...) }}`. Every numeric argument may be a number or a numeric string.

| Function | Result |
| --- | --- |
| `dms_point(value=...)` | Parse a labelled degrees-minutes-seconds coordinate pair into a GeoJSON `Point` in `[longitude, latitude]` order. For example, `dms_point(value="27°59′17″N 86°55′30″E")`. The result is the Point's JSON text, which a `point` transformation reads. |
| `geohash(lat=..., lon=..., precision=...)` | Encode a latitude and longitude into a geohash string. `precision` defaults to 9. |

### Geometry functions

These reach the same conversion lattice as a GeoProperty's [`geometry` block](mapping.md#convert-between-geometry-types) for a geometry that must be produced inside a structure a `transformation` cannot reach. Each takes the source geometry as `value`, either as a GeoJSON geometry object or as its JSON text. If `value` is missing, null, or empty, or the source cannot satisfy the conversion, the function yields nothing and the surrounding attribute is dropped. A misconfigured call, such as an unknown type or conversion or a `value` that is not a geometry, fails the template: the attribute is dropped with a warning (see [When a template fails](#when-a-template-fails)).

As the whole expression, `geo_convert`, `geo_centroid`, and `geo_bbox` give a GeoJSON object that a `GeoProperty` reads as it is, as in `location: { type: "GeoProperty", value: "{{ geo_centroid(value=geometry) }}" }`.

| Function | Result |
| --- | --- |
| `geo_convert(value=..., to=..., using=...)` | Convert a geometry to the type `to` names, using the same tokens a `transformation` does. `using` names a conversion from the same vocabulary as the `geometry.convert` field and may be omitted for lossless conversions. For example, `geo_convert(value=geometry, to="point", using="point-on-surface")`. |
| `geo_centroid(value=...)` | The geometry's centroid, as a `Point`. |
| `geo_bbox(value=...)` | The geometry's bounding box, as a rectangular `Polygon`. |
| `geo_area(value=...)` | The area the geometry encloses, in square metres, measured geodesically. A geometry below dimension two measures zero. |
| `geo_length(value=...)` | The length of the geometry, in metres, measured geodesically. A curve measures its own length, a surface its perimeter. |

### Math functions

| Function | Result |
| --- | --- |
| `hypot(x=..., y=...)` | The vector magnitude, `sqrt(x^2 + y^2)`. |
| `clamp(value=..., min=..., max=...)` | `value` constrained to the closed interval `[min, max]`. |
| `map_range(value=..., in_min=..., in_max=..., out_min=..., out_max=...)` | `value` rescaled linearly from one span onto another. |
| `atan2(y=..., x=...)` | The angle in radians of the point `(x, y)`, using both signs for the quadrant. |
| `pi()`, `tau()`, `e()` | The constants pi, tau (two pi), and Euler's number. |
| `bearing(east=..., north=..., convention=...)` | A compass bearing in degrees clockwise from north for an east/north vector. |
| `wind_speed(u=..., v=...)` | Wind speed from its eastward and northward components. This is an alias of `hypot`. |
| `wind_direction(u=..., v=...)` | Meteorological wind direction from the same components. This is an alias of `bearing` with its `from` convention. |

The `bearing` `convention` argument chooses which direction the bearing names: `"from"` (the default, the meteorological convention, where the vector comes from) or `"to"` (where it points). A vector pointing due east reads `90` under `"to"` and `270` under `"from"`. This is the difference between reporting wind by the direction it blows from and a current by the direction it flows to.

## Additional filters, functions, and tests

Cassiopeia also enables the following parts of Tera's contributed set.

Filters: `b64_encode`, `b64_decode`, `date`, `filesize_format`, `format`, `json_encode`, `regex_replace`, `shuffle`, `slug`, `spaceless`, `striptags`, `urlencode`, `urlencode_strict`.

Functions: `get_random`, `now`.

Tests, used in a condition as `{% if value is <test> %}`: `after`, `before`, `matching`.

`matching` takes a regular expression as `pat` and holds when the value is text the expression finds a match in, as in `{% if path is matching(pat='^/[A-Za-z]') %}`. Anchor the expression with `^` and `$` to test the whole text. It follows the syntax of the [`regex`](https://docs.rs/regex/latest/regex/#syntax) crate. A value that is no text, a missing field included, fails the template, so test a field that may be absent first: `{% if path and path is matching(pat='^/[A-Za-z]') %}`.

Tera's [contributed set](https://github.com/Keats/tera/tree/master/tera-contrib) describes each of these in detail.

### The `date` filter

`date` writes a time as text in a pattern the mapping states. It is how a time inside a structured value, such as the `start` of an object, is written in a known form, since a `valueType` reads only a whole value (see [Read dates and times](mapping.md#read-dates-and-times)):

~~~text
{{ t | date(format='%Y-%m-%dT%H:%M:%SZ', timezone='UTC') }}
~~~

This gives `2026-11-26T10:00:00Z` for `t` holding the number `1795687200`, the text `2026-11-26T11:00:00+01:00`, or the text `2026-11-26T10:00:00Z`.

| Argument | Effect |
| --- | --- |
| `format` | A strftime pattern, from the [jiff pattern table](https://docs.rs/jiff/0.2/jiff/fmt/strtime/index.html#conversion-specifications). Without it, the pattern is `%Y-%m-%d`, so `{{ t \| date }}` gives `2026-11-26` for `1795687200`. `%S` writes whole seconds, so `2019-07-04T13:33:03.969Z` gives `2019-07-04T13:33:03Z` under the pattern above. |
| `timezone` | A time zone name, such as `UTC` or `Europe/Ljubljana`. A time with an offset is converted into the zone, summer time included: with `format='%Y-%m-%d %H:%M'` and `Europe/Ljubljana`, `2026-11-26T10:00:00Z` gives `2026-11-26 11:00` and `2026-07-01T10:00:00Z` gives `2026-07-01 12:00`. A time without an offset is read in the zone, not converted into it, so `2026-11-26T10:00:00` gives `10:00` under `format='%H:%M'`. |
| `locale` | A language, such as `fr`, to write the names of months and days in. It takes a pattern of [Unicode UTS 35](https://unicode.org/reports/tr35/tr35-dates.html#Date_Field_Symbol_Table) in `format`, not a strftime one: `{{ t \| date(format='d MMMM y', locale='fr') }}` gives `24 août 2026` for `2026-08-24`. Tera's contributed set describes it further. |

Without `timezone`, a time with an offset keeps it, so `{{ t | date(format='%Y-%m-%d %H:%M %z') }}` gives `2026-11-26 11:00 +0100` for `2026-11-26T11:00:00+01:00`, and a time without an offset is read in UTC.

`date` reads these values:

- A whole number, as POSIX seconds: `1795687200` is `2026-11-26T10:00:00Z`.
- Text in RFC 3339, such as `2026-11-26T11:00:00+01:00` or `2026-11-26T10:00:00Z`, or in RFC 9557, such as `2026-11-26T11:00:00+01:00[Europe/Ljubljana]`.
- Text holding a date and time without an offset, such as `2026-11-26T10:00:00`, or a date, such as `2026-11-26`, read as its midnight.

Any other value fails the template, and the attribute is dropped under `extractor-template-unresolvable` (see [When a template fails](#when-a-template-fails)). That covers the text of an epoch, such as `"1795687200"`, a number of milliseconds, such as `1795687200000`, a fractional number, text in another spelling, such as `yesterday` or `26.11.2026`, a `null`, and a missing field. An unknown `timezone`, a `format` jiff cannot read, a `locale` without a `format`, and a `locale` with a strftime pattern fail it the same way. Run with `-v` to see Tera's reason, which quotes the text `date` could not read. Read the text of an epoch through `as_integer` first: `{{ t | as_integer | date(format='%Y-%m-%dT%H:%M:%SZ', timezone='UTC') }}` gives `2026-11-26T10:00:00Z` for `"1795687200"`. Guard a field that may be absent: `{% if t %}{{ t | date }}{% endif %}` gives no value over a record without `t`, so the attribute is left out without a warning.

`date` writes a time and does not shift it; `date_shift` shifts one (see [Cassiopeia filters](#cassiopeia-filters)). It reads fewer spellings than a `valueType` of `DateTime`, which also reads ISO 8601 basic offsets, space-separated stamps, `d/m/Y` dates, and epochs in milliseconds or nanoseconds (see [Read dates and times](mapping.md#read-dates-and-times)). Tera's own filters are listed under [Built-in filters](#built-in-filters).

### The `before` and `after` tests

`a is before(other=b)` holds when `a` is an earlier instant than `b`, and `a is after(other=b)` when it is a later one. With `inclusive=true`, the same instant passes too; without it, `inclusive` is `false`. Each side is read as `date` reads a value, and the two are compared as instants, whatever offset each is written with:

~~~text
{% if a is before(other=b) %}open{% else %}closed{% endif %}
~~~

With `a` holding `2026-11-26T11:00:00+01:00` and `b` holding `2026-11-26T10:30:00Z`, `a` is before `b`, since the instants are 10:00:00Z and 10:30:00Z. With `b` holding `2026-11-26T10:00:00Z`, the two are the same instant, so neither test holds unless it names `inclusive=true`. A number of POSIX seconds compares with text, and a time without an offset is read in UTC. As the whole expression, `{{ a is before(other=b) }}` gives a boolean.

A side that `date` cannot read fails the template, a missing field included. Guard a field that may be absent: `{% if a and a is before(other=b) %}…{% else %}…{% endif %}` takes the `else` branch over a record without `a`, without a warning. Tera's own tests are listed under [Built-in tests](#built-in-tests).

## When a computation has no answer

A math filter or function whose result is not a finite number resolves to nothing. When that computation is the whole expression, Cassiopeia omits the attribute without a warning, just as it would omit a missing field. The rest of the entity is unaffected. This covers the square root of a negative, the logarithm of zero, an inverse sine outside `[-1, 1]`, a `map_range` over a zero-width input span, and any other computation that produces `NaN` or infinity.

This is distinct from a misconfigured input. A math helper given a value that is not a number at all, such as a word where a number was expected, returns an error rather than producing null. The template fails, and the attribute is dropped with a warning (see [When a template fails](#when-a-template-fails)). An out-of-domain number drops one attribute silently. A field that was never numeric is a mapping mistake, so it is reported.

## When a template fails

A template can fail in two places: when Cassiopeia loads the mapping, or when it renders the template for one record.

### At load time

Cassiopeia checks every template when it loads the mapping, before it reads any input. A template that cannot work for any record stops the run. The error names the mapping file and where the template sits (`identity.entityName`, `scope`, `observedAt`, or an attribute), then says what to change. An attribute's template under `properties` is named by its path from the top-level attribute, such as `hasLeadActor.castSize`, and one under `mappings` as a member, such as `address[city]`, so two attributes that both declare an `accuracy` stay apart. A template that fails at render time is named the same way. A compile error looks like this:

~~~text
× The attribute `code` template in the mapping document at 'maps/thing.json5' cannot be compiled
  ╰─ `{{` opened at column 9 of `Station-{{ id` is never closed: close it with `}}`
~~~

Run with `-v` to add Tera's own message, which gives the column in your template where Tera stopped.

Cassiopeia rejects a template at load time for any of these:

- A `{{`, `{%`, or `{#`, or a `{% raw %}` block, that is never closed.
- A block such as `{% if %}` or `{% for %}` without its end tag.
- A filter, function, or test Cassiopeia does not know. When a known name is close, the message suggests it.
- Two names joined by a hyphen with no space, inside `{{ }}` or `{% %}`. Tera would read `station-id` as `station - id`, so the message offers both spellings. A hyphen in quoted text, outside the delimiters, or inside `{% raw %}` is fine.
- A non-ASCII name inside an expression or a tag. The message gives the `this['…']` spelling.
- Any other syntax Tera cannot parse.

For those cases, the second line of the error reads like this:

~~~text
`{{` opened at column 9 of `Station-{{ id` is never closed: close it with `}}`
`{% if %}` opened at column 1 of `{% if n %}{{ n + 1 }}` is never closed: add `{% endif %}`
Unknown filter `uper` in `{{ name | uper }}`: did you mean `upper`?
`station-id` in `{{ station-id }}` is ambiguous: write `this['station-id']` to read the field, or `station - id` to subtract
`čas` in `{{ čas | upper }}` is not a name Tera can read: write `this['čas']` to read the field
`{{ a b }}` is not valid template syntax at column 6
~~~

### At render time

A template can also fail for one record, typically because a field it needs is missing or null. That costs only the attribute the template belongs to. Cassiopeia omits the attribute and still writes the rest of the entity. A failure in an attribute's `properties`, nested `mappings`, or language entries drops the whole attribute, and a relationship whose `properties` fail is removed rather than written without them.

The run warns once per attribute and code, however many entities lost it. The warning names the template's location, the first entity that lost the attribute, and a hint:

~~~text
! The attribute `sum` template in the mapping document at 'maps/thing.json5' could not be resolved for `urn:ngsi-ld:Thing:T-b`, so attribute `sum` was dropped; the entity itself was kept
  ╰─ `{{ n + 1 }}` reads `n`, which this record does not have: guard it with `{% if n %}…{% endif %}` or default it with `n | default(value=…)`
~~~

A nested field is named by its path, down to the first part the record does not have: `{{ address.street.name }}` over a record whose `address` has no `street` names `address.street`, since a default on that part is one Tera accepts, where one on the whole path fails on the same missing `street`; a guard may name either. For a field that is present but null, the hint asks for `boolean=true`, because `default` on its own replaces only a missing field:

~~~text
`{{ code | split(pat=' ') }}` reads `code`, which is null in this record: guard it with `{% if code %}…{% endif %}` or default it with `code | default(value=…, boolean=true)`
~~~

Any other failure reads `` `…` failed to render ``. Run with `-v` to see Tera's reason and how many entities lost the attribute. The run summary counts these warnings under `extractor-template-unresolvable`.

A value a [reading filter](#reading-filters) cannot read fails its template at the same cost, but the warning is counted under the code the matching transformation's refusal is counted under, such as `extractor-number-unreadable`, wherever the template sits, and its hint quotes the value:

~~~text
! The attribute `count` template in the mapping document at 'maps/thing.json5' could not be resolved for `urn:ngsi-ld:Thing:T-a`, so attribute `count` was dropped; the entity itself was kept
  ├─ `{{ c | as_integer }}` could not read the value it was given
  ╰─ `abc` is not an integer
~~~

A relationship's `source`, or the identity of the synthetic entity it declares, that fails for a record costs only that link and that synthetic entity. The entity is still written, and the warning is counted under `expander-relationship-unresolvable`. A template that names the entity itself fails differently: there is no entity without an ID, so when `identity.entityName` or a `scope` template fails for a record, Cassiopeia does not write that entity and warns, counted under `expander-id-unresolvable` for the identity and `expander-scope-unresolvable` for the scope. An entity `expiresAt` template that fails keeps the entity from being written the same way, counted under `expander-expires-at-unresolvable`. Such a failure costs only the entity whose template failed. The other entities of the record, the main entity or the synthetic entities it declares, are still written, and a link to an entity that is not written is left out. When the main entity is not written, a synthetic entity's identity or relationship `source` that fails has no link to cost, so it keeps that synthetic entity from being written under `expander-id-unresolvable`. See [Emit a related entity](mapping-v4.md#emit-a-related-entity).

To keep a field that can be absent from failing the template, guard it or give it a default:

~~~text
{% if n %}{{ n + 1 }}{% endif %}
{{ n | default(value=0) + 1 }}
{{ code | default(value='', boolean=true) | upper }}
~~~

A guard that skips the expression gives no value, so the attribute is omitted without a warning.

## Next steps

- [Choosing a data model](data-models.md): choose the entity type and `@context` your mapping targets.
- [Write a mapping](mapping.md#more-filters-and-functions): see where these expressions are used.
- [Tera documentation](https://keats.github.io/tera/): read the base template language documentation.

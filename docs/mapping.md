# Write a mapping

A mapping answers one question: what should one input record become? It is a JSON5-compatible document that names the entities a record produces and, for each, its identifier, its type, and the NGSI-LD attributes it carries, written in the shape the entity takes.

A mapping does not describe where the input comes from or where the output goes. Run one directly from the command line, or put it in a manifest when you want to repeat or schedule the work. The manifest is optional, but it packages the mapping with its inputs and run settings.

This page describes mapping format v5, which a document declaring `version: "v5"` is read as. A document declaring `version: "v4"` is read as format v4, which [Write a mapping in format v4](mapping-v4.md) describes; one run can mix mappings of both formats. `cassiopeia mapping migrate` converts a format v4 mapping into format v5; see [Migrate a mapping to format v5](mapping-migration.md). Format v4 is deprecated; see [Mapping format support](mapping-format-support.md).

## Start with the result

Suppose a source produces records with this shape:

~~~json
{
    "station_id": 7,
    "t": "21.5",
    "time": "2026-11-12 08:05:00",
    "device_id": "D 1"
}
~~~

This mapping turns each record into a weather observation:

~~~json5
{
    version: "v5",
    entities: {
        station: {
            id: "urn:ngsi-ld:WeatherObserved:Station-{{ station_id }}",
            type: "WeatherObserved",
            temperature: {
                value: "{{ t }}",
                as: "number",
                observedAt: "{{ time }}",
                unitCode: "CEL",
            },
            refDevice: {
                type: "Relationship",
                object: "urn:ngsi-ld:Device:{{ device_id }}",
                objectType: "Device",
            },
        },
    },
}
~~~

The record becomes this entity, in the normalized representation:

~~~json
{
    "id": "urn:ngsi-ld:WeatherObserved:Station-7",
    "type": "WeatherObserved",
    "temperature": {
        "type": "Property",
        "value": 21.5,
        "observedAt": "2026-11-12T08:05:00Z",
        "unitCode": "CEL"
    },
    "refDevice": {
        "type": "Relationship",
        "object": "urn:ngsi-ld:Device:D%201",
        "objectType": "Device"
    }
}
~~~

An entity template is written the way the entity is: `id`, `type`, and the attributes side by side, each attribute with the members ETSI GS CIM 009 v1.9.1 gives it. Templates sit where the values go. `as: "number"` reads the text `21.5` as a number, `observedAt` is read as a date and time and written in UTC, and the space in `D 1` is percent-encoded, because a value inserted into an identifier never changes its structure (see [Choose the entity identity](#choose-the-entity-identity)).

Cassiopeia applies the mapping once to each record. If the source contains several records, it resolves the resulting fragments into entities.

When several records of one mapping resolve to the same entity, Cassiopeia keeps one record for the mapping, by a rule that depends on whether the mapping is temporal. A mapping without `observedAt` merges its records field by field: a field that only some of the records hold is taken from them, a field that is `null` in a record counts as one the record does not hold, and a field the records disagree on keeps the value of the first record in the source that holds it, the others are discarded, and the run reports `resolver-records-merged`. What an attribute reads of `ids` and `item` (see [Link the entities of a record](#link-the-entities-of-a-record)) is what its own record gave, so it merges by the same rule, and a disagreement is named by the path the attribute reads it through, such as `ids.operator` or `item.code`. A field that only the objects of a `ListRelationship`, or of a `Relationship` declared with an array of objects, read is no disagreement, since their objects are joined and none is discarded; a `Relationship` declared with one object keeps the object of the first record only, so what its object reads, of the record or through `ids` and `item`, is. When several inputs of the manifest share the mapping, a field their records disagree on keeps the value of the first input in the manifest that holds it, and within that input of its first record that holds it, whichever input the run finishes reading first; the warning counts the records of every input, and an item of an `each` counts as a record of its own, so several items of one record that resolve to one entity count as several. When several mappings contribute to the same entity and declare an attribute of the same name, the attribute is taken whole from the first mapping in the manifest whose record gives it a value, with that mapping's declaration and sub-attributes, and the other mappings' declarations of that name add nothing to it; inputs that read one mapping file with different `vars` count as separate mappings here, and a relationship keeps the objects every mapping gives it, with the declaration and sub-attributes of the first mapping that declares it. A temporal mapping keeps each attribute from the record with its latest `observedAt`, as ETSI GS CIM 009 v1.9.1 clause 4.5.5.3 resolves an attribute observed several times, and each attribute without an `observedAt` of its own from the newest record, the one whose latest `observedAt` over all its attributes and sub-attributes is the latest; of two records that name the same time, the one later in the source is kept. The instances of a [multi-attribute](#carry-several-instances-under-one-name) are ranked one by one, each by its own `observedAt`, and an attribute's sub-attributes are kept with it. A declaration whose `datasetId` is a template can name a different instance in each record, so each `datasetId` its records name is ranked as an instance of its own (see [Carry several instances under one name](#carry-several-instances-under-one-name)). A record whose value for an attribute is missing still takes part: when it is the latest, the attribute is left out, as it is from that record. Times are compared as the instants they name, read as a `DateTime` value is read (see [Read dates and times](#read-dates-and-times)) and converted to UTC. A record whose `observedAt` is missing, does not read as a time, or fails to render ranks below every record whose `observedAt` reads. Both rules follow the order of the inputs in the manifest, then the order in which each input lists its records, so every run over the same inputs keeps the same values, whichever entity store it uses. A relationship that has an `observedAt` of its own, or sits beneath an attribute that does, is ranked with that attribute and keeps the objects of the record it is kept from, so its objects and its `observedAt` always come from one record, and one whose `datasetId` is a template keeps, for each `datasetId` its records name, the objects of the record that instance is kept from; the objects the records give any other relationship are joined in the order of the source instead of ranked (see [Relationship](#relationship) and [ListRelationship](#listrelationship)). A run that keeps the whole series merges nothing: each observation keeps the objects its own record gives a relationship that has an `observedAt` of its own or sits beneath an attribute that does, and a relationship without `observedAt` joins the objects of every record as above (see [Temporal output](output.md#temporal-output)).

## The document shape

JSON5 is the recommended format for mapping files. Comments can explain an unusual source field or modeling decision, trailing commas make edits and diffs less error-prone, and unquoted keys reduce visual noise. Cassiopeia also accepts strict JSON, which is a subset of JSON5. Use the `.json5` extension for mappings that use JSON5 features.

A document has exactly two top-level keys:

| Key | Value |
| --- | --- |
| `version` | `"v5"`. Cassiopeia reads this key first and reads the rest of the document as the format it names: `v4` or `v5`. A document that names another version, or none, does not load, and the error names both versions Cassiopeia reads. |
| `entities` | An object from entity label to entity template, with at least one entry. Every entity template is applied to every record. |

Any other top-level key stops the mapping from loading, naming the key. So does a key declared twice in one object at any depth, such as an entity label or an attribute name, since only one of the two could be read.

An entity label names one entity template inside the document. It is an ASCII letter followed by ASCII letters, digits, and underscores, such as `station` or `aircraft_models`, and it is never written to an entity. Entities are produced in the order their labels are declared, and a load error names a declaration by its label and path, such as `station.temperature.accuracy`.

An entity template holds these keys:

| Key | Required | Value |
| --- | --- | --- |
| `each` | no | A template whose value is the list the template produces one entity per item of (see [Produce one entity per item](#produce-one-entity-per-item)). |
| `id` | yes | A URI template naming the entity (see [Choose the entity identity](#choose-the-entity-identity)). |
| `dataModel` | no | A qualified Smart Data Model identifier, or an array of them (see [Bind a Smart Data Model](#bind-a-smart-data-model)). |
| `type` | yes, unless `dataModel` is declared | A type name, an IRI, or an array of them (see [Name the entity type](#name-the-entity-type)). |
| `scope` | no | A template, or an array of templates (see [Assign scopes](#assign-scopes)). |
| `expiresAt` | no | A template read as a date and time (see [Set an expiry](#set-an-expiry)). |
| any other key | no | An attribute declaration, or an array of them (see [Map an attribute](#map-an-attribute)). |

Input paths, output destinations, validation policy, schedules, the `@context` mode, and a custom JSON Schema do not belong in this document. Set them on the command line or in a manifest. The Smart Data Models an entity template follows do belong here, since they select the schemas its entities are checked against and, in the `default` context mode, the `@context` they are written with (see [Bind a Smart Data Model](#bind-a-smart-data-model)).

A template that reads `let` or `request` does not load, since format v5 reserves those names (see [Template namespaces](templates.md#template-namespaces)).

Several entity templates in one document each produce their own entity from every record, and each reads the identifiers the record gives the others (see [Link the entities of a record](#link-the-entities-of-a-record)). An entity whose `id` resolves to nothing for a record is not produced, and the run warns under `expander-id-absent`, once per entity template; the record's other entities are produced.

## Choose the entity identity

`id` is a URI template: its value is the entity's identifier, which must be an absolute URI (ETSI GS CIM 009 v1.9.1 clause 4.5.1). A URI whose scheme is `urn` must also be a URN, and is written in its normal form, so `URN:NGSI-LD:Device:7` and `urn:ngsi-ld:Device:7` name one entity. Every other URI is written as it renders, so `https://data.example.org/stations/7` is an identifier too.

~~~json5
// Literal text and expressions: each inserted value is encoded.
id: "urn:ngsi-ld:WeatherObserved:Station-{{ station_id }}",

// A field that already holds the whole identifier, used as written.
id: "{{ uri }}",
~~~

A URI template takes one of four forms, literal text, one whole expression, literal text with expressions, and raw insertion with the `safe` filter, and a value inserted into literal text is percent-encoded so that it never adds a path segment, a query, or a fragment. [URI templates](templates.md#uri-templates) describes the forms and the encoding rule.

| Situation | Result |
| --- | --- |
| A field the template reads is missing, null, or empty, or a template with tags renders nothing | The entity is not produced for the record, under `expander-id-absent`. The record's other entities are. |
| The rendered text is no absolute URI, or a `urn:` URI that is no URN | The entity is not produced, under `expander-id-not-a-uri`. |
| A value inserted into the template is a boolean, an array, or an object, or a value read whole is no text | The entity is not produced, under `expander-uri-value-not-text`. A number inserted into literal text is its text, such as `7`, `2.5`, `3.0` or `1e16`; read whole, it is no text. |
| The template fails to render | The entity is not produced, under `expander-id-unresolvable`. |

A literal `id` that is no absolute URI, or literal text around expressions that holds a character a URI cannot, such as a space, stops the mapping from loading.

Entities whose identifiers are equal are one entity, whether they come from one record, several records, or several mappings. An entity that entity templates of different `type` or `dataModel` give is of every type they declare, each once, in the order the templates first contribute to it (ETSI GS CIM 009 v1.9.1 clause 4.16), and follows every model they name (see [Name the entity type](#name-the-entity-type)). The run reports `resolver-types-joined` once for each such set of templates, naming one id they gave and counting the others, so an id that two kinds of entity share by mistake does not go unnoticed.

## Name the entity type

`type` names the entity's type (ETSI GS CIM 009 v1.9.1 clauses 4.5.1 and 4.16). It is written exactly as declared and holds no template:

~~~json5
type: "WeatherObserved",
type: "https://smartdatamodels.org/dataModel.Weather/WeatherObserved",
type: ["Building", "Shop"],
~~~

A name follows the NGSI-LD name grammar, and an IRI is absolute. An entity of one type is written with a string `type`, and an entity of several with an array. A template, an empty array, a type an array names twice, or text that is neither a name nor an IRI stops the mapping from loading.

An entity of several types, whether one template declares them or several templates give its id, is written to files under one file per type set, named after its types joined with `+`. An entity that follows no Smart Data Model is validated against the schema of its first type.

### Bind a Smart Data Model

`dataModel` names the Smart Data Model an entity template follows, or an array of the models it follows, in order:

~~~json5
dataModel: "dataModel.UrbanMobility/GtfsStop",
dataModel: ["dataModel.Building/Building", "dataModel.PointOfInterest/PointOfInterest"],
~~~

Each model is named by its qualified identifier, `dataModel.<Repository>/<Type>`, the repository that publishes it and its name. The repository is what tells two models of one name apart, such as `dataModel.Building/Building` and `dataModel.S4BLDG/Building`, so a name alone, such as `"GtfsStop"`, stops the mapping from loading, and the error shows the qualified form. Smart Data Models names every repository `dataModel.<Subject>`, so a repository written another way, such as `datamodel.Weather/WeatherObserved`, stops the mapping from loading too. A custom type follows no model and needs only `type`. A model need not be in a catalog Cassiopeia has downloaded for the mapping to load: `dataModel.Nope/Gauge` loads, and its entities find no schema and no `@context`.

A template that declares `dataModel` and no `type` is of the types its models describe, which are their names, in order and each once:

| `dataModel` | Entity `type` |
| --- | --- |
| `"dataModel.UrbanMobility/GtfsStop"` | `"GtfsStop"` |
| `["dataModel.Building/Building", "dataModel.PointOfInterest/PointOfInterest"]` | `["Building", "PointOfInterest"]` |
| `["dataModel.Building/Building", "dataModel.S4BLDG/Building"]` | `"Building"` |

A template that declares both keeps its `type` as declared, and that `type` names the type of every model: either the model's name or the IRI the model is published at, `https://smartdatamodels.org/<Repository>/<Type>`. So `type: "WeatherObserved"`, `type: "https://smartdatamodels.org/dataModel.Weather/WeatherObserved"`, and `type: ["Station", "WeatherObserved"]` each load beside `dataModel.Weather/WeatherObserved`, while `type: "Station"` stops the mapping from loading at `type`. The model's `@context` maps its name to that IRI, so an entity of any other type would not mean what the model describes (ETSI GS CIM 009 v1.9.1 clause 4.5.1). A template that declares neither key stops the mapping from loading, since every entity has a type.

Each entity template's models are its own, so two templates that write the same `type` under different models, such as a `Building` of `dataModel.Building/Building` and one of `dataModel.S4BLDG/Building`, are each checked against their own model's schema (see [Where schemas come from](validation.md#where-schemas-come-from)) and, in the `default` context mode, each written with their own model's `@context` (see [Deliver `@context`](output.md#deliver-context)). An entity both templates give is checked against both schemas and written with both contexts, in the order the templates contribute to it. `dataModel` is never written to an entity: what a template writes is the same with or without it, except for its `@context`.

`dataModel` is a directive of the entity template, so no attribute takes its name, and an attribute declaration in its place stops the mapping from loading. An empty array, a model named twice, and a value that is no text stop it from loading too.

## Assign scopes

A scope puts the entity into a hierarchy, such as a location or an organization, that consumers can filter on with `scopeQ`. Declare it in the entity template, next to `id`:

~~~json5
station: {
    id: "urn:ngsi-ld:Station:{{ station_id }}",
    type: "Station",
    scope: ["/{{ country }}", "/{{ city }}"],
},
~~~

`scope` keeps every rule of format v4 (see [Assign scopes](mapping-v4.md#assign-scopes) there): a template that reads a list whole gives one scope per item, each scope is one or more `/`-separated levels, each a Unicode letter followed by Unicode letters, numbers, and underscores (ETSI GS CIM 009 v1.9.1 clause 4.18), the NGSI-LD Null is refused, a template of literal text and plain references that reads a missing, null, or empty field gives no scope, a scope that is no legal scope keeps the entity from being written under `expander-scope-unreadable`, a scope template that fails to render keeps it from being written under `expander-scope-unresolvable`, and scopes from several records or mappings are merged as a union, deduplicated and sorted. A scope that keeps an entity from being written costs only that entity; the record's other entities are written.

A field that may hold text that is no legal scope, such as the root path `/` or a path with a level that starts with a digit, is written behind a test of its shape. Read as it is, such text keeps the entity from being written under `expander-scope-unreadable`. Behind the test, the scope template renders nothing for it, and a scope template that renders nothing gives no scope, so the entity is written without one:

~~~json5
scope: "{% if entity.servicePath and entity.servicePath is matching(pat='^(/[A-Za-z][A-Za-z0-9_]*)+$') %}{{ entity.servicePath }}{% endif %}",
~~~

This gives the scope `/Madrid/Stations` for `entity.servicePath` holding `/Madrid/Stations`, and no scope for `/`, for `/2026/Stations`, or for a record without the field. The pattern admits the levels of ASCII letters, digits, and `_` that start with a letter, which are legal scope levels; [`matching`](templates.md#additional-filters-functions-and-tests) describes the test.

## Set an expiry

An `expiresAt` on the entity marks the instant after which the entity ceases to hold (ETSI GS CIM 009 v1.9.1 clause 4.22). Declare it in the entity template, reading the field that says when the record lapses:

~~~json5
ticket: {
    id: "urn:ngsi-ld:Ticket:{{ ticket_id }}",
    type: "Ticket",
    expiresAt: "{{ valid_until }}",
},
~~~

The value is read as a `DateTime` is (see [Read dates and times](#read-dates-and-times)). It keeps every rule of format v4 (see [Set an expiry](mapping-v4.md#set-an-expiry) there): an absent value gives no `expiresAt`, text that reads as no instant costs the entity its expiry under `expander-expires-at-unreadable`, a template that fails to render keeps the entity from being written under `expander-expires-at-unresolvable`, and the simplified representation leaves the member out.

## Link the entities of a record

A record often describes more than one thing: a flight, the organization that operates it, and the aircraft models it uses. Each is an entity template of its own, and a template reads the identifier the record gives another entity as `{{ ids.<label> }}`, so a relationship links to it without repeating its `id`:

~~~json5
{
    version: "v5",
    entities: {
        station: {
            id: "urn:ngsi-ld:Station:{{ station_id }}",
            type: "Station",
            operator: { type: "Relationship", object: "{{ ids.operator }}" },
        },
        operator: {
            id: "urn:ngsi-ld:Organization:{{ operator_id }}",
            type: "Organization",
            operates: { type: "ListRelationship", objectList: "{{ ids.station }}" },
        },
    },
}
~~~

`ids.<label>` holds what the record gives the entity of that label:

| The labelled entity | `ids.<label>` |
| --- | --- |
| has no `each`, and its `id` resolved | its identifier |
| has no `each`, and its `id` resolved to nothing or failed | nothing |
| has `each` | the identifiers of its items, as a list, in item order, without the items whose `id` resolved to nothing; nothing when that leaves none |

- Every template but an `id` and an `each` reads any label, its own included. An `id` or an `each` that reads `ids` does not load, naming the label, and neither does a template that reads a label the document does not declare.
- `object: "{{ ids.operator }}"` is a whole-expression URI template, so the identifier is used as it is, not encoded again (see [URI templates](templates.md#uri-templates)).
- A link to an entity the record does not produce resolves to nothing, so it is left out by the rule of the member that reads it, with no warning of its own: a relationship whose objects all resolve to nothing is left out, and the entity is still written.
- NGSI-LD has a producer link entities by identifier: the `entity` and `entityList` members that hold a related entity inline are written only by a broker answering a linked entity retrieval (ETSI GS CIM 009 v1.9.1 clause 4.5.23.2, Tables 5.2.6-2 and 5.2.37-2).

For each record, Cassiopeia resolves every `each`, then every `id`, gathers the identifiers into `ids`, and then resolves every scope, `expiresAt`, and attribute, which may all read `ids`. An entity whose scope or `expiresAt` keeps it from being written is then left out of `ids`, and the scopes and `expiresAt` of the other entities are resolved again without it, until none leaves a further entity out, so no scope, `expiresAt`, attribute or relationship reads the identifier of an entity that is not written. An entity left out this way stays out. Records that give one identifier merge as records always do (see [Start with the result](#start-with-the-result)), so a `ListRelationship` that several records contribute to, such as `operates` above, joins its objects as a union in the order of the source.

## Produce one entity per item

`each` on an entity template produces one entity per item of a list. Every template of the entity, its `id` included, reads the current item as `{{ item }}`, and an item that is an object by path, such as `{{ item.code }}`; `{{ this }}` is still the whole record:

~~~json5
models: {
    each: "{{ equipment | tokens }}",
    id: "urn:ngsi-ld:AircraftModel:{{ item }}",
    type: "AircraftModel",
    code: { value: "{{ item }}" },
},
~~~

- `each` is a template. An array gives its items, text that reads as a JSON array gives the items it encodes, and any other present value is one item, so text is never split implicitly: split it with a filter such as [`tokens`](templates.md#tokens). A missing, null, or empty value, or an empty array, gives no entity. A `null` item is skipped.
- An `id` can combine the record and the item, as in `urn:ngsi-ld:Sensor:{{ station_id }}-{{ item.ch }}`.
- Two items that give one identifier merge into one entity, as two records do.
- An item whose `id` resolves to nothing is not produced, under `expander-id-absent`; the other items are. An `each` that fails to render produces no entity of that template for the record, under `expander-each-unresolvable`, and the record's other entities are produced.
- A warning about an attribute of such an entity names the item by its position in the list, counted from 1: `models[2].code` is the attribute `code` of the entity the second item produced. A warning about any other format v5 attribute names its entity template the same way, as `flight.delay`.
- No attribute can be named `each`, which is a directive of the entity template, and `each` itself reads neither `item` nor `ids`.

This mapping writes a flight, its operator, and one entity per aircraft model it lists, each to the output of its type:

~~~json5
{
    version: "v5",
    entities: {
        flight: {
            id: "urn:ngsi-ld:Flight:{{ flight_no }}-{{ date }}",
            type: "Flight",
            operator: { type: "Relationship", object: "{{ ids.operator }}", objectType: "Organization" },
            aircraftModels: { type: "ListRelationship", objectList: "{{ ids.models }}", objectType: "AircraftModel" },
        },
        operator: {
            id: "urn:ngsi-ld:Organization:{{ operator_id }}",
            type: "Organization",
            name: { value: "{{ operator_name }}" },
        },
        models: {
            each: "{{ equipment | tokens }}",
            id: "urn:ngsi-ld:AircraftModel:{{ item }}",
            type: "AircraftModel",
            code: { value: "{{ item }}" },
        },
    },
}
~~~

For the record `{ "flight_no": "ZZ 271", "date": "2026-11-12", "operator_id": "ZZ", "operator_name": "Example Air", "equipment": "E95 DH4" }`, it writes four entities:

~~~json
{
    "id": "urn:ngsi-ld:Flight:ZZ%20271-2026-11-12",
    "type": "Flight",
    "operator": { "type": "Relationship", "object": "urn:ngsi-ld:Organization:ZZ", "objectType": "Organization" },
    "aircraftModels": {
        "type": "ListRelationship",
        "objectList": [{ "object": "urn:ngsi-ld:AircraftModel:E95" }, { "object": "urn:ngsi-ld:AircraftModel:DH4" }],
        "objectType": "AircraftModel"
    }
}
~~~

~~~json
{ "id": "urn:ngsi-ld:Organization:ZZ", "type": "Organization", "name": { "type": "Property", "value": "Example Air" } }
~~~

~~~json
{ "id": "urn:ngsi-ld:AircraftModel:E95", "type": "AircraftModel", "code": { "type": "Property", "value": "E95" } }
~~~

~~~json
{ "id": "urn:ngsi-ld:AircraftModel:DH4", "type": "AircraftModel", "code": { "type": "Property", "value": "DH4" } }
~~~

A source whose records describe entities of several types declares one entity template per type: `type` and `objectType` are written as declared, never from a template.

## Map an attribute

Every key of an entity template other than `id`, `type`, `dataModel`, `scope`, `expiresAt`, and `each` declares an attribute. The key is the attribute name, and the value is an attribute declaration object, or an array of them for a [multi-attribute](#carry-several-instances-under-one-name):

~~~json5
temperature: {
    value: "{{ t }}",
    as: "number",
    observedAt: "{{ time }}",
    unitCode: "CEL",
    accuracy: { value: 0.5 },
},
~~~

`type` names the attribute type and defaults to `Property` (ETSI GS CIM 009 v1.9.1 clause 4.5.2). Every other key of a declaration belongs to one of three classes, decided by `type` alone:

| Class | Keys |
| --- | --- |
| Members | The type's value member, `datasetId`, `observedAt`, `expiresAt`, and the members of the type's table in ETSI GS CIM 009 v1.9.1 |
| Directives | `as` and `geometry`, where the type takes them, and `each`, which every type takes: Cassiopeia's own instructions for reading the value, and for giving one instance per item of a list |
| Sub-attributes | Every other key, which declares an attribute of the attribute |

| `type` | Value member | Other members | Directives |
| --- | --- | --- | --- |
| `Property` | `value` | `valueType`, `unitCode` | `as`, `geometry`, `each` |
| `GeoProperty` | `value` | `valueType` | `geometry`, `each` |
| `LanguageProperty` | `languageMap` | `valueType` | `each` |
| `VocabProperty` | `vocab` | `valueType` | `as`, `each` |
| `ListProperty` | `valueList` | `valueType` | `as`, `geometry`, `each` |
| `JsonProperty` | `json` | `valueType` | `as`, `each` |
| `Relationship` | `object` | `objectType` | `each` |
| `ListRelationship` | `objectList` | `objectType` | `each` |

Because every key must fit a class, a misspelled key does not load. A misspelled member, such as `obsevedAt: "{{ time }}"`, is a sub-attribute whose declaration is a string, which no sub-attribute is; a member of another type, such as `unitCode` on a `GeoProperty`, is refused, naming the type's table; and a member that only the system holding the entity writes, such as `createdAt`, `modifiedAt`, `deletedAt`, or `instanceId`, a member only a broker writes, such as `previousValue`, and `ngsildproof` are refused too.

Some names cannot be attribute names: `id`, `type`, `scope`, `expiresAt`, and every term the NGSI-LD core context defines as a non-reified Property, such as `observedAt`, `datasetId`, or `unitCode` (ETSI GS CIM 009 v1.9.1 clause 4.5.1). `each` and `dataModel` are reserved for the entity template. `each` is also a directive of every declaration (see [Carry several instances under one name](#carry-several-instances-under-one-name)), so it names no sub-attribute either, whether it is the entity template's or a declaration's: a key `each` that holds anything but a template, such as `each: { value: 1 }`, stops the mapping from loading, naming the declaration. An attribute named `location`, `observationSpace`, or `operationSpace` must be a `GeoProperty` (ETSI GS CIM 009 v1.9.1 Table 5.2.4-1). `as` and `geometry` are directives only inside a declaration, so an entity can carry an attribute of either name.

### Source values

A value member holds a value declaration, which is one of four things:

| Form | Example | Result |
| --- | --- | --- |
| Template | `"{{ t }}"`, `"Station {{ code }}"` | The rendered template. |
| Literal | `21.5`, `true`, `"CEL"` | The literal, with its JSON type. |
| Object | `{ terminal: "{{ terminal }}", gate: "{{ gate }}" }` | A JSON object whose members are value declarations. |
| Array | `["{{ a }}", "{{ b }}"]` | A JSON array whose items are value declarations. |

A literal keeps its JSON type: `value: 21.5` writes the number `21.5`, and `value: { a: 1 }` writes the object. A `null` literal stops the mapping from loading, because NGSI-LD admits its Null only to delete an attribute (ETSI GS CIM 009 v1.9.1 clause 4.5.0), which a producer of entities never does. So does a literal empty object or array, at any depth, in the value of a `Property`, `GeoProperty`, or `ListProperty`, an empty `languageMap`, and an empty array of texts for one language, since none of them ever gives a value; a `JsonProperty` writes an empty object or array as declared.

Every string in a value position is a template. A string with no template syntax is a literal and renders as itself.

| Template | Example | Result |
| --- | --- | --- |
| Plain reference | `"{{ t }}"` | The field's value, with its JSON type, empty text included. Missing or null: nothing. |
| One expression | `"{{ codes \| split(pat=' ') }}"` | The expression's value, with its JSON type. |
| Literal text and plain references | `"{{ street }} {{ house_number }}"` | Text. If any field it reads is missing, null, or empty: nothing. |
| Any other template | `"{% if open %}available{% else %}closed{% endif %}"` | Text, judged by its output: empty output is nothing. |

A value that resolves to nothing leaves the attribute out, with no warning. A template that fails to render costs only its declaration, with an `extractor-template-unresolvable` warning.

### Build nested values

An object or an array in a value position builds a JSON object or array from value declarations:

~~~json5
address: {
    value: {
        streetAddress: "{{ street }}",
        addressLocality: "{{ city }}",
        geo: { lat: "{{ lat | as_number }}", lon: "{{ lon | as_number }}" },
    },
},
~~~

- An object's keys are JSON member names, not attribute names, so any string is valid, `pt-BR` included.
- A member that resolves to nothing is left out, and an object left with no member is nothing.
- An item that resolves to nothing is left out of an array, and an array left with no item is nothing.
- A member or item takes empty text, an empty object, and an empty array as the value would if it were read whole: on a `Property`, empty text is written as `""`, and an empty object or array is left out. A `JsonProperty` keeps every member and item as built, empty ones included, since NGSI-LD never interprets its payload (ETSI GS CIM 009 v1.9.1 clause 4.5.24.2). A coordinate of a geometry template that resolves to empty text gives no geometry, as a missing one does.
- An array is always a list. It is never text joined from parts: join text with one template, such as `"{{ street }} {{ house_number }}"`.
- A member reads its value with a [reading filter](templates.md#reading-filters), such as `as_number` above, since `as` applies to the whole value.

### More filters and functions

[Templates](templates.md) describes the template language, the filters and functions Cassiopeia adds to it, the names a template reads besides the record's fields, and how a template in a URI position is rendered. Among those filters, `date_shift` moves a time by an ISO 8601 duration or a number of seconds, so `{{ now() | date_shift(by='PT1H') }}` is an hour after the fetch, and `as_datetime`, `as_date`, and `as_time` read a time in a format and zone the template states, so `{{ t | as_datetime(format='%d.%m.%Y, %H:%M', timezone='Europe/Vienna') }}` reads `06.11.2026, 22:30` as `2026-11-06T21:30:00Z`.

## Convert values

Without `as`, a value keeps the JSON type it has: a JSON number stays a number, and CSV text stays text. Each type reads its value member by default as follows:

| Type | Default |
| --- | --- |
| `Property`, `ListProperty` | The value as it is. |
| `GeoProperty` | Read as a geometry. |
| `JsonProperty` | `json`: text decoded as the JSON it encodes, a structured value kept. |
| `LanguageProperty` | Read as a language map. |
| `VocabProperty` | Read as a term, a compact IRI, or an IRI. |
| `Relationship`, `ListRelationship` | Read as URIs. |

`as` names a reading, which turns the value into the value the type admits. Each reading has an `as_*` filter that reads one expression the same way, with the same result and the same warning, so `value: "{{ t }}", as: "number"` and `value: "{{ t | as_number }}"` write the same attribute. The one difference is an array: `as_number`, `as_integer`, `as_boolean`, `as_iri` and `as_urn` read each of its items, as `as` reads each item of a `ListProperty`, while `as` on a `Property` reads the value whole, so `as: "number"` refuses `[1, "2"]`, which `| as_number` reads as `[1.0, 2.0]`. The other filters read an array whole, as `as` does:

| `as` | Filter | Reads | An unusable value warns under |
| --- | --- | --- | --- |
| `string` | `as_string` | Text as it is; a number or boolean as its text, a float in its shortest decimal form, such as `3` or `10000000000000000`, where a template inserts `3.0` or `1e16`; an array or object as its compact JSON text. | never unusable |
| `number` | `as_number` | A JSON number; decimal text with `.` or `,`, trimmed. | `extractor-number-unreadable` |
| `integer` | `as_integer` | Integer text, trimmed; a fraction truncated toward zero; a boolean as `0` or `1`; 64-bit range. | `extractor-number-unreadable` |
| `boolean` | `as_boolean` | `true`, `yes`, `on`, `1` and `false`, `no`, `off`, `0` in any case; a number as true unless zero. | `extractor-boolean-unreadable` |
| `json` | `as_json` | Text as the JSON it encodes; a value that is not text as it is. | `extractor-json-text-unreadable` |
| `array` | `as_array` | Its parts gathered into one array: an array contributes its items, JSON array text its decoded items, a null or blank part nothing. | never unusable |
| `object` | `as_object` | A JSON object, or text that reads as one. | `extractor-object-misshapen` |
| `iri` | `as_iri` | An absolute IRI (RFC 3987), trimmed, written in its normal form. | `extractor-iri-unreadable` |
| `urn` | `as_urn` | A URN (RFC 8141), trimmed, written in its normal form. | `extractor-urn-unreadable` |
| `geometry` | `as_geometry` | A GeoJSON geometry, as an object or its JSON text. | `extractor-geometry-unreadable` |

| Type | `as` admits |
| --- | --- |
| `Property` | every reading |
| `ListProperty` | every reading except `array`, applied to each item |
| `JsonProperty` | `json`, `object`, `array` |
| `VocabProperty` | `iri`, `urn` |
| `GeoProperty`, `LanguageProperty`, `Relationship`, `ListRelationship` | none |

A reading the type does not admit stops the mapping from loading, naming the attribute, the reading, and the readings the type admits.

A missing field, a `null`, an empty array, and an empty object on a `Property` give no value and no warning, so the attribute is left out, and so does blank text under every `as` but `"string"`; read with no `as`, or as a string, blank text is a value. A value that is there but that a reading or the type cannot use drops the attribute, sub-attribute, or instance, keeps the entity, and warns under the code of what was required. A container that held something but is empty once its `null`s are left out, such as `{"maybe": null}`, warns under `extractor-value-only-null`.

NGSI-LD admits no `null` in an entity's values (ETSI GS CIM 009 v1.9.1 clause 4.5.0). On a `Property` and a `ListProperty`, a `null` inside an array or object is left out, and the run warns once per attribute under `extractor-null-dropped`. On a `JsonProperty`, every `null` is kept, since its payload is never interpreted (clause 4.5.24.2). An empty string is a value and is written as `""`, as the attribute's value and as a member or item of one.

`json_decode`, a format v4 filter, is refused in a format v5 template, and the error names `as_json`, which decodes the same way and reports malformed text under `extractor-json-text-unreadable`.

### Read dates and times

A date or time is read through `valueType`, not through `as`:

~~~json5
departureTime: { value: "{{ std }}", valueType: "DateTime" },
~~~

A `valueType` of `DateTime`, `Date`, or `Time`, written as the bare name, as `ngsi-ld:DateTime`, or as the full IRI `https://uri.etsi.org/ngsi-ld/DateTime`, reads the value with the matching reader. The readers accept every spelling the format v4 `datetime`, `date`, and `time` transformations read (see [Convert values](mapping-v4.md#convert-values) there): RFC 3339 text, ISO 8601 basic offsets, space-separated stamps, RFC 9557 bracketed zones, `Y-m-d` and `d/m/Y` dates, bare dates, and Unix epochs in seconds, milliseconds, or nanoseconds. Offsets are applied, the result is UTC, and at most six fractional digits are kept (ETSI GS CIM 009 v1.9.1 clause 4.6.3). A `DateTime` is written as `2026-03-01T11:04:35Z`, a `Date` as `2026-03-01`, and a `Time` as `11:04:35Z`, and `valueType` is written as declared. On a `ListProperty`, every item is read. Text that reads as no date or time drops the attribute under `extractor-timestamp-unreadable`. A time `valueType` beside `as` stops the mapping from loading, since the reader is already implied, and so does a time `valueType` on a `GeoProperty`, `LanguageProperty`, `VocabProperty`, or `JsonProperty`, which hold no time value. Without such a `valueType`, a timestamp is text and is written as text. A `valueType` in another spelling that the run's `@context` expands to a core time IRI, such as a term the context maps to `https://uri.etsi.org/ngsi-ld/DateTime`, is not read as a time: the run stops before any record is read, naming the three spellings that are.

`observedAt` and `expiresAt` are always read as a `DateTime` and declare no `valueType`.

A time written without an offset or zone is read as UTC when it is space-separated, such as `2026-11-06 22:30`, and is unreadable when it is an ISO 8601 date and time with a `T`, such as `2026-11-06T22:30`, which names a local time. A CSV input can state the zone its times are written in as [`dialect.timezone`](manifest.md#csv-dialect), and every reader of a time, `observedAt` and `expiresAt` included, then reads such a time in that zone. A time of `24:00` is the end of its day, the start of the next one. To read a source's own spelling, such as `06.11.2026, 22:30`, or a zone the input does not state, read the value through a [time filter](templates.md#time-filters): `{{ t | as_datetime(format='%d.%m.%Y, %H:%M', timezone='Europe/Vienna') }}`.

## Use NGSI-LD attribute types

The eight attribute types of ETSI GS CIM 009 v1.9.1 are declared by `type`, each with its own value member. [Attribute types](ngsi-ld/attribute-types.md) explains when to choose each one.

### Property

A Property holds a value (ETSI GS CIM 009 v1.9.1 clause 4.5.2, Table 5.2.5-1). Its value member is `value`, read as it is unless `as` names a reading:

~~~json5
name: { value: "{{ name }}" },
capacity: { value: "{{ capacity }}", as: "integer" },
~~~

`unitCode` holds a UN/CEFACT Common Code, as a literal or a template. A `geometry` directive is admitted with `as: "geometry"` only, and converts the geometry as a GeoProperty does.

### Relationship

A Relationship links the entity to other entities (ETSI GS CIM 009 v1.9.1 clause 4.5.3, Table 5.2.6-1). Its `object` is a URI template, or an array of them, and its optional `objectType` names the type of the entity it links to, as `type` names an entity's:

~~~json5
refDevice: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ device_id }}", objectType: "Device" },
servedBy: { type: "Relationship", object: ["urn:ngsi-ld:Line:{{ first }}", "urn:ngsi-ld:Line:{{ second }}"] },
~~~

An `object` is rendered by the rules of [URI templates](templates.md#uri-templates). A single `object` names one entity, so a whole expression whose value is an array is refused there; each element of an `object` array is in a list position, so a whole expression whose value is an array gives one object per item. An object that resolves to nothing is left out with no warning; with none left, the relationship is left out and the entity is still written. A rendered object that is no absolute URI is left out under `expander-object-not-a-uri`, and one into which a boolean, an array, or an object is inserted is left out under `expander-uri-value-not-text`; the other objects, and the entity, are kept. A template that fails to render leaves the relationship out under `expander-relationship-unresolvable`.

A relationship of one object is written with a string `object`, and one of several with an array. When several records resolve to the same entity, a relationship declared with one object keeps the object of the first record in the source that names one, and one declared with an array of objects keeps the objects the records name in the order of the source: an object an earlier record named is left out of a later record's, and one record's own repeats are kept.

### GeoProperty

A GeoProperty holds a GeoJSON geometry (ETSI GS CIM 009 v1.9.1 clause 4.7, Table 5.2.7-1). Its `value` is read as a geometry: a template whose value is a GeoJSON geometry or its JSON text, or a GeoJSON geometry object whose `coordinates` hold templates:

~~~json5
// A geometry the source carries, as an object or as its JSON text.
track: { type: "GeoProperty", value: "{{ track }}" },

// A geometry built from fields.
gate: { type: "GeoProperty", value: { type: "Point", coordinates: ["{{ gate_lon }}", "{{ gate_lat }}"] } },

// Coordinates the source carries as one field.
area: { type: "GeoProperty", value: { type: "Polygon", coordinates: "{{ ring_json }}" } },
~~~

Positions are numbers (RFC 7946 clause 3.1.1), so a coordinate template whose value is text is read as a number, and a `coordinates` template whose value is JSON text is decoded. A position is never written partial: when any member of a GeoJSON geometry template resolves to nothing, such as a coordinate whose field is missing, the template gives no geometry, and the attribute is left out with no warning. A value that is there but spells no geometry drops the attribute under `extractor-geometry-unreadable`, and a position outside WGS 84 drops it under `geometry-coordinates-out-of-range`. A geometry's `bbox` (RFC 7946 clause 5) and its foreign members (clause 6.1) are not written, since a GeoProperty's value is the geometry alone (ETSI GS CIM 009 v1.9.1 clause 4.7.1): they are left out with no warning, whether the geometry comes from the source or from a template.

#### Convert between geometry types

The `geometry` directive sets the type the geometry is written as and how it gets there:

~~~json5
track: { type: "GeoProperty", value: "{{ track }}", geometry: { type: "LineString", convert: "first" } },
~~~

| Key | Values | Default |
| --- | --- | --- |
| `type` | `Point`, `MultiPoint`, `LineString`, `MultiLineString`, `Polygon`, `MultiPolygon` | absent: the geometry keeps the type it has |
| `convert` | `first`, `largest`, `centroid`, `point-on-surface`, `first-vertex`, `bbox-center`, `exterior-ring`, `boundary`, `connect`, `ring`, `convex-hull`, `envelope`, `vertices`, `flatten` | absent: lossless conversions only |
| `winding` | `rfc7946`, `keep` | `rfc7946` |
| `altitude` | `keep`, `drop` | `keep` |

`type` uses the RFC 7946 clause 3.1 spellings. The conversions are those of format v4 (see [Convert between geometry types](mapping-v4.md#convert-between-geometry-types) there): only the six geometry types of ETSI GS CIM 009 v1.9.1 clause 4.7.1 are written, so a `GeometryCollection` is refused unless `convert: "flatten"` folds it; identity, promotion of a geometry to its multi-geometry, and unwrapping of a multi-geometry of one member are automatic; every other conversion needs `convert`, and one that could never produce `type`, such as `largest` toward `Point`, stops the mapping from loading. Rings are closed and wound to the RFC 7946 clause 3.1.6 right-hand rule unless `winding: "keep"`, and the altitude is carried through unless `altitude: "drop"`. A key the directive does not take, or a type spelled another way, stops the mapping from loading.

### LanguageProperty

A LanguageProperty holds one string, or several, per natural language (ETSI GS CIM 009 v1.9.1 clause 4.5.18, Table 5.2.32-1). Its `languageMap` is an object of language tag to template, or a template resolving to the whole map:

~~~json5
name: {
    type: "LanguageProperty",
    languageMap: { en: "{{ name_en }}", "pt-BR": "{{ name_pt }}", "@none": "{{ name }}" },
},
label: { type: "LanguageProperty", languageMap: "{{ labels }}" },
~~~

- A key is an IETF RFC 5646 language tag, or `@none` for text in no particular language (clause 4.5.18.2). A key of the object form that is neither stops the mapping from loading.
- An entry is a string or an array of strings, so an entry template that resolves to a list gives a string array.
- An entry that resolves to nothing or to blank text is left out with no warning. An entry that resolves to anything but text or a list of text is left out with an `extractor-language-map-misshapen` warning.
- In the template form, entries whose key is no language tag, or whose value is no text or list of text, are left out, and a value that is no object, or leaves no entry, drops the attribute under `extractor-language-map-misshapen`.
- With no entry left, the attribute is left out.

When the source names a text's language in its data, as a list of `{ text, language }` objects or as a field beside plain text, build the whole map with the [`language_map`](templates.md#language-maps) filter: `languageMap: "{{ name | language_map }}"` or `languageMap: "{{ name | language_map(language=lang) }}"`.

### VocabProperty

A VocabProperty holds one or more strings the `@context` turns into IRIs (ETSI GS CIM 009 v1.9.1 clause 4.5.20, Table 5.2.35-1). Its `vocab` is a URI template, or an array of them, whose values are terms such as `scheduled`, compact IRIs such as `schema:Flight`, or absolute IRIs:

~~~json5
category: { type: "VocabProperty", vocab: "{{ category }}" },
amenity: { type: "VocabProperty", vocab: "https://wiki.openstreetmap.org/wiki/Tag:amenity={{ amenity }}" },
~~~

- A value is text without whitespace that does not start with `@`. Other text drops the attribute under `extractor-vocab-unreadable`, naming the value, and a boolean, an array, or an object inserted into the template, or a value read whole that is no text, such as a number, drops it under `extractor-uri-value-not-text`.
- A value is written as it resolves, without normalization, since normalizing a compact IRI could change the prefix it names.
- `as: "iri"` admits only an absolute IRI and writes its normal form, and `as: "urn"` admits only a URN. A literal value is read this way when the mapping loads, so `vocab: "HTTP://Example.org:80", as: "iri"` writes `http://example.org/`, and a literal that is not the identifier `as` names stops the mapping from loading.
- `vocab` is a URI position, so a value inserted into literal text is encoded: `amenity=ice cream` gives `amenity=ice%20cream`.
- An array, or a whole-expression template that resolves to a list, gives several values. A value that resolves to nothing is left out, and with none left the attribute is left out.

### ListProperty and JsonProperty

A ListProperty holds an ordered list of values (ETSI GS CIM 009 v1.9.1 clause 4.5.21, Table 5.2.36-1). Its `valueList` is a template resolving to a list, or an array of value declarations:

~~~json5
stopMinutes: { type: "ListProperty", valueList: "{{ stops | split(pat=',') }}", as: "integer" },
legs: { type: "ListProperty", valueList: ["{{ leg1 }}", "{{ leg2 }}", "{{ leg3 }}"] },
~~~

- A template that resolves to an array gives its items, text that reads as a JSON array, such as `[1,7,15]`, gives the items it encodes, and any other value is the list's one item.
- A `null` item is left out under `extractor-null-dropped`, and a blank text item is left out with no warning, with or without `as`, as format v4 leaves it out.
- With `as`, every other item is read by that reading. An item it cannot read, or that reads as nothing, such as text spelling `null` under `as: "json"`, drops the whole attribute with the reading's warning, quoting the item, since a list's order carries meaning and no item may vanish unannounced.
- With no item left, the attribute is left out.

A JsonProperty holds raw JSON that NGSI-LD never interprets (ETSI GS CIM 009 v1.9.1 clause 4.5.24, Table 5.2.38-1). Its `json` is a template, a literal object or array, or an object or array of value declarations:

~~~json5
payload: { type: "JsonProperty", json: "{{ raw }}" },
~~~

- By default text is decoded as the JSON it encodes, and a structured value is kept, so `{"source":"aodb","rev":3}` held as text is written as that object.
- `as: "object"` requires an object, kept as the source has it. `as: "array"` gathers its parts into an array, which must hold only objects.
- The payload must be a JSON object or an array of objects (clause 4.5.24.2). Anything else drops the attribute under `extractor-json-payload-misshapen`, and text that is not JSON drops it under `extractor-json-text-unreadable`.
- Every `null` in the payload is kept, a member or item written as a plain `{{ field }}` reading a field that holds `null` included. A member or item whose field is missing is left out, and so is one whose other template gives nothing, such as `x-{{ m }}` with `m` missing or `null`.

### ListRelationship

A ListRelationship holds an ordered list of objects (ETSI GS CIM 009 v1.9.1 clause 4.5.22, Table 5.2.37-1). Its `objectList` takes three forms:

~~~json5
// A field that holds the list of URIs.
hasPart: { type: "ListRelationship", objectList: "{{ parts }}" },

// One URI template per element.
hasPart: { type: "ListRelationship", objectList: ["urn:ngsi-ld:Part:{{ a }}", "urn:ngsi-ld:Part:{{ b }}"] },

// One element per item of a list, the item read as {{ item }}.
servedBy: {
    type: "ListRelationship",
    objectList: { each: "{{ lines | tokens }}", object: "urn:ngsi-ld:Line:{{ item }}" },
    objectType: "Line",
},
~~~

- A whole-expression template, alone or as one element of an `objectList` array, gives one object per item of the list it resolves to. Text is never split into several objects; split it with a filter such as [`tokens`](templates.md#tokens).
- In the `each` form, `each` gives its items by the rule of an entity template's `each` (see [Produce one entity per item](#produce-one-entity-per-item)), and `object` is rendered once per item, with the item as `{{ item }}`, which there is the element's item even inside an entity template with `each`.
- An element that resolves to nothing is left out, and with none left the relationship is left out. An element that is no absolute URI is left out under `expander-object-not-a-uri`, and one into which a boolean, an array, or an object is inserted under `expander-uri-value-not-text`.
- When several records resolve to the same entity, their objects are joined in the order of the source: an object an earlier record named is left out of a later record's, so it stands at the place of the earliest record that names it. One record's own objects are all kept, since an `objectList` is an ordered list (ETSI GS CIM 009 v1.9.1 clause 4.5.22): a route that passes one stop twice names it twice. A relationship that has an `observedAt` of its own, or sits beneath an attribute that does, keeps the objects of the one record it is kept from instead, one record for each `datasetId` its records name when its `datasetId` is a template (see [Start with the result](#start-with-the-result)).

## Add attribute metadata

Every key of a declaration that is neither a member nor a directive declares a sub-attribute, exactly where the normalized representation writes it (ETSI GS CIM 009 v1.9.1 clauses 4.5.2.2 and 4.5.3.2):

~~~json5
temperature: {
    value: "{{ t }}",
    accuracy: { value: 0.5 },
    measuredBy: { type: "Relationship", object: "urn:ngsi-ld:Device:{{ sensor }}" },
},
~~~

A sub-attribute is declared exactly like an attribute, with every type and every member that type takes, to any depth: a Property may carry Relationships, and a Relationship may carry Properties. It reads the same record as its parent. A nested `Relationship` keeps its objects as a top-level one does: the first record's object for one declared with a single `object`, every object for one declared with an array of them. Each instance of a [multi-attribute](#carry-several-instances-under-one-name) has its own sub-attributes, so a relationship nested beneath one instance names its own objects, not another instance's. The same holds for the instances a `datasetId` template names record by record: a relationship nested beneath one of them keeps the objects of the records that name its dataset, and none of another dataset's. A sub-attribute that cannot be built is dropped on its own; the attribute carrying it is written, and the warning names it by its path, such as `temperature.accuracy`.

`observedAt` and `expiresAt` are members every type takes. They are read as a `DateTime` (see [Read dates and times](#read-dates-and-times)); an absent value gives no member, and text that reads as no instant keeps the attribute without it, with a warning. A warning about a qualifier a sub-attribute declares, an unreadable `observedAt` or `expiresAt`, a `unitCode` that is no code, or a `datasetId` that is no URI, names the sub-attribute by its path, such as `temperature.accuracy`.

## Declare a value's datatype

`valueType` is written exactly as declared, next to the value (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2), and the `@context` sent with the entity expands it. Every type but a `Relationship` and a `ListRelationship`, whose target type is `objectType`, takes it. On a `ListProperty` it types each item. A `DateTime`, `Date`, or `Time` `valueType` reads the value with the matching reader (see [Read dates and times](#read-dates-and-times)). A `valueType` that is no name and no IRI stops the mapping from loading.

## Carry several instances under one name

One attribute name can hold several instances that differ by `datasetId`, a multi-attribute (ETSI GS CIM 009 v1.9.1 clause 4.5.5). Declare it as an array of complete declarations, as the normalized representation writes it:

~~~json5
temperatureForecast: [
    { value: "{{ ecmwf_temp }}", unitCode: "CEL", datasetId: "urn:ngsi-ld:Dataset:ecmwf" },
    { value: "{{ gfs_temp }}", unitCode: "CEL", datasetId: "urn:ngsi-ld:Dataset:gfs" },
],
~~~

- Every element declares the same `type`, and an array of two types stops the mapping from loading.
- `datasetId` is a URI template, or `@none`. An instance without one, with `@none`, written literally or rendered by a template, or with one that resolves to nothing is the default instance, written without `datasetId` (clause 4.5.5.1).
- At most one element may be the default instance by declaration, and no two may declare the same literal `datasetId`; either stops the mapping from loading, as does an empty array.
- A rendered `datasetId` that is neither a URI nor `@none` drops the instance under `extractor-dataset-id-not-a-uri`, rather than making it the default.
- Instances whose `datasetId`s resolve to the same URI in one record, or that are both the default instance in one record, keep the first instance and drop the later ones under `extractor-dataset-id-duplicate`.
- A declaration of any type, a `Relationship` and a `ListRelationship` included, whose `datasetId` is a template, not a literal, and which has an `observedAt` of its own, names its instance record by record. In current-state output it gives one instance for every `datasetId` the entity's records render, each from the record whose `observedAt` names the latest instant among those that render it (ETSI GS CIM 009 v1.9.1 clauses 4.5.5 and 4.5.5.3), so a forecast whose records each name their model, `datasetId: "urn:ngsi-ld:Dataset:{{ model }}"`, keeps the latest forecast of every model, and a `Relationship` that names the device measuring it keeps the device of the latest record of every model. Two such declarations of one attribute that render the same `datasetId` name one instance, since an instance is told apart by the attribute and its `datasetId` alone: it comes from the record whose `observedAt` names the latest instant for it, through the declaration that record renders it with, and a record rendering it through both declarations ranks by the first, whose instance it keeps. A `datasetId` that renders nothing or `@none` names the default instance, which is ranked like any other; records whose `datasetId` cannot be rendered, or renders text that is neither a URI nor `@none`, are ranked together, and the instance of the latest of them is dropped and reported as a single record's would be. A record whose value is missing still takes part: when it is the latest to render its `datasetId`, that instance is left out. Each declaration writes its instances in the order their `datasetId`s first appear in the source, and a declaration written once is written as an array as soon as its records render two `datasetId`s. A relationship nested beneath such an instance takes the objects of the record the instance is kept from, and so does a `Relationship` or a `ListRelationship` that is such an instance itself (clauses 4.5.3 and 4.5.22): each instance holds only the object, or the objects, of the record it is kept from, never those of another record of its `datasetId`, nor of another `datasetId`. A relationship whose `datasetId` is a literal, or that has no `observedAt` of its own, keeps one instance per declaration, as every other attribute does. A run that keeps the whole series keeps every observation.
- An element whose value resolves to nothing contributes no instance, and an attribute with no instance left is left out.
- The result is written as an array of attribute objects, one per instance.

Sub-attributes take the array form too, at every level, since every attribute table of ETSI GS CIM 009 v1.9.1 lists a sub-attribute as one attribute or several:

~~~json5
pressure: {
    value: "{{ p }}",
    accuracy: [
        { value: 0.5, datasetId: "urn:ngsi-ld:Dataset:ecmwf" },
        { value: 0.7, datasetId: "urn:ngsi-ld:Dataset:gfs" },
    ],
},
~~~

### One instance per item

A record often reports a quantity once for the whole and once for each member of a list it carries, such as a station counting its vehicles in total and per vehicle type. The list is data, so a mapping cannot declare one instance per member by hand. `each` on a declaration gives one instance per item of a list, each with its own `datasetId` and its own sub-attributes:

~~~json5
count: [
    { value: "{{ total }}" },
    {
        each: "{{ types }}",
        value: "{{ item.n }}",
        datasetId: "urn:ngsi-ld:Dataset:{{ item.t }}",
        kind: { type: "Relationship", object: "urn:ngsi-ld:Kind:{{ item.t }}" },
    },
],
~~~

For the record `{ "id": "s1", "total": 7, "types": [{ "t": "bike", "n": 2 }, { "t": "ebike", "n": 5 }] }`, it writes the total, then one instance per item, in order:

~~~json
"count": [
    { "type": "Property", "value": 7 },
    {
        "type": "Property",
        "value": 2,
        "datasetId": "urn:ngsi-ld:Dataset:bike",
        "kind": { "type": "Relationship", "object": "urn:ngsi-ld:Kind:bike" }
    },
    {
        "type": "Property",
        "value": 5,
        "datasetId": "urn:ngsi-ld:Dataset:ebike",
        "kind": { "type": "Relationship", "object": "urn:ngsi-ld:Kind:ebike" }
    }
]
~~~

- `each` is admitted wherever a declaration is: as an element of an array of instances, as above, where it gives one instance per item beside the instances of the other elements; as the whole declaration of an attribute, where it gives one instance per item and the attribute has no default instance; and in a sub-attribute at any depth. Every attribute type takes it. Instances are written in the order of the array's elements, and the instances of one element in the order of its items.
- `each` is a template, and gives its items by the rule of an entity template's `each` (see [Produce one entity per item](#produce-one-entity-per-item)): an array gives its items, text that reads as a JSON array gives the items it encodes, and any other present value is one item, so text is never split implicitly: split it with a filter such as [`tokens`](templates.md#tokens). A missing field, `null`, empty text, or an empty array gives no instance, with no warning, and a `null` item is skipped.
- Every other template of the declaration reads the current item as `{{ item }}`: the value member, `datasetId`, `observedAt`, `expiresAt`, `unitCode`, `objectType`, and every sub-attribute at any depth, which are rendered once per item. An item that is an object is read by path, `{{ item.n }}`, and a pair that the `pairs` filter gives by position, `{{ item[1] }}`. `{{ this }}` is still the whole record. The `each` itself reads the record, `vars` and, inside an entity template with `each`, the entity's item, or, in a sub-attribute, the item of the declaration holding it in its own `each`; it never reads the item it gives.
- A declaration with `each` must declare a `datasetId` that is a URI template reading `item`, since only the `datasetId` tells the instances of its items apart (ETSI GS CIM 009 v1.9.1 clause 4.5.5). A missing `datasetId`, a literal one, `@none`, and a template that reads no `item` each stop the mapping from loading, naming the declaration.

A composite `datasetId`, such as `urn:ngsi-ld:Dataset:{{ item.t }}`, encodes each inserted value as every URI template does: `A/17` is inserted as `A%2F17`. The comma is not encoded, since RFC 3986 admits it in a path segment. What an item's `datasetId` renders to gives:

| Rendered `datasetId` | Result |
| --- | --- |
| An absolute URI without a comma, such as `urn:ngsi-ld:Dataset:bike` | The instance's `datasetId`. A URN is written in its normal form. |
| Nothing, because a field it reads is missing or blank, or `@none` | The default instance, written without `datasetId` (clause 4.5.5.1). When the record already has a default instance, from another element of the array or an earlier item, the later one is dropped as a duplicate. |
| Text that is neither an absolute URI nor `@none`, such as `gfs model` or `datasets/gfs` | That item gives no instance, under `extractor-dataset-id-not-a-uri`. It does not become the default instance. |
| An absolute URI that holds a comma, such as `urn:ngsi-ld:Dataset:a,b` | That item gives no instance, under `extractor-dataset-id-has-comma`, naming the value. A comma is legal in a URI, but the `datasetId` query parameter of the NGSI-LD API is a comma-separated list of URIs (clauses 6.4.3.2, 6.5.3.1 and 6.18.3.2), so no consumer could select such an instance. |
| The `datasetId` of an earlier instance of the attribute in the record, from an earlier item or from another element of the array | The first instance is kept and the later one dropped, under `extractor-dataset-id-duplicate`, naming the `datasetId`. Two identifiers are the same after URN normalization. |

What one item gives never costs the other items, the other elements of the array, or the entity:

| Case | Result |
| --- | --- |
| The item's value resolves to nothing: a missing field, `null`, an empty array or object, or blank text under an `as` other than `"string"` | No instance, with no warning. |
| The item's value is `0`, `false`, or blank text read with no `as` or as a string | An instance, as for any value (see [Convert values](#convert-values)). |
| The value is there but the reading or the type cannot use it | That item's instance is dropped, with the warning of that reading, such as `extractor-number-unreadable`. |
| A template of the item fails to render | That item's instance is dropped, under `extractor-template-unresolvable`, naming the instance by its declaration and the item's position, counted from 1: `station.count[2]` is the instance the second item gave. A failure in a sub-attribute's own `each`, or in one of its items, costs the item's instance holding it. |
| A sub-attribute of the item cannot be built | The sub-attribute is dropped, with its warning, and the instance is written. |
| The `each` itself fails to render | The element gives no instance, under `extractor-template-unresolvable`, naming the `each`. The other elements of the array are written. |

When several records give one entity, the instances of an attribute are told apart by the `datasetId` each renders, and an item is no different from an array element:

- In a mapping that declares an `observedAt`, every `datasetId` a record renders for the attribute is one instance, and of the records that render it, the one whose `observedAt` for that instance names the latest instant is kept, as for any declaration whose `datasetId` is a template (see above). The `observedAt` of a declaration with `each` reads `item`, so each item can carry its own time; an `observedAt` of one of its sub-attributes ranks nothing. A record that does not render a `datasetId` does not take part in that instance, so the instance of an earlier record stays when a later record lists fewer items. An item whose value resolves to nothing still names its `datasetId` and ranks, and when it wins, the entity has no instance of that `datasetId`. The instances are written in the order their `datasetId`s first appear in the source, the items of one record in their order.
- In a mapping that declares no `observedAt`, the records merge as they always do: the attribute, with all its instances, comes from the first record in the source that gives it a value, and `resolver-records-merged` reports a disagreement.
- When several mappings give one entity an attribute of the same name, the attribute is taken whole from the first mapping in the manifest whose record gives it a value, instances included. A mapping that declares the attribute without `each` adds nothing to it.
- A run that keeps the whole series keeps every instance of every record as an observation.

An attribute made of the instances of items is written exactly as the same instances declared by hand as the elements of an array: in the normalized representation as an array of attribute objects, and in the concise and simplified representations in whatever form each writes for an attribute with several instances.

## When a mapping does not load

Cassiopeia reads the whole document when it loads the mapping, before any record is read. A document that breaks a rule on this page does not load, and the error names the mapping file, the declaration by its path, and the reason:

~~~text
The mapping document at 'stations.json5' cannot load: `station.temperature.obsevedAt` is a string, but a sub-attribute is an attribute declaration object, or an array of them
~~~

A template that cannot compile is reported as in format v4, naming the declaration by its entity label and path, such as ``attribute `station.temperature` `` or `` `station.id` `` (see [Mapping problems](running.md#mapping-problems)).

## Next steps

- [Templates](templates.md): the template language, the filters and functions, the namespaces, and URI templates.
- [Attribute types](ngsi-ld/attribute-types.md): when to choose each NGSI-LD attribute type.
- [Manifests](manifest.md): package mappings with their inputs and run settings.
- [Write a mapping in format v4](mapping-v4.md): the format v4 guide.
- [Migrate a mapping to format v5](mapping-migration.md): convert a format v4 mapping, and read what is not converted exactly.

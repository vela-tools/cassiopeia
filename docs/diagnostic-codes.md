# Diagnostic codes

Every warning and error Cassiopeia reports carries a code, such as `broker-entity-rejected`: the subsystem that raised it, then the reason within that subsystem. Codes are stable, so they can be searched for in logs and quoted in a question or a bug report. The run summary counts them under `Reasons`, as [Read the run summary](running.md#read-the-run-summary) describes, and the help line under a fatal error links to its code's entry on this page.

Each section below is one subsystem, and each entry one of its codes.

## `broker`

A delivery to a Context Broker.

### `broker-entity-rejected`

The broker named one entity of a batch as rejected in a 207 Multi-Status body (ETSI GS CIM 009 v1.9.1 clause 5.2.17).

### `broker-batch-rejected`

The broker rejected a whole batch with a status it explained in an RFC 7807 body.

### `broker-batch-rejected-opaque`

The broker (or something in front of it) rejected a whole batch with a body that is not RFC 7807 problem details, so there is nothing typed to report but the status.

### `broker-batch-redirected`

The broker answered a whole batch with a redirect, which the writer does not follow, so the batch was not written.

### `broker-batch-unreadable`

A 207 Multi-Status arrived whose body could not be parsed, so which entities were written is unknown.

### `broker-batch-unaccounted`

A 207 Multi-Status accounted for fewer entities than the batch carried, so some entities have no recorded outcome.

### `broker-payload-too-large`

The broker refused the payload as too large, so the batch was split and retried.

### `broker-retries-exhausted`

A retryable status kept recurring until the retry budget ran out.

### `broker-retry-after-too-long`

The broker answered a retryable status and asked for a longer wait before the next attempt than Cassiopeia waits out, so the batch was not sent again.

### `broker-transport-failed`

The request never reached the broker, and retrying did not help.

### `broker-entity-dropped`

A batch narrowed to a single entity still failed, so that entity was dropped.

### `broker-serialization-failed`

A batch could not be serialized into a request body.

### `broker-worker-pool-gone`

Every delivery worker had exited before a batch could be handed to one.

### `broker-worker-panicked`

A delivery worker thread panicked.

### `broker-delivery-failed`

The run reached the broker but delivered nothing.

### `broker-spool-failed`

The atomic writer's spool could not be created, written, or replayed.

### `broker-tenant-header-invalid`

The configured tenant is not a legal HTTP header value, so the tenant header was omitted.

## `catalog`

A Smart Data Models catalog operation.

### `catalog-schema-download-failed`

One catalog schema could not be downloaded.

### `catalog-schema-download-incomplete`

A catalog download finished with some schemas missing.

## `collect`

Collecting a source from a server.

### `collect-limit-reached`

A collection limit stopped a read before it collected all it was asked for, so the cycle went on with what it had collected.

### `collect-range-empty`

A range read's range held no reading in its cycle, so the read requested nothing.

### `collect-datastreams-missing`

A server no longer lists data streams, Datastreams or `MultiDatastreams`, an incremental read's cursor keeps a position for, so the cycle read nothing of them and kept their positions.

### `collect-multi-datastreams-unread`

A server holds `MultiDatastreams` an input reads none of, because its `multiDatastreams` setting selects none.

### `collect-features-of-interest-unserved`

A server served Observations without the `FeatureOfInterest` a read that asked for features of interest expanded, so their readings have no `featureOfInterest`.

### `collect-entities-undated`

A broker served entities without a time a read can seek from, a creation time for a current read or a modification time for an incremental one, so the read wrote them and remembered each until it ended.

### `collect-service-paths-unreported`

A broker served entities without the service path they are stored under to a read of several paths, so the read identified each by its id and type alone.

### `collect-cursor-selection-changed`

An incremental read's selection differs from the one its cursor recorded, so the read ignored the cursor's position, started again at its initial point, or from nothing without one, and replaces the position.

### `collect-body-too-large`

A server answered with a body larger than the most an input may read, so the read stopped at the maximum and the input failed.

## `context`

Resolving or delivering the `@context`.

### `context-model-id-invalid`

A mapping's data model is not a valid Smart Data Models identifier, so no context URL can be looked up for it.

### `context-store-unavailable`

The schema store the context URL would be looked up in could not be opened.

### `context-lookup-failed`

The catalog lookup for a model's context URL failed.

### `context-file-unreadable`

A local `@context` file could not be read.

### `context-file-unparsable`

A local `@context` file is not valid JSON.

### `context-context-unreadable`

A local `@context` file has no top-level `@context` member, or holds a context that is not valid JSON-LD 1.1.

### `context-link-header-invalid`

The context URL is not a legal HTTP header value, so link-header delivery fell back to body delivery.

### `context-link-delivery-unsupported`

Link-header delivery was asked for but the context is not a single URL, so it fell back to body delivery.

## `expander`

Expanding a record into fragments.

### `expander-id-absent`

An entity's identity resolved to nothing for a record, so the record names no entity of that template, and only its other entities were written.

### `expander-id-unresolvable`

An entity's identity could not be minted into a URN, because its template failed to render, its entity type cannot form a URN, or a relationship it declares has no `source` to mint from, so the entity was not written.

### `expander-scope-unresolvable`

An entity's `scope` template failed to render for the record, so the entity was not written.

### `expander-scope-unreadable`

An entity's `scope` resolved for the record to a value that cannot be the scope of a written entity: text that is no legal NGSI-LD scope, the NGSI-LD Null, or a value that is not text (ETSI GS CIM 009 v1.9.1 clause 4.18), so the entity was not written.

### `expander-expires-at-unreadable`

The entity `expiresAt` a record resolved to reads as no instant, so the entity publishes without the member (ETSI GS CIM 009 v1.9.1 clause 4.5.1).

### `expander-expires-at-unresolvable`

An entity's `expiresAt` template failed to render for a record, so the entity was not written.

### `expander-relationship-unresolvable`

A relationship's source, or its synthetic entity's identity, failed to render for a record, so the entity was kept without that link and without the synthetic entity it would have named.

### `expander-collection-unmatched`

The record's source collection is bound to no mapping.

### `expander-collection-missing`

The record carries no source collection, which a collections binding requires.

### `expander-id-not-a-uri`

An entity's `id` rendered as no absolute URI, or as a `urn:` URI that is no URN (ETSI GS CIM 009 v1.9.1 clause 4.5.1), so the entity was not written.

### `expander-uri-value-not-text`

A boolean, an array or an object was inserted into a composite `id`, `object` or `objectList` element, whose text would name what the source never named, so the entity, or that object, was not written.

### `expander-object-not-a-uri`

A Relationship's `object`, or a `ListRelationship`'s `objectList` element, rendered as no absolute URI, or as a `urn:` URI that is no URN (ETSI GS CIM 009 v1.9.1 Tables 5.2.6-1 and 5.2.37-1), so that object was left out, and with none left, the relationship.

### `expander-each-unresolvable`

An entity template's `each` failed to render for a record, so the record produced no entity of that template, and only its other entities were written.

## `extractor`

Extracting an entity's attribute values.

### `extractor-template-unresolvable`

An attribute's template could not be evaluated against the record.

### `extractor-recursion-limit-exceeded`

The mapping's nested attributes recursed past the guard depth.

### `extractor-timestamp-unreadable`

An attribute declared a temporal transformation and its source carried text that reads as no supported spelling of a date-time, so the attribute was dropped. An `observedAt` that does not read is the qualifier loss of the attribute it qualifies instead, whatever transformation it declares.

### `extractor-null-dropped`

An attribute's source value held nulls, which NGSI-LD admits nowhere in an entity, so the attribute was written without them.

### `extractor-json-payload-misshapen`

A `JsonProperty`'s source was no JSON object or array of objects, so the attribute was dropped.

### `extractor-iri-unreadable`

An attribute read as an IRI, a `VocabProperty` or one declaring the `iri` transformation, carried a value that is no absolute IRI, so the attribute was dropped.

### `extractor-urn-unreadable`

An attribute read as a URN, by the `urn` transformation, carried a value that is no URN, so the attribute was dropped.

### `extractor-language-map-misshapen`

A `LanguageProperty`'s source was no map of text keyed by language tag, so the attribute was dropped.

### `extractor-json-text-unreadable`

An attribute declared the `json` transformation and its source carried text that is not JSON, so the attribute was dropped.

### `extractor-object-misshapen`

An attribute declared the `object` transformation and its source carried no JSON object, either as a value or as JSON text, so the attribute was dropped.

### `extractor-geometry-unreadable`

An attribute read as a geometry, a `GeoProperty` or one declaring a geometry transformation, carried a value that spells no `GeoJSON` geometry, so the attribute was dropped.

### `extractor-boolean-unreadable`

An attribute declared the `boolean` transformation and its source carried a value that spells no boolean, so the attribute was dropped.

### `extractor-number-unreadable`

An attribute declared the `integer` or `float` transformation and its source carried a value that spells no number of that kind, so the attribute was dropped.

### `extractor-value-only-null`

An attribute's source value was an object or an array holding nothing but nulls, which NGSI-LD admits nowhere in a Property's value, so nothing was left to write and the attribute was dropped.

### `extractor-dataset-id-not-a-uri`

An attribute's `datasetId` was neither an absolute URI nor `@none`, so the instance carrying it, or the attribute, was dropped.

### `extractor-vocab-unreadable`

A `VocabProperty`'s `vocab` value held whitespace or started with `@`, so it is no term, compact IRI or IRI (ETSI GS CIM 009 v1.9.1 clause 4.5.20.2), and the attribute was dropped.

### `extractor-uri-value-not-text`

A boolean, an array or an object was inserted into a composite `datasetId` or `vocab` template, whose text would name what the source never named, so the instance, or the attribute, was dropped.

### `extractor-dataset-id-duplicate`

Two instances of one attribute resolved in one record to the same `datasetId`, or both to the default instance (ETSI GS CIM 009 v1.9.1 clause 4.5.5), so every instance after the first was dropped.

### `extractor-dataset-id-has-comma`

The `datasetId` an item of an attribute declaration's `each` rendered held a comma. The `datasetId` query parameter of the NGSI-LD API is a comma-separated list of URIs (ETSI GS CIM 009 v1.9.1 clauses 6.4.3.2, 6.5.3.1 and 6.18.3.2), so no consumer could select the instance, and the item's instance was dropped.

## `geometry`

Admitting or converting a geometry.

### `geometry-collection-inadmissible`

The source carried a `GeometryCollection`, which ETSI GS CIM 009 v1.9.1 clause 4.7 does not admit as a `GeoProperty` value.

### `geometry-uncoercible`

Source and target geometries differ in dimension and no conversion was declared.

### `geometry-ambiguous-multi-geometry`

A multi-geometry of several members was asked to become a single geometry.

### `geometry-strategy-not-applicable`

The declared conversion cannot produce the declared target type.

### `geometry-unbuildable`

The source coordinates are not nested the way the target type requires.

### `geometry-short-position`

A position carried fewer than the two components RFC 7946 clause 3.1.1 requires.

### `geometry-short-line-string`

A `LineString` carried fewer than the two positions RFC 7946 clause 3.1.4 requires.

### `geometry-short-ring`

A linear ring carried fewer than the four positions RFC 7946 clause 3.1.6 requires.

### `geometry-unclosed-ring`

A linear ring did not end where it started.

### `geometry-empty-geometry`

An empty geometry carries no coordinates to convert.

### `geometry-mixed-collection`

A `GeometryCollection` of mixed geometry families cannot fold into one geometry.

### `geometry-coordinates-out-of-range`

A position's longitude or latitude lies outside WGS 84, which RFC 7946 section 4 fixes every `GeoJSON` coordinate to.

## `ingest`

Bringing a source into the pipeline as records.

### `ingest-columns-renamed`

Columns of a tabular source asked for a record key another column holds, so each was read by a generated key instead.

### `ingest-rows-misshapen`

Rows of a tabular source had another number of fields than the table, so each was skipped.

### `ingest-table-unreadable`

A table of a source holding several failed before its first row was read, so it was skipped and the other tables were read.

### `ingest-dates-nonexistent`

A time variable in a model calendar held dates the Gregorian calendar does not have, such as `360_day` February 30, which name no instant, so the records keep them as they are labelled.

### `ingest-variables-skipped`

Variables of a `NetCDF` file, data variables or coordinates, could not be placed on its grid or at its stations' observations, or hold values no record carries, so the records do not carry them.

### `ingest-subgroups-unread`

A `NetCDF-4` file holds subgroups, which are not read, so only its root group gave records.

### `ingest-elements-unassigned`

Elements of a `NetCDF` contiguous ragged array follow the last station's run, so they belong to no station and gave no records.

### `ingest-crs-assumed`

Coordinates of a source name no coordinate reference system, a shapefile layer having no `.prj` or a `GeoPackage` table an `undefined` one, so they were taken as EPSG:4326 and emitted unchanged.

### `ingest-readings-renamed`

Readings of one SensorThings Thing observe the same property, so each but the first, Datastreams before `MultiDatastream` elements and each by ascending id, is read by a generated reading key instead of the property's name.

### `ingest-locations-unreadable`

SensorThings Things have Locations and none in `GeoJSON`, so their records have no `location`, or attributes of an NGSI-v2 location type hold values that give no `GeoJSON` geometry, so their members have no `geometry`.

### `ingest-features-of-interest-unreadable`

SensorThings Observations hold a `FeatureOfInterest` that is no `GeoJSON`, so their readings' `featureOfInterest` has no `feature`.

### `ingest-phenomenon-times-unreadable`

SensorThings Observations hold a `phenomenonTime` that names no instant, so their readings were dropped.

### `ingest-multi-results-unreadable`

Observations of SensorThings `MultiDatastreams` hold a `result` that is no array with one value per `ObservedProperty`, so they gave no readings.

### `ingest-historical-locations-unreadable`

SensorThings `HistoricalLocations` hold a `time` that names no instant, or no Location in `GeoJSON`, so they gave no records.

### `ingest-entities-misshapen`

Entity lines of an NGSI-v2 snapshot lack a text `id` or `type`, so they gave no records, or members of entities are no attribute object with a text `type`, so they were left out of `attributes`.

### `ingest-source-unavailable`

The source could not be fetched or opened.

### `ingest-format-undetected`

The payload's format could not be determined from its content.

### `ingest-unroutable`

The detected format has no ingestor registered for it.

### `ingest-stream-closed`

A stage handoff closed before the payload or its records could be passed on.

### `ingest-records-unreadable`

The payload's records could not be read or parsed.

## `mapping`

Loading a mapping document.

### `mapping-v4-unknown-key`

An attribute, a sub-attribute, a member under `mappings`, a `languageMap` entry, an instance or a target of a v4 mapping declares a key it does not read, so the key has no effect.

Exists for mapping format v4 only, and is removed with it.

### `mapping-v4-key-without-effect`

A v4 mapping declares a key that has no effect where it is declared: a target's `sourceField` or `idPattern`, which nothing reads, or a `syntheticEntity` on an attribute that no entity is written from.

Exists for mapping format v4 only, and is removed with it.

### `mapping-format-deprecated`

A mapping document is written in mapping format v4, which a later release removes.

Exists for mapping format v4 only, and is removed with it.

## `resolver`

Merging records into entities.

### `resolver-records-merged`

Several records of one mapping resolved to the same entity id and disagreed on a field, so merging them into one entity kept one value and discarded the others. Each item of an `each` counts as a record of its own, so several items of one record that resolve to one id count as several.

### `resolver-types-joined`

Entity templates of different types or data models gave the same entity id, so the entity is written as one entity of every type they declare, following every model they name (ETSI GS CIM 009 v1.9.1 clause 4.16).

## `run`

The run or one of its scheduled cycles.

### `run-failed`

The run failed for a reason no more specific code names.

### `run-cycle-failed`

One scheduled cycle failed while the failure policy let the schedule carry on.

### `run-cycle-retrying`

One cycle failed and is being retried.

### `run-mapping-unusable`

A mapping file could not be read, parsed, or have its templates compiled.

### `run-resolution-failed`

Fragment resolution or one of its backing stores failed.

### `run-output-failed`

The destination could not accept the run's entities.

### `run-stage-panic`

A stage's worker thread panicked.

### `run-report-unwritable`

The validation report could not be serialized or written.

### `run-log-unwritable`

The log file could not be opened, so the command ran without one.

### `run-misconfigured`

The run's settings contradict each other.

### `run-cursor-unusable`

A cursor store could not be opened, read or committed.

## `schema`

Checking an entity against its JSON Schema.

### `schema-nonconformant`

The entity did not conform to the schema its type is checked against.

### `schema-absent`

The entity's type has no schema, so it was not checked.

### `schema-unusable`

A schema exists but could not be read, parsed, or compiled.

### `schema-fetch-failed`

A remote validation schema could not be fetched at run setup.

## `transform`

Building an entity's NGSI-LD form.

### `transform-entity-unbuildable`

The NGSI-LD entity could not be assembled from its builder.

### `transform-observed-at-unreadable`

An attribute's `observedAt` carried text that reads as no supported spelling of a date-time, whatever transformation it declares, so the attribute was emitted without the qualifier (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2).

### `transform-expires-at-unreadable`

An attribute's `expiresAt` carried text that reads as no supported spelling of a date-time, so the attribute was emitted without the qualifier, whose value must be an NGSI-LD `DateTime` (ETSI GS CIM 009 v1.9.1 clauses 4.22 and 4.6.3).

### `transform-unit-code-unknown`

An attribute's `unitCode` carried text that is no UN/CEFACT Recommendation No. 20 common code, the only kind of `unitCode` NGSI-LD admits, so the attribute was emitted without the qualifier (ETSI GS CIM 009 v1.9.1 clause 4.5.2).

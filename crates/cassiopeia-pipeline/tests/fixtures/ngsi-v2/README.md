# NGSI-v2 fixtures

The NGSI-v2 snapshot tests in `src/end_to_end/ngsi_v2_snapshots.rs` read these files from disk, and the tests of the NGSI-v2 ingestor in `cassiopeia-ingestor` read them too, so each entity is written once. The suite never contacts a broker.

The snapshots are written by hand in the shape a read of an Orion Context Broker writes: one header line, then one entity per line, each as the broker serves it to a request that asks for the builtin attributes `dateCreated`, `dateModified`, `dateExpires` and `servicePath` and the builtin metadata `dateCreated` and `dateModified`. Every builtin is written as a broker serves one, with empty `metadata`. The entities' own attributes are written without the builtin metadata a broker adds to every stored attribute, except in `shadowed-builtins.jsonl`. The entities, their places and their values are made up for the fixtures.

| File | Content |
| --- | --- |
| `madrid-air-current.jsonl` | A `current` snapshot of the tenant `smartcity` of `https://orion.example.org/v2`, collected at `2026-12-02T10:00:00Z`, holding five entities. E1 `Madrid-28079004` and E2 `urn:ngsi-ld:AirQualityObserved:Madrid-28079008` are `AirQualityObserved` in `/Madrid/Stations`, each with `NO2`, `location` and `refDevice`; E1's `NO2` carries `TimeInstant` and E2's `timestamp`, and E1 also has `address` and `dateObserved`. E3 `d-17` and E4 `urn:ngsi-ld:Device:d-18` are `Device` in `/Madrid/Devices`; E3's `name` is percent-encoded, its `comment` is `null`, and it has `temperature-max`. E5 `alert-7` is an `Alert` in `/` with `dateExpires` and `description`. |
| `madrid-air-incremental.jsonl` | E1 and E2 under a header whose `read` is `incremental`. |
| `shadowed-builtins.jsonl` | E1, whole, with its builtin `dateModified` replaced by a user's attribute `dateModified`, `2050-01-01T00:00:00.000Z`, as a broker serves it in the builtin's place, and an `AirQualityObserved` `Madrid-28079099` with a user's attribute `servicePath`, `/elsewhere`, served in the builtin's place. Every attribute of the user's carries the builtin metadata `dateCreated` and `dateModified` beside its own, as a broker serves a stored attribute. |
| `old-broker.jsonl` | E1 and E3 without `servicePath`, as a broker older than Orion 3.11.0 serves them. |
| `misshapen-entities.jsonl` | Three entity lines a record cannot hold, one without an `id`, one whose `id` is no text and one without a `type`, then E1. |
| `misshapen-members.jsonl` | The `Device` `a` with two members that are no attribute, `x`, which is no object, and `y`, which has no `type`, and the attributes `name` and `batteryLevel`. |
| `two-service-paths.jsonl` | The `Device` `d-1` in `/A` and in `/B`, read under a header that names both paths. |
| `air-quality-observed.json5` | The `AirQualityObserved` mapping the source-format guide shows for NGSI-v2 records, with `address` and `dateObserved`. |
| `device.json5` | The `Device` mapping: its `id` and `scope` written as the `AirQualityObserved` mapping writes them, its `name` decoded with `percent_decode`, and `temperature-max` read through brackets behind a guard. |
| `alert.json5` | The `Alert` mapping: its `id` and `scope` written as the `AirQualityObserved` mapping writes them, and its `expiresAt` from `entity.dateExpires`. |
| `device-by-service-path.json5` | A `Device` mapping whose `id` holds the last level of the entity's service path, so two entities that differ only in their path are two entities. |

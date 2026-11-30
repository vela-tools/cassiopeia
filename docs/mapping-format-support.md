# Mapping format support

A mapping format version stays supported for at least two minor releases after the release that introduces its successor. Its removal is announced at least one release ahead, in the CHANGELOG, in the documentation, and by a warning on every run that loads it, and it happens only when no reported gap between the two versions is open. A user who needs strict semantic versioning pins the last release that supports their format version.

## Mapping format v4

Mapping format v5 arrived in Cassiopeia 1.4.0 and is the format [Write a mapping](mapping.md) describes. Format v4, which [Write a mapping in format v4](mapping-v4.md) describes, is deprecated: it stays supported in 1.5.0 and 1.6.0, and Cassiopeia 1.7.0 removes it, provided no reported gap between the two formats is open then. If one is, the removal moves to a later release, announced the same way.

Every run that loads a format v4 mapping warns about it under `mapping-format-deprecated`, once per mapping file per run, before any record is read. A scheduled run warns in its first cycle only, and a mapping file that several inputs read is named once, by the path it is first read from, however the other inputs write its path, such as `stations.json5`, `./stations.json5` or an absolute path. The warning names the file, the release that removes the format, and the command that converts the file; see [Mapping problems](running.md#mapping-problems).

`cassiopeia mapping migrate` converts a format v4 mapping into format v5 and lists anything it does not convert exactly; see [Migrate a mapping to format v5](mapping-migration.md). The command reads format v4, so it is removed with it: 1.6.x is the last release series that can migrate a mapping.

If a mapping relies on something format v5 cannot express, report it with the [Mapping format v5 gap](https://github.com/vela-tools/cassiopeia/issues/new?template=mapping-format-v5-gap.yaml) form, giving the mapping or an excerpt of it, the `mapping migrate` report, and what you need. Format v4 is removed only once no such report is open.

A user who needs strict semantic versioning, or keeps a format v4 mapping, pins Cassiopeia 1.6.x, the last release series that supports format v4.

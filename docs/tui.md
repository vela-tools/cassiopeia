# Terminal interfaces

Cassiopeia ships two interactive terminal interfaces alongside the batch commands. Both help you inspect a target schema and author a mapping. Neither is part of the pipeline itself:

- **Explorer** is a read-only browser for a Smart Data Model schema. Use it to understand a model's shape, attributes, types, and constraints before mapping anything onto it.
- **Wizard** is a guided authoring flow that takes you from a chosen model to a finished `.json5` mapping file. It validates each attribute against the model's schema as you go.

Neither interface reads or writes source data. The Explorer only reads the schema catalogue. The Wizard reads the catalogue and writes one mapping file. Running that mapping against a source is a separate step, covered in the [mapping guide](mapping.md).

## A local catalogue is required

Both interfaces use the Smart Data Models catalogue stored on disk and work entirely offline once it is present. Populate it first:

```bash
cassiopeia sdm download
```

This fetches the published schema catalogue into the schemas folder. The Explorer reads models from there. The Wizard reads them from there and writes the mapping it produces into the mappings folder. If the catalogue is empty, the model list is empty, so download before launching either interface. Confirm what was fetched with `cassiopeia sdm list`.

## Themes

Both commands use a dark theme by default. Pass `--light` to switch to the light theme used in the screenshots below:

```bash
cassiopeia explorer --light
cassiopeia wizard --light
```

## Shared visual language

The two interfaces share a header, footer, and set of type glyphs, so what you learn in one carries over to the other. The footer always lists the keys active on the current screen. The highlighted key label is followed by its action. `[Esc]` is shown in red because it steps back or quits.

Attribute and schema-node types use the same small glyphs throughout:

| Glyph | Meaning |
|-------|---------|
| `Ab`  | A textual value (string) |
| `#`   | A numeric value (integer or float) |
| `[]`  | An array or list |
| `{}`  | An object with nested members |
| `+`   | A `oneOf` node, a choice between several alternative shapes |
| `*`   | Marks a required attribute |

## Explorer

The Explorer is for inspecting a model schema. Launch it with no arguments to open model selection:

```bash
cassiopeia explorer
```

Start typing to filter the catalogue. The search matches as you type. Move the highlight with the arrow keys and press `[Enter]` to open the selected model. `[Esc]` quits.

![Explorer model selection: a search box above a filtered list of Smart Data Model names](assets/cassiopeia-explorer-1.png)

Selecting a model opens the schema viewer. The left pane shows the schema as a collapsible tree. The right pane shows the selected node's field name, type, description, and source model. Move with the arrow keys, expand and collapse nodes with `[Enter]`, and press `[Esc]` to return to model selection.

![Explorer schema viewer: a schema tree on the left with the address object expanded, and the selected field's details on the right](assets/cassiopeia-explorer-2.png)

Nodes that the schema defines as a choice between several shapes appear as a `oneOf` parent with each alternative listed beneath it. Geometry-bearing attributes often appear this way. A `location` typed as mixed or complex expands into the GeoJSON geometry variants it may take, and the required members of each option are marked with `*`.

![Explorer schema viewer: a location field of mixed type expanded to show its oneOf options, with required members marked](assets/cassiopeia-explorer-3.png)

## Wizard

The Wizard turns a target model into a mapping file through a linear flow: pick a model, configure entity IDs, map the attributes, and save. Launch it with no arguments:

```bash
cassiopeia wizard
```

### 1. Model selection

The first step uses the same searchable catalogue as the Explorer, with one addition at the top: `[+] Create New Data Model`. This opens a short name-entry step for authoring a mapping against a model that is not in the catalogue. Filter with `[/]` and the search box, move with the arrow keys, and press `[Enter]` to select. The [data-model guide](data-models.md) explains the trade-offs between using a catalogue model and creating your own.

![Wizard model selection: a search box filtering the model list, with a create-new-model action at the top](assets/cassiopeia-wizard-1.png)

### 2. Entity ID

Next, the Wizard asks for the `id` every produced entity is given. The **id (URI template)** field is prefilled with `urn:ngsi-ld:<Type>:{{ id }}`, the identifier of an entity of the model's type, such as `urn:ngsi-ld:WeatherObserved:{{ id }}`; edit it to read the column that identifies a record. The template follows the [URI template rules](templates.md#uri-templates): a value inserted into literal text is percent-encoded, so it never changes the structure of the URI. Press `[Enter]` to move on to the attributes. The Wizard reads the template exactly as `cassiopeia map` reads an entity's `id`, and when it refuses the template, such as for a space in the literal text, the step stays where it is and shows the reason in place. Typing clears it.

![Wizard entity ID step: an id URI template field prefilled with the identifier of an entity of the model's type](assets/cassiopeia-wizard-2.png)

### 3. Attribute list

This is the core of the Wizard. The left pane lists the model's attributes. The right pane shows the selected attribute's details, including a **Wizard Info** block with its NGSI-LD attribute type, how its value is read (`as number`, a time such as `valueType DateTime`, or `as read`), its geometry type and target when it has one, and its source templates. Each row carries a status dot: a filled dot means the attribute already has a source template, while an open dot means it is still unmapped. The type glyph and the `*` required marker appear as elsewhere.

The footer keys act on the selected attribute: `[A]` adds, `[D]` deletes, `[E]` edits, `[Enter]` navigates into a container attribute, and `[S]` saves the mapping. `[Esc]` quits.

![Wizard attribute list: the model's attributes on the left with status dots and type glyphs, and the selected attribute's details on the right](assets/cassiopeia-wizard-3.png)

### 4. Attribute editor

Editing an attribute opens a small form whose fields follow its NGSI-LD **Type**, as mapping format v5 reads a declaration of that type:

- **Name** and **Type** (Property, Relationship, GeoProperty, and so on). An attribute from the model's schema keeps both.
- **Reading**, for a type that reads its value one way: the `as` reading, such as `number` or `iri`, of the readings the type admits, and, on a `Property` or a `ListProperty`, the times `DateTime`, `Date` and `Time`, which are written as the `valueType` rather than as `as`. A number from the model's schema switches only between `number` and `integer`.
- **Geometry**, for a `GeoProperty` and a value read as `geometry`: the geometry type the value is built as, or none to keep the geometry's own type.
- The value member, titled after the type's own member: `value`, `languageMap`, `vocab`, `valueList`, `json`, `object` or `objectList`. Each source template entered becomes a tag. Several templates are written as an array, and a `GeoProperty` with two or three templates is written as a `Point` whose coordinates they are.
- **Target**, for a `Relationship` and a `ListRelationship`: the model the objects belong to. Each object is then `urn:ngsi-ld:<Type>:` followed by its template, and `objectType` names the type; one template of a `ListRelationship` is the list of identifiers, one object per item.

Inside an object, each member has only a **Name**, a **Reading** and a **value**, and the reading is applied through the `as_*` filter of the member's template, such as `{{ zip | as_integer }}`.

In the example, a GeoProperty is built from two placeholders, one for longitude and one for latitude. Move between fields with the arrow keys, and change a type, reading or geometry with left and right. `[Enter]` confirms, and `[Esc]` cancels back to the list.

![Wizard attribute editor: name, type, geometry, and a value field building a point from longitude and latitude placeholders](assets/cassiopeia-wizard-4.png)

### 5. Save

The final step previews the mapping in format v5, with `version: "v5"` and one entity template labelled after the model, such as `weatherObserved`, and writes it out. Before it is shown, the preview is read back as `cassiopeia map` reads it, so a mapping the loader would refuse shows the refusal instead and is not written. The output file is named for the model, uses the `.json5` extension, and is written into the mappings folder. `[Enter]` writes the file, and `[Esc]` cancels.

![Wizard save step: the output file name ending in dot json5 above the mapping format v5 text](assets/cassiopeia-wizard-5.png)

The saved `.json5` is an ordinary mapping. Run it against a source with `cassiopeia map`, just like a hand-written mapping. `cassiopeia map` compiles every template when it loads the mapping, so a template typed incorrectly in the Wizard stops the run with an error naming the attribute and the mapping file. See the [mapping guide](mapping.md) for the document shape and the [examples](https://github.com/vela-tools/cassiopeia-examples#the-examples) for complete runs.

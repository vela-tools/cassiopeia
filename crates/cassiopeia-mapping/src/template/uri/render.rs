use crate::template::{
    CompiledTemplate,
    TemplateSource,
    filter::filter_failure::FilterFailure,
    resolver::TemplateResolver,
    template_input::TemplateInput,
    template_origin::TemplateOrigin,
    uri::{
        compiled_uri_template::{CompiledUriForm, CompiledUriPart, CompiledUriTemplate},
        insertion::Insertion,
        uri_failure::UriFailure,
    },
};
use cassiopeia_ngsi_ld::{entity::ngsi_ld_uri::NgsiLdUri, value::omitted_nulls::OmittedNulls};
use cassiopeia_uri_template::{encoding::inserted_text, non_text_shape::NonTextShape, not_text::NotText, uri_assembly::UriAssembly};
use serde_json::Value as JsonValue;
use std::borrow::Cow;
use vec1::Vec1;

impl TemplateResolver {
    /// Renders a URI template for one record into the URI it names, or `None` when it names none.
    ///
    /// A literal names its URI. A whole expression's value is the URI, used as written; a missing,
    /// null or empty value names none. A composite inserts each expression's value, encoded or raw,
    /// and each section's filtered text, between its literal text, and names none as soon as one of
    /// them renders nothing. A template the engine renders whole names none when its output is
    /// empty. The URI is validated before it is returned (see [`NgsiLdUri::parse`]).
    ///
    /// The value is an identifier, never an attribute's, so the nulls a reading filter leaves out of
    /// it are not counted.
    ///
    /// # Errors
    /// Returns [`UriFailure::Template`] when a template fails to render or a section's filter
    /// cannot decode the text the section joined, [`UriFailure::NotText`]
    /// when a value that is no text is inserted or is the whole URI, or a section's filter gives or
    /// is given one, [`UriFailure::SectionRefused`] when a section's reading filter refuses its
    /// text, and [`UriFailure::Invalid`] when the rendered text is no URI.
    pub fn resolve_uri(&self, template: &CompiledUriTemplate, input: TemplateInput<'_>) -> Result<Option<NgsiLdUri>, UriFailure> {
        self.resolve_uri_text(template, input)?.map(|text| Ok(NgsiLdUri::parse(text)?)).transpose()
    }

    /// Renders a URI template for one record into the text it assembles, as
    /// [`resolve_uri`](Self::resolve_uri) does, without validating it as a URI, for a member that
    /// validates the text by a rule of its own, such as a `VocabProperty`'s `vocab` (ETSI GS CIM 009
    /// v1.9.1 clause 4.5.20.2).
    ///
    /// # Errors
    /// Returns the errors of [`resolve_uri`](Self::resolve_uri) but [`UriFailure::Invalid`].
    pub fn resolve_uri_text(&self, template: &CompiledUriTemplate, input: TemplateInput<'_>) -> Result<Option<String>, UriFailure> {
        match template.form() {
            CompiledUriForm::Literal(uri) => Ok(Some(uri.as_str().to_owned())),
            CompiledUriForm::Whole(compiled) => whole_text(compiled, self.resolve(compiled, input, &mut OmittedNulls::default())?),
            CompiledUriForm::Composite(parts) => self.assemble(parts, input),
            CompiledUriForm::Rendered(registered) => {
                let text = self.render(registered, input, &mut OmittedNulls::default())?;
                Ok(if text.is_empty() { None } else { Some(text) })
            }
        }
    }

    /// Renders a URI template in a list position into the texts it assembles, in order, without
    /// validating them as URIs: a whole expression whose value is an array gives one text per item, a
    /// missing, null or empty item none; any other template the one text, or none,
    /// [`resolve_uri_text`](Self::resolve_uri_text) gives.
    ///
    /// # Errors
    /// Returns the errors of [`resolve_uri_text`](Self::resolve_uri_text), for the first item that
    /// fails.
    pub fn resolve_uri_text_list(&self, template: &CompiledUriTemplate, input: TemplateInput<'_>) -> Result<Vec<String>, UriFailure> {
        match template.form() {
            CompiledUriForm::Whole(compiled) => match self.resolve(compiled, input, &mut OmittedNulls::default())? {
                JsonValue::Array(items) => items.into_iter().filter_map(|item| whole_text(compiled, item).transpose()).collect(),
                value @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::String(_) | JsonValue::Object(_)) => {
                    Ok(whole_text(compiled, value)?.into_iter().collect())
                }
            },
            CompiledUriForm::Literal(_) | CompiledUriForm::Composite(_) | CompiledUriForm::Rendered(_) => {
                Ok(self.resolve_uri_text(template, input)?.into_iter().collect())
            }
        }
    }

    /// Assembles the text of the URI the parts of a composite name, or `None` as soon as one part
    /// renders nothing.
    fn assemble(&self, parts: &Vec1<CompiledUriPart>, input: TemplateInput<'_>) -> Result<Option<String>, UriFailure> {
        let mut assembly = UriAssembly::new();
        for part in parts {
            match part {
                CompiledUriPart::Literal(text) => assembly.push_literal(text.as_str()),
                CompiledUriPart::Expression { template, insertion } => {
                    let value = self.resolve(template, input, &mut OmittedNulls::default())?;
                    let Some(text) = inserted_text(&value).map_err(|NotText(shape)| not_text(template, shape))? else {
                        return Ok(None);
                    };
                    match insertion {
                        Insertion::Encoded => assembly.push_encoded(&text),
                        Insertion::Raw => assembly.push_raw(&text),
                    }
                }
                CompiledUriPart::Section { filter, body, origin } => {
                    let Some(joined) = self.resolve_joined(body.as_slice(), input)? else {
                        return Ok(None);
                    };
                    let filtered = filter
                        .apply(Cow::Owned(JsonValue::String(joined)), &mut OmittedNulls::default())
                        .map_err(|failure| match failure {
                            FilterFailure::Refused(refusal) => UriFailure::SectionRefused {
                                filter: *filter,
                                // The failure outlives the record and the mapping the section is borrowed from.
                                origin: Box::new(origin.clone()),
                                refusal,
                            },
                            FilterFailure::Unfit(unfit) => section_not_text(origin, unfit.shape()),
                            failure @ FilterFailure::NotUtf8(_) => UriFailure::Template(origin.filter_failed(failure)),
                        })?;
                    let Some(text) = inserted_text(&filtered).map_err(|NotText(shape)| section_not_text(origin, shape))? else {
                        return Ok(None);
                    };
                    assembly.push_raw(&text);
                }
            }
        }
        Ok(Some(assembly.into_text()))
    }
}

/// The text of the URI a whole expression's value names: none for null or empty text, text as it
/// is, and anything else refused.
fn whole_text(compiled: &CompiledTemplate, value: JsonValue) -> Result<Option<String>, UriFailure> {
    let shape = match value {
        JsonValue::Null => return Ok(None),
        JsonValue::String(text) if text.is_empty() => return Ok(None),
        JsonValue::String(text) => return Ok(Some(text)),
        JsonValue::Bool(_) => NonTextShape::Boolean,
        JsonValue::Number(_) => NonTextShape::Number,
        JsonValue::Array(_) => NonTextShape::Array,
        JsonValue::Object(_) => NonTextShape::Object,
    };
    Err(not_text(compiled, shape))
}

/// The failure of the section written as `origin` meeting a value of `shape`, which is no text,
/// given to its filter or given by it.
fn section_not_text(origin: &TemplateOrigin, shape: NonTextShape) -> UriFailure {
    UriFailure::NotText {
        // The failure outlives the record and the mapping the section is borrowed from.
        template: origin.source.clone(),
        shape,
    }
}

/// The failure of `compiled` giving a value of `shape` where a URI needs text.
fn not_text(compiled: &CompiledTemplate, shape: NonTextShape) -> UriFailure {
    UriFailure::NotText {
        template: written(compiled),
        shape,
    }
}

/// The template a compiled template was compiled from, as the mapping document wrote it.
fn written(compiled: &CompiledTemplate) -> TemplateSource {
    // The failure outlives the record and the mapping the template is borrowed from.
    match compiled {
        CompiledTemplate::Static(literal) => TemplateSource::new(literal.as_str()),
        CompiledTemplate::Simple { origin, .. } | CompiledTemplate::Composite { origin, .. } => origin.source.clone(),
        // The failure names the template it was met in, which outlives the record.
        CompiledTemplate::Expression(registered) | CompiledTemplate::Complex(registered) => registered.origin.source.clone(),
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        document::entity_label::EntityLabel,
        template::{
            TemplateSource,
            compile_error::TemplateCompileError,
            entity_ids::EntityIds,
            error::ResolutionFailure,
            input_reading::InputReading,
            produced_identifiers::ProducedIdentifiers,
            runner::TemplateRunner,
            template_input::TemplateInput,
            template_namespaces::TemplateNamespaces,
            uri::{uri_failure::UriFailure, uri_template::UriTemplate},
            v4_filter::V4Filter,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::entity::{invalid_uri::InvalidUri, ngsi_ld_uri::NgsiLdUri};
    use cassiopeia_uri_template::non_text_shape::NonTextShape;
    use pretty_assertions::{assert_eq, assert_ne};
    use serde_json::{Value as JsonValue, json};
    use std::{path::Path, sync::Arc};

    /// The values of the encoding table, each of which renders a URI of its own.
    fn table() -> Vec<JsonValue> {
        vec![
            json!("A-17"),
            json!("A 17"),
            json!("A/17"),
            json!("München"),
            json!("Mu\u{308}nchen"),
            json!("50%"),
            json!("a:b@c"),
            json!("x?y#z"),
            json!("!$&'()*+,;="),
            json!(7),
            json!(2.5),
            json!(1e16),
            json!(3.0),
            json!(1.5e-7),
        ]
    }

    fn location() -> TemplateLocation {
        TemplateLocation::new(Arc::from(Path::new("sensor.json5")), TemplateSite::EntityName)
    }

    /// What the URI template `template`, compiled under `namespaces`, renders for `record` read with
    /// `ids` and `item` bound when given.
    fn render_with(
        template: &str,
        namespaces: TemplateNamespaces,
        record: &JsonValue,
        (ids, item): (Option<&EntityIds>, Option<&JsonValue>),
    ) -> Result<Option<NgsiLdUri>, UriFailure> {
        let mut runner = TemplateRunner::new();
        let classified = UriTemplate::classify(&TemplateSource::new(template), namespaces).unwrap();
        let compiled = runner.compile_uri(&classified, &location()).unwrap();
        let variables = InputReading::none();
        let mut input = TemplateInput::new(record, &variables);
        if let Some(ids) = ids {
            input = input.with_ids(ids);
        }
        if let Some(item) = item {
            input = input.with_item(item);
        }
        runner.resolver().resolve_uri(&compiled, input)
    }

    /// What `template`, a v4 template, renders for `record`.
    fn render(template: &str, record: &JsonValue) -> Result<Option<NgsiLdUri>, UriFailure> {
        render_with(template, TemplateNamespaces::V4, record, (None, None))
    }

    /// The text of the URI `template` renders for a record holding `value` as `x`.
    fn rendered_text(template: &str, value: &JsonValue) -> Option<String> {
        render(template, &json!({ "x": value })).unwrap().map(String::from)
    }

    /// The text of the URI `template`, a mapping format v5 template, renders for `record`.
    fn rendered_v5(template: &str, record: &JsonValue) -> Option<String> {
        render_with(template, TemplateNamespaces::Entities, record, (None, None))
            .unwrap()
            .map(String::from)
    }

    /// The texts `template`, a mapping format v5 template in a list position, renders for `record`.
    fn rendered_v5_list(template: &str, record: &JsonValue) -> Vec<String> {
        let mut runner = TemplateRunner::new();
        let classified = UriTemplate::classify(&TemplateSource::new(template), TemplateNamespaces::Entities).unwrap();
        let compiled = runner.compile_uri(&classified, &location()).unwrap();
        let variables = InputReading::none();

        runner
            .resolver()
            .resolve_uri_text_list(&compiled, TemplateInput::new(record, &variables))
            .unwrap()
    }

    #[test]
    fn a_composite_encodes_every_value_of_the_table() {
        let template = "urn:ngsi-ld:T:{{ x }}";

        assert_eq!(rendered_text(template, &json!("A-17")).as_deref(), Some("urn:ngsi-ld:T:A-17"));
        assert_eq!(rendered_text(template, &json!("A 17")).as_deref(), Some("urn:ngsi-ld:T:A%2017"));
        assert_eq!(rendered_text(template, &json!("A/17")).as_deref(), Some("urn:ngsi-ld:T:A%2F17"));
        assert_eq!(rendered_text(template, &json!("München")).as_deref(), Some("urn:ngsi-ld:T:M%C3%BCnchen"));
        assert_eq!(rendered_text(template, &json!("Mu\u{308}nchen")).as_deref(), Some("urn:ngsi-ld:T:M%C3%BCnchen"));
        assert_eq!(rendered_text(template, &json!("50%")).as_deref(), Some("urn:ngsi-ld:T:50%25"));
        assert_eq!(rendered_text(template, &json!("a:b@c")).as_deref(), Some("urn:ngsi-ld:T:a:b@c"));
        assert_eq!(rendered_text(template, &json!("x?y#z")).as_deref(), Some("urn:ngsi-ld:T:x%3Fy%23z"));
        assert_eq!(rendered_text(template, &json!("!$&'()*+,;=")).as_deref(), Some("urn:ngsi-ld:T:!$&'()*+,;="));
        assert_eq!(rendered_text(template, &json!(7)).as_deref(), Some("urn:ngsi-ld:T:7"));
        assert_eq!(rendered_text(template, &json!(2.5)).as_deref(), Some("urn:ngsi-ld:T:2.5"));
    }

    #[test]
    fn a_composite_over_a_missing_null_or_empty_value_names_nothing() {
        assert_eq!(render("urn:ngsi-ld:T:{{ x }}", &json!({})).unwrap(), None);
        assert_eq!(rendered_text("urn:ngsi-ld:T:{{ x }}", &json!(null)), None);
        assert_eq!(rendered_text("urn:ngsi-ld:T:{{ x }}", &json!("")), None);
    }

    #[test]
    fn a_filter_section_cleans_the_whole_name_as_v4_does() {
        let template = "urn:ngsi-ld:T:{% filter ascii_id %}Station-{{ x | safe }}{% endfilter %}";

        assert_eq!(rendered_text(template, &json!("!!")).as_deref(), Some("urn:ngsi-ld:T:Station-"));
        assert_eq!(rendered_text(template, &json!("A B")).as_deref(), Some("urn:ngsi-ld:T:Station-AB"));
        assert_eq!(rendered_text(template, &json!("—")).as_deref(), Some("urn:ngsi-ld:T:Station---"));
        assert_eq!(rendered_text(template, &json!(null)), None);
        assert_eq!(rendered_text(template, &json!("")), None);
        assert_eq!(render(template, &json!({})).unwrap(), None);
    }

    #[test]
    fn a_section_whose_value_is_no_text_is_refused_naming_its_shape_and_a_number_is_its_text() {
        let section = "urn:ngsi-ld:T:{% filter as_json %}{{ x | safe }}{% endfilter %}";

        assert!(matches!(
            render(section, &json!({"x": "[1,2]"})),
            Err(UriFailure::NotText {
                shape: NonTextShape::Array,
                ..
            })
        ));
        assert_eq!(rendered_text(section, &json!("1e16")).as_deref(), Some("urn:ngsi-ld:T:1e16"));
    }

    #[test]
    fn a_section_that_cleans_to_nothing_names_nothing() {
        assert_eq!(
            rendered_text("urn:ngsi-ld:T:{% filter ascii_id %}{{ x | safe }}{% endfilter %}", &json!("-")),
            None
        );
    }

    #[test]
    fn the_fast_path_renders_what_the_engine_renders() {
        for value in table() {
            assert_eq!(
                rendered_text("urn:ngsi-ld:T:{{ x }}", &value),
                rendered_text("{% if true %}urn:ngsi-ld:T:{{ x }}{% endif %}", &value),
                "{value}"
            );
        }
    }

    #[test]
    fn every_value_of_the_table_renders_a_uri_of_its_own() {
        let rendered: Vec<Option<String>> = table()
            .iter()
            .filter(|value| **value != json!("Mu\u{308}nchen"))
            .map(|value| rendered_text("urn:ngsi-ld:T:{{ x }}", value))
            .collect();

        for (index, first) in rendered.iter().enumerate() {
            for second in rendered.iter().skip(index + 1) {
                assert_ne!(first, second);
            }
        }
    }

    #[test]
    fn a_whole_expression_is_the_uri_as_written() {
        assert_eq!(
            render("{{ uri }}", &json!({"uri": "urn:ngsi-ld:Building:B-12"})).unwrap(),
            Some("urn:ngsi-ld:Building:B-12".parse::<NgsiLdUri>().unwrap())
        );
        assert!(matches!(
            render("{{ uri }}", &json!({"uri": "B 12"})),
            Err(UriFailure::Invalid(InvalidUri::NotAbsolute { .. }))
        ));
        assert!(matches!(
            render("{{ uri }}", &json!({"uri": 12})),
            Err(UriFailure::NotText {
                shape: NonTextShape::Number,
                ..
            })
        ));
    }

    #[test]
    fn a_raw_insertion_keeps_its_uri_syntax() {
        assert_eq!(
            rendered_text("https://data.example.org/{{ x | safe }}", &json!("a/b")).as_deref(),
            Some("https://data.example.org/a/b")
        );
    }

    #[test]
    fn a_template_with_tags_guarding_a_member_missing_at_any_depth_names_nothing() {
        let template = "{% if a.b.c %}urn:ngsi-ld:T:{{ a.b.c }}{% endif %}";

        assert_eq!(rendered_v5(template, &json!({})), None);
        assert_eq!(rendered_v5(template, &json!({"a": {}})), None);
        assert_eq!(rendered_v5(template, &json!({"a": {"b": null}})), None);
        assert_eq!(
            rendered_v5(template, &json!({"a": {"b": {"c": "x y"}}})).as_deref(),
            Some("urn:ngsi-ld:T:x%20y")
        );
    }

    #[test]
    fn a_template_with_tags_inserts_a_value_marked_safe_as_it_is_and_encodes_any_other() {
        let template = "{% if x is starting_with(pat='urn:ngsi-ld:') %}{{ x | safe }}{% else %}urn:ngsi-ld:Device:{{ x }}{% endif %}";

        assert_eq!(
            rendered_v5(template, &json!({"x": "urn:ngsi-ld:Device:a%20b"})).as_deref(),
            Some("urn:ngsi-ld:Device:a%20b")
        );
        assert_eq!(rendered_v5(template, &json!({"x": "a b"})).as_deref(), Some("urn:ngsi-ld:Device:a%20b"));
    }

    #[test]
    fn a_value_that_is_no_text_is_refused_naming_its_shape() {
        assert!(matches!(
            render("urn:ngsi-ld:T:{{ x }}", &json!({"x": true})),
            Err(UriFailure::NotText {
                shape: NonTextShape::Boolean,
                ..
            })
        ));
    }

    #[test]
    fn ids_and_item_read_their_namespaces_under_the_entities_namespaces() {
        let owner = EntityLabel::new("owner").unwrap();
        let id: NgsiLdUri = "urn:ngsi-ld:Organization:O1".parse().unwrap();
        let ids = EntityIds::new([(&owner, ProducedIdentifiers::One(&id))]);
        let record = json!({"ids": "a field", "item": "another field"});
        let item = json!("SI");

        assert_eq!(
            render_with("{{ ids.owner }}", TemplateNamespaces::Entities, &record, (Some(&ids), None)).unwrap(),
            Some(id)
        );
        assert_eq!(
            render_with(
                "urn:ngsi-ld:Country:{{ item | ascii_id }}",
                TemplateNamespaces::Entities,
                &record,
                (None, Some(&item))
            )
            .unwrap(),
            Some("urn:ngsi-ld:Country:SI".parse::<NgsiLdUri>().unwrap())
        );
    }

    #[test]
    fn ids_and_item_read_record_fields_under_the_v4_namespaces() {
        let record = json!({"ids": "urn:ngsi-ld:T:fromIds", "item": "fromItem"});

        assert_eq!(
            render("{{ ids }}", &record).unwrap(),
            Some("urn:ngsi-ld:T:fromIds".parse::<NgsiLdUri>().unwrap())
        );
        assert_eq!(
            render("urn:ngsi-ld:T:{{ item }}", &record).unwrap(),
            Some("urn:ngsi-ld:T:fromItem".parse::<NgsiLdUri>().unwrap())
        );
    }

    #[test]
    fn json_decode_compiles_under_the_v4_namespaces_and_is_refused_under_the_entities_namespaces() {
        let mut runner = TemplateRunner::new();
        let template = TemplateSource::new("{{ x | json_decode }}");

        assert!(runner.compile(&template, &location(), TemplateNamespaces::V4).is_ok());
        assert!(matches!(
            runner
                .compile(&template, &location(), TemplateNamespaces::Entities)
                .map(|_| ())
                .unwrap_err()
                .as_ref(),
            TemplateCompileError::V4OnlyFilter {
                filter: V4Filter::JsonDecode,
                ..
            }
        ));
    }

    #[test]
    fn every_row_of_the_uri_segment_interplay_table_holds() {
        let station = json!({"id": "A/17"});
        let dataset = json!({"system": "A B", "type_ids": ["b/1", "a"]});

        for (template, record, uri) in [
            ("urn:ngsi-ld:Station:{{ id }}", &station, "urn:ngsi-ld:Station:A%2F17"),
            ("{{ 'urn:ngsi-ld:Station:' ~ (id | uri_segment) }}", &station, "urn:ngsi-ld:Station:A%2F17"),
            ("urn:ngsi-ld:Station:{{ id | uri_segment }}", &station, "urn:ngsi-ld:Station:A%252F17"),
            ("urn:ngsi-ld:Station:{{ id | uri_segment | safe }}", &station, "urn:ngsi-ld:Station:A%2F17"),
            (
                "urn:ngsi-ld:Dataset:T:{{ system }}:{{ [ t | uri_segment for t in type_ids | sort ] | join(sep='/') | safe }}",
                &dataset,
                "urn:ngsi-ld:Dataset:T:A%20B:a/b%2F1",
            ),
            (
                "urn:ngsi-ld:Dataset:T:{{ system }}:{{ [ t | uri_segment for t in type_ids | sort ] | join(sep='/') }}",
                &dataset,
                "urn:ngsi-ld:Dataset:T:A%20B:a%2Fb%252F1",
            ),
        ] {
            assert_eq!(rendered_v5(template, record).as_deref(), Some(uri), "{template}");
        }
    }

    #[test]
    fn a_whole_expression_encoding_its_value_names_the_uri_a_template_inserting_it_names() {
        for value in table() {
            let record = json!({ "id": value });

            assert_eq!(
                rendered_v5("{{ 'urn:ngsi-ld:Station:' ~ (id | uri_segment) }}", &record),
                rendered_v5("urn:ngsi-ld:Station:{{ id }}", &record),
                "{value}"
            );
        }
    }

    #[test]
    fn a_list_comprehension_encoding_each_id_names_one_uri_per_id() {
        assert_eq!(
            rendered_v5_list(
                "{{ [ 'urn:ngsi-ld:Station:' ~ (s | uri_segment) for s in station_ids ] }}",
                &json!({"station_ids": ["A/17", "b c"]})
            ),
            ["urn:ngsi-ld:Station:A%2F17", "urn:ngsi-ld:Station:b%20c"]
        );
    }

    #[test]
    fn an_encoded_value_alone_is_no_absolute_uri() {
        assert!(matches!(
            render_with("{{ id | uri_segment }}", TemplateNamespaces::Entities, &json!({"id": "A/17"}), (None, None)),
            Err(UriFailure::Invalid(InvalidUri::NotAbsolute { .. }))
        ));
    }

    #[test]
    fn a_uri_segment_section_encodes_the_whole_text_it_joins() {
        assert_eq!(
            rendered_v5(
                "urn:ngsi-ld:T:{% filter uri_segment %}{{ a | safe }}/{{ b | safe }}{% endfilter %}",
                &json!({"a": "x y", "b": "z"})
            )
            .as_deref(),
            Some("urn:ngsi-ld:T:x%20y%2Fz")
        );
    }

    #[test]
    fn a_value_decoded_in_an_expression_is_encoded_as_every_inserted_value_is() {
        assert_eq!(
            rendered_v5("urn:ngsi-ld:Device:{{ x | percent_decode }}", &json!({"x": "Gate%20A%2f17"})).as_deref(),
            Some("urn:ngsi-ld:Device:Gate%20A%2F17")
        );
    }

    #[test]
    fn a_percent_decode_section_decodes_the_text_it_joins_and_fails_as_its_template_over_bytes_that_are_no_utf_8() {
        let section = "urn:ngsi-ld:Device:{% filter percent_decode %}{{ x | safe }}{% endfilter %}";

        assert_eq!(rendered_v5(section, &json!({"x": "A%2D17"})).as_deref(), Some("urn:ngsi-ld:Device:A-17"));
        assert_eq!(rendered_v5(section, &json!({})), None);
        let failure = render_with(section, TemplateNamespaces::Entities, &json!({"x": "%FF"}), (None, None)).unwrap_err();
        assert!(
            matches!(
                &failure,
                UriFailure::Template(error) if matches!(
                    error.failure.as_ref(),
                    ResolutionFailure::NotUtf8 { template, .. } if template.as_str().starts_with("{% filter percent_decode %}")
                )
            ),
            "{failure:?}"
        );
    }
}

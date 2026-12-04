use crate::{
    source_reads::SourceReads,
    template::{
        TemplateSource,
        compile_diagnosis::diagnose,
        compile_error::TemplateCompileError,
        guard_reads::with_optional_guard_reads,
        registered_template::RegisteredTemplate,
        runner::TemplateRunner,
        template_name::TemplateName,
        template_namespaces::TemplateNamespaces,
        template_origin::TemplateOrigin,
        uri::{
            compiled_uri_template::{CompiledUriForm, CompiledUriPart, CompiledUriTemplate},
            uri_part::UriPart,
            uri_template::{UriForm, UriTemplate},
        },
    },
    template_location::TemplateLocation,
};
use std::sync::Arc;

impl TemplateRunner {
    /// Compiles every template a URI template declared at `location` holds, each to be read under
    /// the URI template's own namespaces.
    ///
    /// # Errors
    /// Returns the [`TemplateCompileError`] of the first template that cannot be compiled (see
    /// [`compile`](TemplateRunner::compile)).
    pub fn compile_uri(&mut self, template: &UriTemplate, location: &TemplateLocation) -> Result<CompiledUriTemplate, Box<TemplateCompileError>> {
        let namespaces = template.namespaces();
        let form = match template.form() {
            // The compiled template is held apart from the document it was compiled from.
            UriForm::Literal(uri) => CompiledUriForm::Literal(uri.clone()),
            UriForm::Whole(source) => CompiledUriForm::Whole(self.compile(source, location, namespaces)?),
            UriForm::Composite(parts) => CompiledUriForm::Composite(parts.try_mapped_ref(|part| self.compile_uri_part(part, location, namespaces))?),
            UriForm::Rendered(source) => CompiledUriForm::Rendered(self.register_uri(source, location, namespaces)?),
        };
        // The compiled template owns where it is declared, held apart from the document.
        Ok(CompiledUriTemplate::new(form, namespaces, location.clone()))
    }

    /// Compiles one part of a composite URI template.
    fn compile_uri_part(
        &mut self,
        part: &UriPart,
        location: &TemplateLocation,
        namespaces: TemplateNamespaces,
    ) -> Result<CompiledUriPart, Box<TemplateCompileError>> {
        match part {
            // The compiled part is held apart from the document it was compiled from.
            UriPart::Literal(text) => Ok(CompiledUriPart::Literal(text.clone())),
            UriPart::Expression { template, insertion } => Ok(CompiledUriPart::Expression {
                template: self.compile(template, location, namespaces)?,
                insertion: *insertion,
            }),
            UriPart::Section(section) => Ok(CompiledUriPart::Section {
                filter: section.filter(),
                body: section.body().try_mapped_ref(|template| self.compile(template, location, namespaces))?,
                // The compiled section owns where it is declared, held apart from the document.
                origin: TemplateOrigin::new(TemplateSource::new(section.to_string()), location.clone()),
            }),
        }
    }

    /// The top-level source keys the templates of a URI template this runner compiled read (see
    /// [`source_reads`](TemplateRunner::source_reads)).
    #[must_use]
    pub fn uri_source_reads(&self, template: &CompiledUriTemplate) -> SourceReads {
        match template.form() {
            CompiledUriForm::Literal(_) => SourceReads::nothing(),
            CompiledUriForm::Whole(compiled) => self.source_reads(compiled),
            CompiledUriForm::Composite(parts) => {
                let mut reads = SourceReads::nothing();
                for part in parts {
                    match part {
                        CompiledUriPart::Literal(_) => {}
                        CompiledUriPart::Expression { template, .. } => reads.absorb(self.source_reads(template)),
                        CompiledUriPart::Section { body, .. } => body.iter().for_each(|template| reads.absorb(self.source_reads(template))),
                    }
                }
                reads
            }
            CompiledUriForm::Rendered(registered) => self.registered_source_reads(registered),
        }
    }

    /// Registers a URI template the engine renders whole, under a name that turns the encoding rule
    /// on as its escape, every read beneath a name in its conditions made optional (see
    /// [`with_optional_guard_reads`]).
    ///
    /// # Errors
    /// Returns the [`TemplateCompileError`] the template is refused with.
    fn register_uri(
        &mut self,
        source: &TemplateSource,
        location: &TemplateLocation,
        namespaces: TemplateNamespaces,
    ) -> Result<RegisteredTemplate, Box<TemplateCompileError>> {
        TemplateRunner::check_engine_template(source, namespaces)?;
        let name = TemplateName::for_uri_source(source.as_str());
        let vocabulary = Arc::clone(self.vocabulary());
        let engine_text = with_optional_guard_reads(source.as_str());
        match TemplateRunner::register_engine_text(Arc::make_mut(self.engine()), &name, source.as_str(), &engine_text) {
            Ok(()) => Ok(RegisteredTemplate {
                name,
                // The registered template outlives the mapping the template and its location are
                // borrowed from.
                origin: TemplateOrigin::new(source.clone(), location.clone()),
                namespaces,
            }),
            Err(engine) => Err(Box::new(diagnose(source, engine, &vocabulary))),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        compilation_fixture::source,
        source_reads::{SourceKey, SourceReads},
        template::{
            CompiledTemplate,
            compile_error::TemplateCompileError,
            filter::direct_filter::DirectFilter,
            input_reading::InputReading,
            registered_template::RegisteredTemplate,
            runner::TemplateRunner,
            template_input::TemplateInput,
            template_name::TemplateName,
            template_namespaces::TemplateNamespaces,
            template_origin::TemplateOrigin,
            uri::{
                compiled_uri_template::{CompiledUriForm, CompiledUriPart, CompiledUriTemplate},
                filter_section::FilterSection,
                insertion::Insertion,
                uri_part::UriPart,
                uri_template::{UriForm, UriTemplate},
            },
            v4_filter::V4Filter,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
    use cassiopeia_uri_template::uri_text::UriText;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::{collections::BTreeSet, path::Path, sync::Arc};
    use vec1::vec1;

    fn location() -> TemplateLocation {
        TemplateLocation::new(Arc::from(Path::new("sensor.json5")), TemplateSite::EntityName)
    }

    fn literal(text: &str) -> UriPart {
        UriPart::Literal(UriText::new(text).unwrap())
    }

    fn keys(names: &[&str]) -> SourceReads {
        SourceReads::Keys(names.iter().map(|name| SourceKey::new(name)).collect::<BTreeSet<SourceKey>>())
    }

    /// What `text` compiles to as a template of its own, under `namespaces` and at [`location`].
    fn compiled_template(text: &str, namespaces: TemplateNamespaces) -> CompiledTemplate {
        TemplateRunner::new().compile(&source(text), &location(), namespaces).unwrap()
    }

    fn compile(form: UriForm, namespaces: TemplateNamespaces) -> (TemplateRunner, Result<CompiledUriTemplate, Box<TemplateCompileError>>) {
        let mut runner = TemplateRunner::new();
        let compiled = runner.compile_uri(&UriTemplate::new(form, namespaces), &location());
        (runner, compiled)
    }

    #[test]
    fn a_literal_compiles_to_the_uri_it_names_and_reads_nothing() {
        let uri = NgsiLdUri::parse("urn:ngsi-ld:Device:gateway".to_owned()).unwrap();

        let (runner, compiled) = compile(UriForm::Literal(uri.clone()), TemplateNamespaces::Entities);
        let compiled = compiled.unwrap();

        assert_eq!(
            compiled,
            CompiledUriTemplate::new(CompiledUriForm::Literal(uri), TemplateNamespaces::Entities, location())
        );
        assert_eq!(runner.uri_source_reads(&compiled), SourceReads::nothing());
    }

    #[test]
    fn a_whole_expression_compiles_to_one_template_reading_its_field() {
        let (runner, compiled) = compile(UriForm::Whole(source("{{ uri }}")), TemplateNamespaces::Entities);
        let compiled = compiled.unwrap();

        assert_eq!(
            compiled,
            CompiledUriTemplate::new(
                CompiledUriForm::Whole(compiled_template("{{ uri }}", TemplateNamespaces::Entities)),
                TemplateNamespaces::Entities,
                location()
            )
        );
        assert_eq!(runner.uri_source_reads(&compiled), keys(&["uri"]));
    }

    #[test]
    fn a_composite_compiles_its_literals_and_expressions_keeping_each_insertion() {
        let parts = vec1![
            literal("urn:ngsi-ld:T:"),
            UriPart::Expression {
                template: source("{{ x }}"),
                insertion: Insertion::Encoded,
            },
            literal("-"),
            UriPart::Expression {
                template: source("{{ y }}"),
                insertion: Insertion::Raw,
            },
        ];

        let (runner, compiled) = compile(UriForm::Composite(parts), TemplateNamespaces::Entities);
        let compiled = compiled.unwrap();

        assert_eq!(
            compiled,
            CompiledUriTemplate::new(
                CompiledUriForm::Composite(vec1![
                    CompiledUriPart::Literal(UriText::new("urn:ngsi-ld:T:").unwrap()),
                    CompiledUriPart::Expression {
                        template: compiled_template("{{ x }}", TemplateNamespaces::Entities),
                        insertion: Insertion::Encoded,
                    },
                    CompiledUriPart::Literal(UriText::new("-").unwrap()),
                    CompiledUriPart::Expression {
                        template: compiled_template("{{ y }}", TemplateNamespaces::Entities),
                        insertion: Insertion::Raw,
                    },
                ]),
                TemplateNamespaces::Entities,
                location()
            )
        );
        assert_eq!(runner.uri_source_reads(&compiled), keys(&["x", "y"]));
    }

    #[test]
    fn a_composite_filter_section_compiles_every_body_template_beside_its_filter() {
        let section = FilterSection::new(DirectFilter::AsciiId, vec1![source("Station-{{ x }}"), source("{{ y }}")]);
        let parts = vec1![literal("urn:ngsi-ld:T:"), UriPart::Section(section)];

        let (runner, compiled) = compile(UriForm::Composite(parts), TemplateNamespaces::Entities);
        let compiled = compiled.unwrap();

        assert_eq!(
            compiled,
            CompiledUriTemplate::new(
                CompiledUriForm::Composite(vec1![
                    CompiledUriPart::Literal(UriText::new("urn:ngsi-ld:T:").unwrap()),
                    CompiledUriPart::Section {
                        filter: DirectFilter::AsciiId,
                        body: vec1![
                            compiled_template("Station-{{ x }}", TemplateNamespaces::Entities),
                            compiled_template("{{ y }}", TemplateNamespaces::Entities),
                        ],
                        origin: TemplateOrigin::new(source("{% filter ascii_id %}Station-{{ x | safe }}{{ y | safe }}{% endfilter %}"), location()),
                    },
                ]),
                TemplateNamespaces::Entities,
                location()
            )
        );
        assert_eq!(runner.uri_source_reads(&compiled), keys(&["x", "y"]));
    }

    #[test]
    fn a_template_the_engine_renders_whole_is_registered_under_a_uri_name_and_renders() {
        let text = "{% if a %}urn:ngsi-ld:T:{{ a }}{% endif %}";

        let (runner, compiled) = compile(UriForm::Rendered(source(text)), TemplateNamespaces::Entities);
        let compiled = compiled.unwrap();

        assert_eq!(
            compiled,
            CompiledUriTemplate::new(
                CompiledUriForm::Rendered(RegisteredTemplate {
                    name: TemplateName::for_uri_source(text),
                    origin: TemplateOrigin::new(source(text), location()),
                    namespaces: TemplateNamespaces::Entities,
                }),
                TemplateNamespaces::Entities,
                location()
            )
        );
        assert_eq!(runner.uri_source_reads(&compiled), keys(&["a"]));
        let record = json!({ "a": "x1" });
        assert_eq!(
            runner
                .resolver()
                .resolve_uri(&compiled, TemplateInput::new(&record, &InputReading::none()))
                .unwrap(),
            Some(NgsiLdUri::parse("urn:ngsi-ld:T:x1".to_owned()).unwrap())
        );
    }

    #[test]
    fn a_template_is_compiled_under_the_namespaces_it_carries() {
        let entities = compile(UriForm::Whole(source("{{ ids.owner }}")), TemplateNamespaces::Entities);
        let v4 = compile(UriForm::Whole(source("{{ ids.owner }}")), TemplateNamespaces::V4);

        // Under the entity namespaces `ids` is the identifiers a record produced, no field of the record.
        assert_eq!(entities.0.uri_source_reads(&entities.1.unwrap()), SourceReads::nothing());
        assert_eq!(v4.0.uri_source_reads(&v4.1.unwrap()), keys(&["ids"]));
    }

    #[test]
    fn every_compiled_form_keeps_the_namespaces_it_was_compiled_under() {
        let literal = UriForm::Literal(NgsiLdUri::parse("urn:ngsi-ld:T:1".to_owned()).unwrap());
        for namespaces in [TemplateNamespaces::V4, TemplateNamespaces::Entities] {
            for form in [
                literal.clone(),
                UriForm::Whole(source("{{ uri }}")),
                UriForm::Rendered(source("{% if a %}{{ a }}{% endif %}")),
            ] {
                let (_, compiled) = compile(form, namespaces);

                assert_eq!(compiled.unwrap().namespaces(), namespaces);
            }
        }
    }

    #[test]
    fn a_rendered_template_keeps_the_namespaces_it_was_compiled_under() {
        let text = "{% if a %}{{ a }}{% endif %}";

        for namespaces in [TemplateNamespaces::V4, TemplateNamespaces::Entities] {
            let (_, compiled) = compile(UriForm::Rendered(source(text)), namespaces);

            assert!(
                matches!(compiled.unwrap().form(), CompiledUriForm::Rendered(registered) if registered.namespaces == namespaces),
                "{namespaces:?}"
            );
        }
    }

    #[test]
    fn a_whole_expression_that_cannot_be_compiled_is_refused_naming_the_template() {
        let (_, compiled) = compile(UriForm::Whole(source("{{ a | upper ")), TemplateNamespaces::Entities);

        assert_eq!(compiled.unwrap_err().template(), &source("{{ a | upper "));
    }

    #[test]
    fn an_expression_of_a_composite_that_cannot_be_compiled_is_refused_naming_that_expression() {
        let parts = vec1![
            literal("urn:ngsi-ld:T:"),
            UriPart::Expression {
                template: source("{{ x }}"),
                insertion: Insertion::Encoded,
            },
            UriPart::Expression {
                template: source("{{ a | upper "),
                insertion: Insertion::Encoded,
            },
        ];

        let (_, compiled) = compile(UriForm::Composite(parts), TemplateNamespaces::Entities);

        assert_eq!(compiled.unwrap_err().template(), &source("{{ a | upper "));
    }

    #[test]
    fn a_filter_section_body_that_cannot_be_compiled_is_refused_naming_that_template() {
        let section = FilterSection::new(DirectFilter::AsciiId, vec1![source("{{ x }}"), source("{{ a | upper ")]);

        let (_, compiled) = compile(UriForm::Composite(vec1![UriPart::Section(section)]), TemplateNamespaces::Entities);

        assert_eq!(compiled.unwrap_err().template(), &source("{{ a | upper "));
    }

    #[test]
    fn a_rendered_template_calling_a_filter_its_namespaces_lack_is_refused() {
        let text = "{% if a %}{{ a | json_decode }}{% endif %}";

        let (_, refused) = compile(UriForm::Rendered(source(text)), TemplateNamespaces::Entities);
        let (_, admitted) = compile(UriForm::Rendered(source(text)), TemplateNamespaces::V4);

        assert!(matches!(
            *refused.unwrap_err(),
            TemplateCompileError::V4OnlyFilter {
                filter: V4Filter::JsonDecode,
                ..
            }
        ));
        assert!(admitted.is_ok());
    }

    #[test]
    fn a_rendered_template_joining_two_names_with_an_unspaced_hyphen_is_refused() {
        let text = "{% if a %}{{ station-id }}{% endif %}";

        let (_, compiled) = compile(UriForm::Rendered(source(text)), TemplateNamespaces::Entities);

        assert!(matches!(*compiled.unwrap_err(), TemplateCompileError::AmbiguousHyphen { .. }));
    }

    #[test]
    fn a_rendered_template_the_engine_cannot_parse_is_refused_naming_the_template() {
        let text = "{% if a %}urn:ngsi-ld:T:{{ a }}";

        let (_, compiled) = compile(UriForm::Rendered(source(text)), TemplateNamespaces::Entities);

        assert_eq!(compiled.unwrap_err().template(), &source(text));
    }
}

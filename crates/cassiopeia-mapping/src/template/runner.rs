use crate::{
    source_reads::SourceReads,
    template::{
        CompiledTemplate,
        TemplatePart,
        TemplateSource,
        compile_diagnosis::diagnose,
        compile_error::TemplateCompileError,
        contrib,
        date_shift_call::refused_shift,
        direct_form,
        filter,
        function,
        guard_reads::with_optional_guard_reads,
        identifier_lint::ambiguous_hyphen,
        registered_template::RegisteredTemplate,
        registrar::Registrar,
        resolver::TemplateResolver,
        template_name::TemplateName,
        template_namespaces::TemplateNamespaces,
        template_origin::TemplateOrigin,
        time_filter_call::refused_time_reading,
        uri::uri_escape,
        value_expression,
        vocabulary::Vocabulary,
    },
    template_location::TemplateLocation,
};
use std::sync::Arc;
use tera::Tera;

/// Compiles mapping template expressions and owns the Tera engine the complex ones register with.
///
/// Compilation happens once, at mapping load time; the resulting `TemplateResolver` is what the
/// per-record path uses.
#[derive(Clone)]
pub struct TemplateRunner {
    /// The engine every template that needs Tera is registered with.
    tera: Arc<Tera>,
    /// The names of the filters, functions, and tests registered with the engine, which a misspelt
    /// name is matched against.
    vocabulary: Arc<Vocabulary>,
}

impl Default for TemplateRunner {
    fn default() -> TemplateRunner {
        TemplateRunner::new()
    }
}

impl TemplateRunner {
    /// Builds a runner with every Cassiopeia filter registered, and the encoding rule of URI templates
    /// installed as the escape of every template registered as one (see [`uri_escape`]).
    #[must_use]
    pub fn new() -> TemplateRunner {
        let mut registrar = Registrar::with_engine_builtins();
        filter::register(&mut registrar);
        function::register(&mut registrar);
        contrib::register(&mut registrar);
        let (mut tera, vocabulary) = registrar.finish();
        uri_escape::install(&mut tera);

        TemplateRunner {
            tera: Arc::new(tera),
            vocabulary: Arc::new(vocabulary),
        }
    }

    /// The engine every template that needs Tera is registered with, for a compile step of this crate
    /// that registers a template of its own kind.
    pub(crate) const fn engine(&mut self) -> &mut Arc<Tera> {
        &mut self.tera
    }

    /// The names registered with the engine, which a misspelt name is matched against.
    pub(crate) const fn vocabulary(&self) -> &Arc<Vocabulary> {
        &self.vocabulary
    }

    /// Hands out a lock-free resolver sharing this runner's engine.
    ///
    /// Call once every template has been compiled: templates registered afterwards are visible to
    /// resolvers taken later, not to ones already handed out.
    #[must_use]
    pub fn resolver(&self) -> TemplateResolver {
        TemplateResolver::new(Arc::clone(&self.tera))
    }

    /// Classifies one template expression declared at `location` and, when it needs Tera, registers
    /// it with the engine, to be read under `namespaces`, every read beneath a name in its conditions
    /// made optional, so a condition reads a member missing at any depth as false.
    ///
    /// # Errors
    /// Returns a [`TemplateCompileError`], boxed so the `Result` every template passes through stays
    /// small, when the expression needs Tera and either joins two names with an unspaced hyphen,
    /// which Tera would silently read as a subtraction, calls a filter `namespaces` does not hold, or
    /// Tera will not register it as written: a syntax error, such as an unclosed `{{`, `{%`, or `{#`,
    /// a name Tera cannot read, or a filter, function, or test that is not registered.
    pub fn compile(
        &mut self,
        source: &TemplateSource,
        location: &TemplateLocation,
        namespaces: TemplateNamespaces,
    ) -> Result<CompiledTemplate, Box<TemplateCompileError>> {
        let text = source.as_str();

        // Literals, lone field references, and concatenations of the two resolve without Tera on
        // the per-record path; only what that grammar rejects is registered with the engine.
        if let Some(direct) = direct_form::compile(source, location, namespaces) {
            return Ok(direct);
        }
        Self::check_engine_template(source, namespaces)?;

        // The registered template outlives the mapping the expression and its location are
        // borrowed from.
        let registered = |name| RegisteredTemplate {
            name,
            origin: TemplateOrigin::new(source.clone(), location.clone()),
            namespaces,
        };
        let name = TemplateName::for_source(text);
        let engine_text = with_optional_guard_reads(text);
        let tera = Arc::make_mut(&mut self.tera);
        // Registering the same expression twice is not an error: the name is a digest of the
        // expression, so a repeat registration replaces an identical template. The typed form is
        // derived from the source alone, so a digest of the source still names it uniquely.
        if let Some(typed) = value_expression::typed_form(&engine_text)
            && tera.add_raw_template(name.as_str(), &typed).is_ok()
        {
            return Ok(CompiledTemplate::Expression(registered(name)));
        }
        // A source the typed rewrite does not apply to, or whose typed form Tera will not parse,
        // renders without it: to text. The typed form can fail where the source parses, since its
        // added parentheses count against Tera's expression nesting limit, so only registering the
        // template without it (see `register_engine_text`) decides whether the expression is
        // valid. A failed registration leaves the engine as it was.
        match Self::register_engine_text(tera, &name, text, &engine_text) {
            Ok(()) => Ok(CompiledTemplate::Complex(registered(name))),
            Err(engine) => Err(Box::new(diagnose(source, engine, &self.vocabulary))),
        }
    }

    /// Registers `engine_text`, the text the engine renders the template `source` as, under `name`,
    /// or `source` as written when Tera refuses the engine text.
    ///
    /// The engine text only makes the reads of conditions optional (see
    /// [`with_optional_guard_reads`]), which Tera parses wherever it parses the plain read. Should
    /// Tera refuse the engine text all the same, a template it accepts as written still loads, and
    /// renders as written.
    ///
    /// # Errors
    /// Returns Tera's refusal of `source` as written, which Tera positions in the template as the
    /// author wrote it.
    pub(crate) fn register_engine_text(tera: &mut Tera, name: &TemplateName, source: &str, engine_text: &str) -> Result<(), tera::Error> {
        match tera.add_raw_template(name.as_str(), engine_text) {
            Ok(()) => Ok(()),
            Err(refusal) if engine_text == source => Err(refusal),
            // Tera positions a refusal in the text it was given, so the source as written is
            // registered in its place, for a refusal to point into the author's text.
            Err(_) => tera.add_raw_template(name.as_str(), source),
        }
    }

    /// Refuses a template the engine would render that joins two names with an unspaced hyphen,
    /// calls a filter `namespaces` does not hold, or applies `date_shift` with arguments no record can
    /// shift a time by, before the engine sees it.
    ///
    /// # Errors
    /// Returns [`TemplateCompileError::AmbiguousHyphen`], [`TemplateCompileError::V4OnlyFilter`],
    /// [`TemplateCompileError::DateShiftArguments`], or [`TemplateCompileError::TimeFilterArguments`].
    pub(crate) fn check_engine_template(source: &TemplateSource, namespaces: TemplateNamespaces) -> Result<(), Box<TemplateCompileError>> {
        let text = source.as_str();
        if let Some(reference) = ambiguous_hyphen(text) {
            return Err(Box::new(TemplateCompileError::AmbiguousHyphen {
                // The error outlives the mapping the expression is borrowed from.
                template: source.clone(),
                reference,
            }));
        }
        if let Some(filter) = namespaces.refused_filter(text) {
            return Err(Box::new(TemplateCompileError::V4OnlyFilter {
                // The error outlives the mapping the expression is borrowed from.
                template: source.clone(),
                filter,
            }));
        }
        if let Some(shift) = refused_shift(text) {
            return Err(Box::new(TemplateCompileError::DateShiftArguments {
                // The error outlives the mapping the expression is borrowed from.
                template: source.clone(),
                shift,
            }));
        }
        if let Some((filter, refusal)) = refused_time_reading(text) {
            return Err(Box::new(TemplateCompileError::TimeFilterArguments {
                // The error outlives the mapping the expression is borrowed from.
                template: source.clone(),
                filter,
                refusal,
            }));
        }
        Ok(())
    }

    /// The top-level source keys a template this runner compiled reads (see [`SourceReads`]).
    ///
    /// A direct form reads the first segment of the field each of its plain references reads; a
    /// template the engine renders reads what the engine reports for it. A template the engine does
    /// not hold, which only a template compiled by another runner can be, is taken to read
    /// everything, since nothing narrower can be shown.
    #[must_use]
    pub fn source_reads(&self, template: &CompiledTemplate) -> SourceReads {
        match template {
            CompiledTemplate::Static(_) => SourceReads::nothing(),
            CompiledTemplate::Simple { reference, .. } => SourceReads::of_reference(reference),
            CompiledTemplate::Composite { parts, .. } => {
                let mut reads = SourceReads::nothing();
                for part in parts {
                    match part {
                        TemplatePart::Static(_) => {}
                        TemplatePart::Dynamic(reference) => reads.absorb(SourceReads::of_reference(reference)),
                    }
                }
                reads
            }
            CompiledTemplate::Expression(registered) | CompiledTemplate::Complex(registered) => self.registered_source_reads(registered),
        }
    }

    /// The top-level source keys a template this runner registered with the engine reads, from the
    /// variables the engine reports for it, or every key when the engine does not hold it.
    pub(crate) fn registered_source_reads(&self, registered: &RegisteredTemplate) -> SourceReads {
        self.tera
            .get_template_variables(registered.name.as_str())
            .map_or(SourceReads::Everything, |variables| {
                SourceReads::of_engine_template(variables, registered.origin.source.as_str(), registered.namespaces)
            })
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        source_reads::{SourceKey, SourceReads},
        template::{
            CompiledTemplate,
            TemplatePart,
            TemplateSource,
            compile_error::TemplateCompileError,
            error::ResolutionFailure,
            input_reading::InputReading,
            runner::TemplateRunner,
            template_input::TemplateInput,
            template_name::TemplateName,
            template_namespaces::TemplateNamespaces,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value as JsonValue, json};
    use std::{error::Error, path::Path, sync::Arc};
    use tera::{Context, Tera};

    fn location() -> TemplateLocation {
        TemplateLocation::new(Arc::from(Path::new("sensor.json5")), TemplateSite::EntityName)
    }

    fn compile(source: &str) -> (TemplateRunner, CompiledTemplate) {
        let mut runner = TemplateRunner::new();
        let compiled = runner.compile(&TemplateSource::new(source), &location(), TemplateNamespaces::V4).unwrap();

        (runner, compiled)
    }

    fn compile_error(source: &str) -> TemplateCompileError {
        *TemplateRunner::new()
            .compile(&TemplateSource::new(source), &location(), TemplateNamespaces::V4)
            .unwrap_err()
    }

    /// An expression wrapped in `depth` pairs of parentheses, filtered so it takes the Tera path.
    fn parenthesised(depth: usize) -> String {
        format!("{{{{ {}a | upper{} }}}}", "(".repeat(depth), ")".repeat(depth))
    }

    fn resolve(source: &str, data: &JsonValue) -> JsonValue {
        resolve_with(source, data, &InputReading::none())
    }

    fn resolve_with(source: &str, data: &JsonValue, variables: &InputReading) -> JsonValue {
        let (runner, compiled) = compile(source);

        runner
            .resolver()
            .resolve(&compiled, TemplateInput::new(data, variables), &mut OmittedNulls::default())
            .unwrap()
    }

    /// Run variables holding the single variable `name`.
    fn one_variable(name: &str, value: JsonValue) -> InputReading {
        let mut variables = Map::new();
        variables.insert(name.to_string(), value);
        InputReading::new(variables, None)
    }

    #[test]
    fn an_expression_without_interpolation_compiles_to_a_literal() {
        let (_, compiled) = compile("Start");

        assert!(matches!(compiled, CompiledTemplate::Static(literal) if literal == "Start"));
    }

    #[test]
    fn a_lone_field_reference_compiles_to_a_direct_lookup() {
        let (_, compiled) = compile("{{ id }}");

        assert!(matches!(compiled, CompiledTemplate::Simple { reference: key, .. } if key.path().as_str() == "id"));
    }

    #[test]
    fn a_prefixed_field_reference_compiles_to_a_concatenation() {
        let (_, compiled) = compile("Station-{{ id }}");

        assert!(matches!(compiled, CompiledTemplate::Composite { parts, .. } if parts.len() == 2));
    }

    #[test]
    fn a_lone_filtered_expression_compiles_to_a_typed_tera_template() {
        let (_, compiled) = compile("{{ name | upper }}");

        assert!(matches!(compiled, CompiledTemplate::Expression(_)));
    }

    #[test]
    fn a_guarded_expression_compiles_to_a_typed_tera_template() {
        let (_, compiled) = compile("{% if name %}{{ name | upper }}{% endif %}");

        assert!(matches!(compiled, CompiledTemplate::Expression(_)));
    }

    #[test]
    fn a_conditional_with_literal_text_compiles_to_a_textual_tera_template() {
        let (_, compiled) = compile("{% if name %}{{ name }}{% else %}none{% endif %}");

        assert!(matches!(compiled, CompiledTemplate::Complex(_)));
    }

    #[test]
    fn a_split_expression_resolves_to_an_array() {
        assert_eq!(
            resolve(r#"{{ this[2] | split(pat=" ") }}"#, &json!({"0": "India", "1": "IN", "2": "BS IN"})),
            json!(["BS", "IN"])
        );
        assert_eq!(
            resolve(r#"{{ this[2] | split(pat=" ") }}"#, &json!({"0": "United Kingdom", "1": "GB", "2": "UK"})),
            json!(["UK"])
        );
    }

    #[test]
    fn a_json_decode_expression_resolves_to_the_decoded_value() {
        assert_eq!(resolve("{{ codes | json_decode }}", &json!({"codes": r#"["BS","IN"]"#})), json!(["BS", "IN"]));
        assert_eq!(resolve("{{ payload | json_decode }}", &json!({"payload": r#"{"a":1}"#})), json!({"a": 1}));
    }

    #[test]
    fn a_tera_template_mixing_text_and_an_expression_still_resolves_to_a_string() {
        assert_eq!(resolve("Station-{{ id | upper }}", &json!({"id": "a1"})), json!("Station-A1"));
    }

    #[test]
    fn a_suppressed_guard_resolves_to_null() {
        let source = r#"{% if this[2] %}{{ this[2] | split(pat=" ") }}{% endif %}"#;

        assert_eq!(resolve(source, &json!({"0": "Bonaire", "1": "BQ", "2": null})), JsonValue::Null);
        assert_eq!(resolve(source, &json!({"0": "Bonaire", "1": "BQ", "2": ""})), JsonValue::Null);
        assert_eq!(resolve(source, &json!({"0": "India", "1": "IN", "2": "BS IN"})), json!(["BS", "IN"]));
    }

    #[test]
    fn a_condition_reads_a_member_missing_at_any_depth_or_beneath_a_null_as_false() {
        for source in ["{% if a.b.c %}y{% else %}n{% endif %}", "{% if a['k-1'].c %}y{% else %}n{% endif %}"] {
            for (record, expected) in [
                (json!({}), "n"),
                (json!({"a": {}}), "n"),
                (json!({"a": {"b": null, "k-1": null}}), "n"),
                (json!({"a": {"b": {"c": 1}, "k-1": {"c": 1}}}), "y"),
            ] {
                assert_eq!(resolve(source, &record), json!(expected), "{source} over {record}");
            }
        }
    }

    #[test]
    fn an_elif_condition_reading_a_missing_member_is_false_too() {
        let source = "{% if a.x.t %}{{ a.x.t }}{% elif a.y.t %}{{ a.y.t }}{% else %}none{% endif %}";

        assert_eq!(resolve(source, &json!({"a": {"y": {"t": "late"}}})), json!("late"));
        assert_eq!(resolve(source, &json!({"a": {}})), json!("none"));
    }

    #[test]
    fn the_one_expression_behind_a_guard_over_a_nested_member_keeps_its_type() {
        let source = "{% if a['k-1'].v %}{{ a['k-1'].v }}{% endif %}";

        assert_eq!(resolve(source, &json!({"a": {"k-1": {"v": 41.5}}})), json!(41.5));
        assert_eq!(resolve(source, &json!({"a": {}})), JsonValue::Null);
    }

    #[test]
    fn printing_a_member_beneath_a_missing_one_still_fails_naming_the_part_the_record_lacks() {
        let (runner, compiled) = compile("{% if a.x %}y{% endif %}{{ a.b.c }}");
        let record = json!({"a": {}});
        let variables = InputReading::none();

        let error = runner
            .resolver()
            .resolve(&compiled, TemplateInput::new(&record, &variables), &mut OmittedNulls::default())
            .unwrap_err();

        assert!(
            matches!(error.failure.as_ref(), ResolutionFailure::MissingField { field, .. } if field.as_str() == "a.b"),
            "{error:?}"
        );
    }

    #[test]
    fn a_template_whose_engine_text_tera_refuses_is_registered_as_written() {
        let mut tera = Tera::default();
        let name = TemplateName::for_source("{{ a }}");
        let mut context = Context::new();
        context.insert("a", &"x");

        assert!(TemplateRunner::register_engine_text(&mut tera, &name, "{{ a }}", "{{ a b }}").is_ok());
        assert_eq!(tera.render(name.as_str(), &context).unwrap(), "x");
    }

    #[test]
    fn a_template_refused_after_a_guard_is_refused_at_the_column_the_author_wrote() {
        let error = compile_error("{% if a.b %}{{ x y }}{% endif %}");

        assert!(matches!(error, TemplateCompileError::Syntax { .. }), "{error:?}");
        assert!(error.to_string().contains("is not valid template syntax at column 18"), "{error}");
    }

    #[test]
    fn an_arithmetic_expression_keeps_its_numeric_type() {
        assert_eq!(resolve("{{ a | int + b | int }}", &json!({"a": "1", "b": "2"})), json!(3));
    }

    #[test]
    fn a_concatenation_operator_is_encoded_whole() {
        // Without the parentheses the encoding filter would bind to `b | upper` alone.
        assert_eq!(resolve("{{ a ~ '-' ~ b | upper }}", &json!({"a": "x", "b": "y"})), json!("x-Y"));
    }

    #[test]
    fn a_bracketed_field_name_does_not_force_the_tera_path() {
        let (_, compiled) = compile("{{ this['CO(GT)'] }}");

        assert!(matches!(compiled, CompiledTemplate::Simple { reference: key, .. } if key.path().as_str() == "CO(GT)"));
    }

    #[test]
    fn a_positional_accessor_compiles_to_a_direct_lookup() {
        let (_, compiled) = compile("{{ this[4] }}");

        assert!(matches!(compiled, CompiledTemplate::Simple { reference: key, .. } if key.path().as_str() == "4"));
    }

    #[test]
    fn a_positional_accessor_reads_the_indexed_column() {
        assert_eq!(resolve("{{ this[2] }}", &json!({"0": "a", "1": "b", "2": "c"})), json!("c"));
    }

    #[test]
    fn a_conditional_reads_a_positional_column_through_tera() {
        let data = json!({"0": "1", "1": "GKA"});

        assert_eq!(resolve("{% if this[1] %}{{ this[1] }}{% else %}none{% endif %}", &data), json!("GKA"));
    }

    #[test]
    fn a_bare_var_reference_reads_the_run_variables() {
        let variables = one_variable("valid_from", json!("2026-08-04T16:00:00Z"));

        assert_eq!(
            resolve_with("{{ vars.valid_from }}", &json!({"id": 1}), &variables),
            json!("2026-08-04T16:00:00Z")
        );
    }

    #[test]
    fn a_filtered_var_reference_resolves_through_tera() {
        let variables = one_variable("name", json!("senlab"));

        assert_eq!(resolve_with("{{ vars.name | upper }}", &json!({"id": 1}), &variables), json!("SENLAB"));
    }

    #[test]
    fn the_run_variables_do_not_disturb_positional_this_access() {
        let variables = one_variable("x", json!("y"));
        let data = json!({"0": "1", "1": "GKA"});

        assert_eq!(
            resolve_with("{% if this[1] %}{{ this[1] }}{% else %}none{% endif %}", &data, &variables),
            json!("GKA")
        );
    }

    #[test]
    fn a_direct_lookup_of_a_run_variable_reads_what_tera_reads() {
        let variables = one_variable("x", json!(13));
        let data = json!({"vars": {"x": "from the source"}});

        assert_eq!(resolve_with("{{ vars.x }}", &data, &variables), json!(13));
        assert_eq!(resolve_with("{{ vars.x | json_encode | json_decode }}", &data, &variables), json!(13));
    }

    #[test]
    fn a_literal_resolves_to_itself_regardless_of_the_record() {
        assert_eq!(resolve("Start", &json!({})), json!("Start"));
    }

    #[test]
    fn a_direct_lookup_preserves_the_source_value_type() {
        assert_eq!(resolve("{{ count }}", &json!({"count": 7})), json!(7));
    }

    #[test]
    fn a_direct_lookup_of_a_missing_field_resolves_to_null() {
        assert_eq!(resolve("{{ missing }}", &json!({})), JsonValue::Null);
    }

    #[test]
    fn a_concatenation_stringifies_non_string_field_values() {
        assert_eq!(resolve("Station-{{ id }}", &json!({"id": 42})), json!("Station-42"));
    }

    #[test]
    fn a_concatenation_reads_a_nested_path() {
        let data = json!({"properties": {"code": "SI"}});

        assert_eq!(resolve("code:{{ properties.code }}", &data), json!("code:SI"));
    }

    #[test]
    fn a_tera_expression_applies_its_filter() {
        assert_eq!(resolve("{{ name | upper }}", &json!({"name": "sensor"})), json!("SENSOR"));
    }

    #[test]
    fn a_tera_expression_reaches_a_bracketed_field_name() {
        let data = json!({"CO(GT)": " 2.6 "});

        assert_eq!(resolve("{{ this['CO(GT)'] | trim }}", &data), json!("2.6"));
    }

    #[test]
    fn the_clean_filter_is_registered() {
        let data = json!({"name": "Main   Street "});

        assert_eq!(resolve("{{ name | clean }}", &data), json!("Main Street"));
    }

    #[test]
    fn compiling_the_same_expression_twice_yields_the_same_template_name() {
        let mut runner = TemplateRunner::new();
        let first = runner
            .compile(&TemplateSource::new("{{ name | upper }}"), &location(), TemplateNamespaces::V4)
            .unwrap();
        let second = runner
            .compile(&TemplateSource::new("{{ name | upper }}"), &location(), TemplateNamespaces::V4)
            .unwrap();

        match (first, second) {
            (CompiledTemplate::Expression(first), CompiledTemplate::Expression(second)) => assert_eq!(first, second),
            other => panic!("expected two expression templates, got {other:?}"),
        }
    }

    #[test]
    fn a_resolver_taken_after_compilation_can_render_the_registered_template() {
        let mut runner = TemplateRunner::new();
        let compiled = runner
            .compile(&TemplateSource::new("{{ value | upper }}"), &location(), TemplateNamespaces::V4)
            .unwrap();
        let resolver = runner.resolver();

        assert_eq!(
            resolver
                .resolve(
                    &compiled,
                    TemplateInput::new(&json!({"value": "x"}), &InputReading::none()),
                    &mut OmittedNulls::default()
                )
                .unwrap(),
            json!("X")
        );
    }

    #[test]
    fn rendering_an_expression_over_a_missing_field_is_an_error() {
        let (runner, compiled) = compile("{{ missing | upper }}");

        assert!(
            runner
                .resolver()
                .resolve(&compiled, TemplateInput::new(&json!({}), &InputReading::none()), &mut OmittedNulls::default())
                .is_err()
        );
    }

    #[test]
    fn an_unclosed_expression_is_a_compile_error_naming_the_template_and_chaining_the_engine_report() {
        let error = compile_error("{{ a | upper ");

        assert_eq!(error.template(), &TemplateSource::new("{{ a | upper "));
        assert!(error.to_string().contains("{{ a | upper "));
        assert!(
            error
                .source()
                .expect("the engine report is chained")
                .to_string()
                .contains("Unexpected end of input")
        );
    }

    #[test]
    fn an_unclosed_conditional_is_a_compile_error() {
        // The typed rewrite applies to this shape and fails too; the error reports the source as
        // written, not the rewrite.
        let error = compile_error("{% if a %}{{ a | upper }}");

        assert_eq!(error.template(), &TemplateSource::new("{% if a %}{{ a | upper }}"));
        assert!(error.to_string().contains("{% if a %}{{ a | upper }}"));
        assert!(error.source().expect("the engine report is chained").to_string().starts_with("Tera: "));
    }

    #[test]
    fn an_unregistered_filter_is_a_compile_error() {
        let error = compile_error("{{ a | no_such_filter }}");

        assert!(error.source().expect("the engine report is chained").to_string().contains("no_such_filter"));
    }

    #[test]
    fn an_expression_whose_typed_rewrite_exceeds_the_nesting_limit_compiles_as_written() {
        // Tera allows 40 nested expression levels. The expression body sits one level in, so 39
        // pairs of parentheses parse as written while the rewrite's extra pair does not.
        let source = parenthesised(39);
        let (runner, compiled) = compile(&source);

        assert!(matches!(compiled, CompiledTemplate::Complex(_)));
        assert_eq!(
            runner
                .resolver()
                .resolve(
                    &compiled,
                    TemplateInput::new(&json!({"a": "x"}), &InputReading::none()),
                    &mut OmittedNulls::default()
                )
                .unwrap(),
            json!("X")
        );
    }

    #[test]
    fn an_expression_past_the_nesting_limit_as_written_is_a_compile_error() {
        assert_eq!(compile_error(&parenthesised(40)).template(), &TemplateSource::new(parenthesised(40)));
    }

    #[test]
    fn a_loop_compiles_to_a_textual_tera_template_that_renders_every_iteration() {
        let source = "{% for x in xs %}{{ x }} {% endfor %}";
        let (_, compiled) = compile(source);

        assert!(matches!(compiled, CompiledTemplate::Complex(_)));
        assert_eq!(resolve(source, &json!({"xs": ["a", "b"]})), json!("a b "));
    }

    #[test]
    fn a_conditional_written_without_spaces_compiles_to_a_typed_tera_template() {
        let source = "{%if a%}{{ a }}{%endif%}";
        let (_, compiled) = compile(source);

        assert!(matches!(compiled, CompiledTemplate::Expression(_)));
        assert_eq!(resolve(source, &json!({"a": "x"})), json!("x"));
    }

    #[test]
    fn an_assignment_compiles_to_a_typed_tera_template() {
        let source = "{% set x = a %}{{ x }}";
        let (_, compiled) = compile(source);

        assert!(matches!(compiled, CompiledTemplate::Expression(_)));
        assert_eq!(resolve(source, &json!({"a": 5})), json!(5));
    }

    #[test]
    fn a_comment_beside_a_field_reference_compiles_to_a_typed_tera_template() {
        let source = "{# note #}{{ a }}";
        let (_, compiled) = compile(source);

        assert!(matches!(compiled, CompiledTemplate::Expression(_)));
        assert_eq!(resolve(source, &json!({"a": 5})), json!(5));
    }

    #[test]
    fn an_unfiltered_arithmetic_expression_resolves_to_a_number() {
        let (_, compiled) = compile("{{ a + 1 }}");

        assert!(matches!(compiled, CompiledTemplate::Expression(_)));
        assert_eq!(resolve("{{ a + 1 }}", &json!({"a": 2})), json!(3));
    }

    #[test]
    fn an_unfiltered_concatenation_compiles_to_a_typed_tera_template() {
        let (_, compiled) = compile("{{ a ~ '-' ~ b }}");

        assert!(matches!(compiled, CompiledTemplate::Expression(_)));
        assert_eq!(resolve("{{ a ~ '-' ~ b }}", &json!({"a": "x", "b": "y"})), json!("x-y"));
    }

    #[test]
    fn literal_expressions_compile_to_typed_tera_templates_yielding_the_literal() {
        assert_eq!(resolve(r#"{{ "lit" }}"#, &json!({"lit": "field"})), json!("lit"));
        assert_eq!(resolve("{{ 42 }}", &json!({})), json!(42));
        assert_eq!(resolve("{{ true }}", &json!({"true": "field"})), json!(true));
        assert_eq!(resolve("{{ none }}", &json!({"none": "field"})), JsonValue::Null);
    }

    #[test]
    fn a_negation_compiles_to_a_typed_tera_template() {
        let (_, compiled) = compile("{{ not a }}");

        assert!(matches!(compiled, CompiledTemplate::Expression(_)));
        assert_eq!(resolve("{{ not a }}", &json!({"a": false})), json!(true));
    }

    #[test]
    fn expressions_that_are_not_a_plain_field_reference_take_the_tera_path() {
        for source in [
            "{{ a * 2 }}",
            "{{ a == b }}",
            "{{ a . b }}",
            "{{ a['b'] }}",
            "{{ this }}",
            "{{ this.a }}",
            r#"{{ this["a"] }}"#,
            "{{ this['a.b'] }}",
            "{{- a -}}",
            "{{ __tera_context }}",
        ] {
            let (_, compiled) = compile(source);

            assert!(
                matches!(compiled, CompiledTemplate::Expression(_) | CompiledTemplate::Complex(_)),
                "{source}: {compiled:?}"
            );
        }
    }

    #[test]
    fn a_field_reference_reached_through_tera_reads_what_a_direct_lookup_would() {
        let data = json!({"a": {"b": 1}, "this": "shadowed", "a.b": "flat"});

        assert_eq!(resolve("{{ a . b }}", &data), json!(1));
        assert_eq!(resolve("{{ a['b'] }}", &data), json!(1));
        assert_eq!(resolve("{{ this.a.b }}", &data), json!(1));
        assert_eq!(resolve("{{ this['a.b'] }}", &data), json!("flat"));
        assert_eq!(resolve("{{- a.b -}}", &data), json!(1));
    }

    #[test]
    fn a_direct_lookup_reads_what_tera_reads_for_the_same_reference() {
        let named = json!({
            "and": 1, "in": 2, "is": 3, "or": 4, "loop": 5, "self": 6, "context": 7,
            "a": {"not": 8, "none": 9, "b": {"c": 10}}, "CO(GT)": 11, "": 12,
        });
        let positional = json!({"0": "zero", "1": "one", "7": "seven", "2": "two", "3": "three", "4": "four", "5": "five", "6": "six"});

        for (reference, data) in [
            ("and", &named),
            ("in", &named),
            ("is", &named),
            ("or", &named),
            ("loop", &named),
            ("self", &named),
            ("context", &named),
            ("a.not", &named),
            ("a.none", &named),
            ("a.b.c", &named),
            ("this['CO(GT)']", &named),
            ("this['']", &named),
            ("this[1]", &positional),
            ("this[007]", &positional),
        ] {
            let (_, direct) = compile(&format!("{{{{ {reference} }}}}"));
            assert!(matches!(direct, CompiledTemplate::Simple { .. }), "{reference}: {direct:?}");

            // The identity filter pair forces the same reference through Tera.
            let through_tera = format!("{{{{ {reference} | json_encode | json_decode }}}}");
            assert_eq!(resolve(&format!("{{{{ {reference} }}}}"), data), resolve(&through_tera, data), "{reference}");
        }
    }

    #[test]
    fn a_dotted_path_compiles_to_a_direct_lookup() {
        let (_, compiled) = compile("{{ a.b.c }}");

        assert!(matches!(compiled, CompiledTemplate::Simple { reference: key, .. } if key.path().as_str() == "a.b.c"));
    }

    #[test]
    fn the_whole_record_reference_compiles_to_a_direct_lookup() {
        let (_, compiled) = compile("{{ context }}");

        assert!(matches!(compiled, CompiledTemplate::Simple { reference: key, .. } if key.path().as_str() == "context"));
    }

    #[test]
    fn whitespace_around_a_field_reference_compiles_to_the_same_direct_lookup() {
        for source in ["{{   id   }}", "{{id}}", "{{\n\tid\n}}"] {
            let (_, compiled) = compile(source);

            assert!(
                matches!(&compiled, CompiledTemplate::Simple { reference: key, .. } if key.path().as_str() == "id"),
                "{source}: {compiled:?}"
            );
        }
    }

    #[test]
    fn a_positional_accessor_with_leading_zeros_names_the_column_tera_would_index() {
        let (_, compiled) = compile("{{ this[007] }}");

        assert!(matches!(compiled, CompiledTemplate::Simple { reference: key, .. } if key.path().as_str() == "7"));
    }

    #[test]
    fn literal_text_around_several_field_references_compiles_to_a_concatenation() {
        let (_, compiled) = compile("/{{ country }}/{{ this['City Name'] }}-{{ this[0] }}");

        let CompiledTemplate::Composite { parts, .. } = compiled else {
            panic!("expected a concatenation, got {compiled:?}");
        };
        let rendered: Vec<String> = parts
            .iter()
            .map(|part| match part {
                TemplatePart::Static(literal) => format!("static:{literal}"),
                TemplatePart::Dynamic(key) => format!("field:{key}"),
            })
            .collect();
        assert_eq!(rendered, ["static:/", "field:country", "static:/", "field:City Name", "static:-", "field:0"]);
    }

    #[test]
    fn a_closing_brace_after_a_field_reference_stays_literal_text_as_tera_reads_it() {
        assert_eq!(resolve("{{ a }}}", &json!({"a": "x"})), json!("x}"));
    }

    #[test]
    fn an_unclosed_field_reference_is_a_compile_error() {
        for source in ["Station-{{ id", "{{ a", "{{ a }} and {{ b"] {
            assert_eq!(compile_error(source).template(), &TemplateSource::new(source), "{source}");
        }
    }

    #[test]
    fn an_unclosed_tag_or_comment_is_a_compile_error() {
        for source in ["{%if a%}{{ a }}", "{% for x in xs %}{{ x }}", "{# note {{ a }}", "{% if a %}"] {
            assert_eq!(compile_error(source).template(), &TemplateSource::new(source), "{source}");
        }
    }

    #[test]
    fn an_expression_tera_cannot_parse_is_a_compile_error() {
        for source in ["{{ a.0 }}", "{{ a b }}", "{{ not }}", "{{ a.true }}"] {
            assert_eq!(compile_error(source).template(), &TemplateSource::new(source), "{source}");
        }
    }

    #[test]
    fn a_test_given_a_positional_argument_is_a_syntax_error_whose_engine_report_expects_a_name() {
        let error = compile_error("{% if k is starting_with('Zeit-') %}yes{% endif %}");

        assert!(matches!(error, TemplateCompileError::Syntax { .. }), "{error:?}");
        assert!(error.to_string().contains("is not valid template syntax at column"), "{error}");
        assert!(
            error
                .source()
                .expect("the engine report is chained")
                .to_string()
                .contains("Found string but expected identifier."),
            "{error:?}"
        );
        assert!(matches!(
            compile("{% if k is starting_with(pat='Zeit-') %}yes{% endif %}").1,
            CompiledTemplate::Complex(_)
        ));
    }

    #[test]
    fn two_unspaced_closing_braces_end_the_expression_so_a_nested_map_literal_closed_by_them_is_a_compile_error() {
        let source = "{{ {'outer': {'inner': x}} }}";

        assert_eq!(compile_error(source).template(), &TemplateSource::new(source));
        assert!(matches!(compile("{{ {'outer': {'inner': x} } }}").1, CompiledTemplate::Expression(_)));
    }

    #[test]
    fn a_failed_compilation_leaves_earlier_templates_renderable() {
        let mut runner = TemplateRunner::new();
        let compiled = runner
            .compile(&TemplateSource::new("{{ value | upper }}"), &location(), TemplateNamespaces::V4)
            .unwrap();
        assert!(
            runner
                .compile(&TemplateSource::new("{{ value | upper "), &location(), TemplateNamespaces::V4)
                .is_err()
        );

        assert_eq!(
            runner
                .resolver()
                .resolve(
                    &compiled,
                    TemplateInput::new(&json!({"value": "x"}), &InputReading::none()),
                    &mut OmittedNulls::default()
                )
                .unwrap(),
            json!("X")
        );
    }

    #[test]
    fn an_unspaced_hyphen_between_names_is_rejected_naming_the_token() {
        for (source, token) in [
            ("{{ station-id }}", "station-id"),
            ("{{ station-id | upper }}", "station-id"),
            ("{% if station-id %}x{% endif %}", "station-id"),
            ("{{ a-b-c }}", "a-b-c"),
        ] {
            assert!(
                matches!(compile_error(source), TemplateCompileError::AmbiguousHyphen { reference, .. } if reference.written() == token),
                "{source}"
            );
        }
    }

    #[test]
    fn a_hyphen_that_is_spaced_numeric_quoted_raw_or_outside_the_delimiters_compiles() {
        for source in [
            "{{ a - b }}",
            "{{ a -b }}",
            "{{ a- b }}",
            "{{ n-1 }}",
            "{{ 1-n }}",
            "{{ this['a-b'] }}",
            r#"{{ "a-b" }}"#,
            "{{ 'x-y' | upper }}",
            "Station-{{ id }}",
            "{{ a }}-{{ b }}",
            "{# a-b #}{{ a }}",
            "{% raw %}{{ a-b }}{% endraw %}",
        ] {
            let mut runner = TemplateRunner::new();
            assert!(
                runner.compile(&TemplateSource::new(source), &location(), TemplateNamespaces::V4).is_ok(),
                "{source}"
            );
        }
    }

    #[test]
    fn a_spaced_hyphen_subtracts_numbers() {
        assert_eq!(resolve("{{ a - b }}", &json!({"a": 5, "b": 2})), json!(3));
    }

    #[test]
    fn a_hyphen_beside_a_number_subtracts_it() {
        assert_eq!(resolve("{{ n-1 }}", &json!({"n": 5})), json!(4));
        assert_eq!(resolve("{{ 10-n }}", &json!({"n": 4})), json!(6));
    }

    #[test]
    fn a_bracketed_hyphenated_key_reads_the_field() {
        assert_eq!(resolve("{{ this['station-id'] | upper }}", &json!({"station-id": "s1"})), json!("S1"));
    }

    #[test]
    fn a_non_ascii_name_inside_an_expression_is_rejected_naming_it_and_chaining_teras_report() {
        for (source, identifier) in [
            ("{{ čas | upper }}", "čas"),
            ("{% if čas %}{{ čas }}{% endif %}", "čas"),
            ("{{ Città ~ '-' }}", "Città"),
        ] {
            let error = compile_error(source);

            assert!(
                matches!(&error, TemplateCompileError::NonAsciiIdentifier { reference, .. } if reference.written() == identifier),
                "{source}: {error:?}"
            );
            assert!(error.to_string().contains(&format!("this['{identifier}']")), "{error}");
            assert!(
                error
                    .source()
                    .expect("Tera's report is chained")
                    .to_string()
                    .starts_with("Tera: Unexpected character")
            );
        }
    }

    #[test]
    fn non_ascii_text_in_a_string_literal_compiles() {
        assert_eq!(resolve(r#"{{ "čas" }}"#, &json!({})), json!("čas"));
        assert_eq!(resolve(r#"{{ x | replace(from="č", to="c") }}"#, &json!({"x": "čas"})), json!("cas"));
    }

    #[test]
    fn a_lone_non_ascii_reference_reads_its_field_without_tera() {
        let (_, compiled) = compile("{{ čas }}");

        assert!(matches!(&compiled, CompiledTemplate::Simple { reference: key, .. } if key.path().as_str() == "čas"));
        assert_eq!(resolve("{{ čas }}", &json!({"čas": "10:00"})), json!("10:00"));
        assert_eq!(resolve("Ura-{{ čas }}", &json!({"čas": "10:00"})), json!("Ura-10:00"));
    }

    #[test]
    fn a_misspelt_filter_is_rejected_suggesting_the_registered_one() {
        assert!(matches!(
            compile_error("{{ t | uper }}"),
            TemplateCompileError::MisspelledCallable { name, suggestion: "upper", .. } if name == "uper"
        ));
        assert!(matches!(
            compile_error("{{ t | json_decod }}"),
            TemplateCompileError::MisspelledCallable { suggestion: "json_decode", .. }
        ));
    }

    #[test]
    fn a_compiled_template_carries_its_source_and_location() {
        let (_, compiled) = compile("{{ name | upper }}");

        let CompiledTemplate::Expression(template) = compiled else {
            panic!("expected a typed Tera template, got {compiled:?}");
        };
        assert_eq!(template.origin.source, TemplateSource::new("{{ name | upper }}"));
        assert_eq!(template.origin.location, location());
    }

    /// The top-level keys the template `source` reads, once compiled.
    fn reads(source: &str) -> SourceReads {
        let (runner, compiled) = compile(source);

        runner.source_reads(&compiled)
    }

    fn keys(names: &[&str]) -> SourceReads {
        SourceReads::Keys(names.iter().map(|name| SourceKey::new(name)).collect())
    }

    #[test]
    fn a_literal_reads_nothing() {
        assert_eq!(reads("Station"), SourceReads::nothing());
    }

    #[test]
    fn a_lone_reference_reads_its_top_level_key() {
        assert_eq!(reads("{{ properties.name }}"), keys(&["properties"]));
    }

    #[test]
    fn a_concatenation_reads_every_key_it_references() {
        assert_eq!(
            reads("{{ country }}-{{ name }}-{{ properties.code }}"),
            keys(&["country", "name", "properties"])
        );
    }

    #[test]
    fn a_quoted_key_and_a_column_index_read_that_key_and_that_column() {
        assert_eq!(reads("{{ this['CO(GT)'] }}"), keys(&["CO(GT)"]));
        assert_eq!(reads("{{ this[3] }}"), keys(&["3"]));
    }

    #[test]
    fn the_whole_record_reference_reads_everything() {
        assert_eq!(reads("{{ context }}"), SourceReads::Everything);
    }

    #[test]
    fn a_filtered_expression_reads_its_variable_and_every_filter_or_function_argument() {
        assert_eq!(reads("{{ name | upper }}"), keys(&["name"]));
        assert_eq!(reads("{{ geohash(lat=latitude, lon=longitude) }}"), keys(&["latitude", "longitude"]));
        assert_eq!(reads("{{ value | default(value=fallback) }}"), keys(&["fallback", "value"]));
    }

    #[test]
    fn a_conditional_reads_every_branch() {
        assert_eq!(
            reads("{% if a %}{{ b }}{% elif c %}{{ d }}{% else %}{{ e }}{% endif %}"),
            keys(&["a", "b", "c", "d", "e"])
        );
    }

    #[test]
    fn a_loop_reads_what_it_iterates_and_not_its_own_variable() {
        assert_eq!(reads("{% for item in items %}{{ item }}{{ suffix }}{% endfor %}"), keys(&["items", "suffix"]));
    }

    #[test]
    fn a_name_a_template_assigns_counts_as_read_since_a_skipped_assignment_falls_back_to_the_field() {
        assert_eq!(reads("{% if flag %}{% set level = 2 %}{% endif %}{{ level }}"), keys(&["flag", "level"]));
        assert_eq!(reads("{% set doubled = value * 2 %}{{ doubled }}"), keys(&["doubled", "value"]));
    }

    #[test]
    fn an_engine_template_reading_the_record_or_the_engine_context_reads_everything() {
        assert_eq!(reads("{{ this['CO(GT)'] | float }}"), SourceReads::Everything);
        assert_eq!(reads("{% for key, value in this %}{{ key }}{% endfor %}"), SourceReads::Everything);
        assert_eq!(reads("{{ __tera_context }}"), SourceReads::Everything);
    }

    #[test]
    fn a_run_variable_reads_no_source_key() {
        assert_eq!(reads("{{ vars.region }}-{{ id }}"), keys(&["id"]));
        assert_eq!(reads("{{ vars.region | upper }}"), SourceReads::nothing());
    }
}

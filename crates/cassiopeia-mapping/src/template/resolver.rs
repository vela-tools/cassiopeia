use crate::template::{
    CompiledTemplate,
    TemplatePart,
    error::{ResolutionFailure, Result},
    field_path::{IDS, ITEM},
    filter::{filter_failure::FilterFailure, tokens::collect_tokens},
    input_reading::VARIABLES,
    printed_text::printed_text,
    reading_log,
    registered_template::RegisteredTemplate,
    render_diagnosis::diagnose,
    render_zone,
    template_input::TemplateInput,
};
use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
use serde_json::{Map, Value as JsonValue};
use std::{borrow::Cow, sync::Arc};
use tera::{Context, Tera};

/// The variable a template reads the whole record through, so it can reach any field, one whose
/// name Tera cannot read as an identifier included.
pub const RECORD_VARIABLE: &str = "this";

/// A lock-free view over a compiled Tera engine, used to evaluate templates per record.
///
/// Cloning shares the engine through an `Arc`, so every pipeline worker can hold its own resolver
/// without contending on a lock in the hot loop.
#[derive(Clone)]
pub struct TemplateResolver {
    tera: Arc<Tera>,
}

impl TemplateResolver {
    /// Builds a resolver over an already-populated engine.
    pub(crate) const fn new(tera: Arc<Tera>) -> TemplateResolver {
        TemplateResolver { tera }
    }

    /// Evaluates one compiled template against a source record, counting in `omitted` each null a
    /// reading filter leaves out of the value, as the transformation it reads like counts it. The
    /// nulls are counted only when the template resolves, since a failed one gives no value to have
    /// lost them from.
    ///
    /// Only `Expression` and `Complex` templates enter Tera; the other shapes are resolved by direct
    /// lookup, which is what keeps the common case out of the templating engine entirely. A
    /// `Composite` resolves to null when any field it interpolates is missing, null, or empty text,
    /// exactly as a lone `Simple` field reference over that field does.
    ///
    /// # Errors
    /// Returns a [`TemplateError`](crate::template::error::TemplateError) when a Tera template fails
    /// to render, an `Expression` template's rendering is not the JSON encoding of a value, a
    /// reading filter refuses the value it reads, or a filter Cassiopeia applies itself is given a
    /// value of a shape it cannot take or text it cannot decode; it names the template's declaration,
    /// and its [`ResolutionFailure`] names a field the record lacks or holds as null when that is
    /// what Tera failed on, the value the reading filter refused, the shape a filter could not take,
    /// or the text it could not decode.
    pub fn resolve(&self, compiled: &CompiledTemplate, input: TemplateInput<'_>, omitted: &mut OmittedNulls) -> Result<JsonValue> {
        match compiled {
            // The return type owns its `JsonValue`, so the literal is cloned into an owned string.
            CompiledTemplate::Static(literal) => Ok(JsonValue::String(literal.clone())),
            CompiledTemplate::Simple { reference, origin } => {
                counted_on_success(omitted, |read| reference.read(input, read)).map_err(|failure| origin.filter_failed(failure))
            }
            CompiledTemplate::Composite { parts, origin } => Ok(counted_on_success(omitted, |read| Self::join_complete(parts, input, read))
                .map_err(|failure| origin.filter_failed(failure))?
                .map_or(JsonValue::Null, JsonValue::String)),
            CompiledTemplate::Expression(template) => self.evaluate(template, input, omitted),
            CompiledTemplate::Complex(template) => Ok(JsonValue::String(self.render(template, input, omitted)?)),
        }
    }

    /// Resolves one compiled template as [`resolve`](Self::resolve) does, or `None` when it holds no
    /// value: a plain reference to a field the input does not have, or any other template resolving
    /// to `null`.
    ///
    /// Only a plain reference tells a field the input holds as `null` apart from one it lacks, and
    /// gives that `null`. Any other template gives `null` for nothing at all: a `Composite` with a
    /// field absent and a suppressed `Expression` alike, and Tera cannot report which fields a
    /// template read.
    ///
    /// # Errors
    /// Returns the errors of [`resolve`](Self::resolve).
    pub fn resolve_held(&self, compiled: &CompiledTemplate, input: TemplateInput<'_>, omitted: &mut OmittedNulls) -> Result<Option<JsonValue>> {
        match compiled {
            CompiledTemplate::Simple { reference, origin } => {
                counted_on_success(omitted, |read| Ok(reference.value(input, read)?.map(Cow::into_owned))).map_err(|failure| origin.filter_failed(failure))
            }
            CompiledTemplate::Static(_) | CompiledTemplate::Composite { .. } | CompiledTemplate::Expression(_) | CompiledTemplate::Complex(_) => {
                Ok(Some(self.resolve(compiled, input, omitted)?).filter(|value| !value.is_null()))
            }
        }
    }

    /// Evaluates one compiled template, yielding `None` when the value it produces is absent.
    ///
    /// A value is absent when it is null or empty text, which is what
    /// [`resolve`](Self::resolve) yields for a missing field, a `Composite` with any field absent, a
    /// suppressed `Expression`, and a `Complex` template rendering nothing. Tera cannot report which
    /// fields a template read, so an `Expression` or `Complex` template is judged by its result alone.
    /// A static literal is never absent: it reads no field, so it is complete by construction.
    ///
    /// The value is an identifier, a scope, or a time, never an attribute's, so the nulls a reading
    /// filter leaves out of it are not counted: there is no attribute to report them under.
    ///
    /// # Errors
    /// Returns the errors of [`resolve`](Self::resolve).
    pub fn resolve_complete(&self, compiled: &CompiledTemplate, input: TemplateInput<'_>) -> Result<Option<JsonValue>> {
        match compiled {
            // The return type owns its `JsonValue`, so the literal is cloned into an owned string.
            CompiledTemplate::Static(literal) => Ok(Some(JsonValue::String(literal.clone()))),
            CompiledTemplate::Simple { .. } | CompiledTemplate::Composite { .. } | CompiledTemplate::Expression(_) | CompiledTemplate::Complex(_) => {
                Ok(present(self.resolve(compiled, input, &mut OmittedNulls::default())?))
            }
        }
    }

    /// Concatenates the resolved text of several templates into one identifier, or yields `None`
    /// when any template that reads the record resolves to an absent value.
    ///
    /// This is the single definition of "the identifier a source produces": the expander mints an
    /// entity's own URN, and the URN of every Relationship object, from it. An identifier is only
    /// meaningful whole, so a source declared as `["Airport-", "{{ id }}"]` over a record with no
    /// `id` names no entity rather than `Airport-`, which would be a well-formed RFC 8141 URN for an
    /// entity that does not exist and would merge every such record into it. Static parts read no
    /// field and never make the identifier absent.
    ///
    /// # Errors
    /// Returns the errors of [`resolve`](Self::resolve).
    pub fn resolve_joined(&self, templates: &[CompiledTemplate], input: TemplateInput<'_>) -> Result<Option<String>> {
        let mut combined = String::new();
        for template in templates {
            match self.resolve_complete(template, input)? {
                Some(value) => append_value(&mut combined, &value),
                None => return Ok(None),
            }
        }

        Ok(Some(combined))
    }

    /// Resolves the templates of a list-form source, one value per template in order, or yields
    /// `None` when the list reads the record and every template that reads it resolves to an absent
    /// value (see the private `present`), counting in `omitted` each null a reading filter leaves
    /// out.
    ///
    /// The values are what [`resolve`](Self::resolve) yields, absent ones included, for the
    /// declaration's conversion to merge: a source such as `["{{ street }}", " ", "{{ no }}"]` with
    /// only `no` present still joins to ` 7`. Only when nothing the list reads is there do its static
    /// parts stand alone, and they are then no value, whatever text they hold, so `["Station-",
    /// "{{ id }}"]` over a record with no `id` is absent rather than `Station-`. A list of static
    /// parts alone reads no field and resolves to them. The empty text `{{ t | as_string }}` gives
    /// is a value, as the `string` transformation keeps it.
    ///
    /// # Errors
    /// Returns the errors of [`resolve`](Self::resolve).
    pub fn resolve_parts(&self, templates: &[CompiledTemplate], input: TemplateInput<'_>, omitted: &mut OmittedNulls) -> Result<Option<Vec<JsonValue>>> {
        let mut values = Vec::with_capacity(templates.len());
        let mut reads = Reads::Nothing;
        for template in templates {
            let value = self.resolve(template, input, omitted)?;
            reads = match (reads, template) {
                (Reads::Present, _) | (_, CompiledTemplate::Static(_)) => reads,
                (Reads::Nothing | Reads::OnlyAbsent, _) if gives_nothing(template, &value) => Reads::OnlyAbsent,
                (Reads::Nothing | Reads::OnlyAbsent, _) => Reads::Present,
            };
            values.push(value);
        }

        Ok(match reads {
            Reads::Nothing | Reads::Present => Some(values),
            Reads::OnlyAbsent => None,
        })
    }

    /// Resolves several templates and splits their combined output into identifier tokens, by the
    /// rule of the `tokens` filter (see [`collect_tokens`]).
    ///
    /// An absent value, including a `Composite` with any field absent, contributes no token. The
    /// expander tokenizes a list relationship's source through this to mint one relationship object
    /// per token. The tokens are identifiers, so the nulls a reading filter leaves out of them are
    /// not counted, as [`resolve_complete`](Self::resolve_complete) does not count them.
    ///
    /// # Errors
    /// Returns the errors of [`resolve`](Self::resolve).
    pub fn resolve_tokens(&self, templates: &[CompiledTemplate], input: TemplateInput<'_>) -> Result<Vec<String>> {
        let mut tokens = Vec::new();
        for template in templates {
            collect_tokens(&self.resolve(template, input, &mut OmittedNulls::default())?, &mut tokens);
        }

        Ok(tokens)
    }

    /// Concatenates the parts of a composite template, stringifying any non-string field value, or
    /// yields `None` as soon as one field is absent (see [`present`]).
    ///
    /// This is the only way a composite is joined. Writing an absent field as the text `null`, or
    /// as nothing, would turn `Station-{{ id }}` over a record with no `id` into `Station-null` or
    /// `Station-`: a legal NGSI-LD entity id (ETSI GS CIM 009 v1.9.1 clause 4.5.1) that names an
    /// entity the source never described, into which every such record would merge.
    ///
    /// # Errors
    /// Returns the [`FilterFailure`] of a value a filter of a part cannot take.
    fn join_complete(parts: &[TemplatePart], input: TemplateInput<'_>, omitted: &mut OmittedNulls) -> Result<Option<String>, FilterFailure> {
        let mut out = String::with_capacity(Self::joined_capacity(parts));
        for part in parts {
            match part {
                TemplatePart::Static(literal) => out.push_str(literal),
                TemplatePart::Dynamic(reference) => match present(reference.read(input, omitted)?) {
                    Some(value) => append_value(&mut out, &value),
                    None => return Ok(None),
                },
            }
        }

        Ok(Some(out))
    }

    /// Sizes a composite's output buffer from its known static text plus a small allowance per
    /// dynamic field, so the common composite (a literal prefix and one field) fills without
    /// reallocating.
    fn joined_capacity(parts: &[TemplatePart]) -> usize {
        parts
            .iter()
            .map(|part| match part {
                TemplatePart::Static(literal) => literal.len(),
                TemplatePart::Dynamic(_) => 8,
            })
            .sum()
    }

    /// Renders an `Expression` template and decodes its rendering back into the expression's value.
    ///
    /// The template was registered in a form that encodes its one expression as JSON (see
    /// [`typed_form`](crate::template::value_expression::typed_form)), so the rendering is either that
    /// encoding, padded only by the whitespace around the guards, or nothing at all when a guard
    /// suppressed the expression; nothing is an absent value.
    fn evaluate(&self, template: &RegisteredTemplate, input: TemplateInput<'_>, omitted: &mut OmittedNulls) -> Result<JsonValue> {
        let rendered = self.render(template, input, omitted)?;
        let encoded = rendered.trim();
        if encoded.is_empty() {
            return Ok(JsonValue::Null);
        }

        serde_json::from_str(encoded).map_err(|source| {
            template.origin.fail(ResolutionFailure::Decode {
                // The failure outlives the mapping the template is borrowed from.
                template: template.origin.source.clone(),
                source,
            })
        })
    }

    /// Renders a registered Tera template against a source record and its run variables, counting in
    /// `omitted` each null the reading filters it runs leave out.
    ///
    /// Top-level fields are inserted as bare names and the whole record is also bound to `this`, so a
    /// field whose name is not a valid Tera identifier stays reachable as `this['CO(GT)']`. The run
    /// variables are bound to `vars` after the fields, so `vars` always names them, even in a record
    /// with a field of that name, which stays reachable as `this.vars`; so are `ids` and `item` for a
    /// template that reads them (see [`bind_namespaces`](Self::bind_namespaces)). A positional (headerless)
    /// record is bound to `this` as an array instead, so a Tera expression can index it as `this[0]`;
    /// object key access, which the direct-lookup path uses, cannot be written inside a Tera
    /// expression.
    ///
    /// The render runs with a reading log open (see [`reading_log`]): a value a reading filter
    /// refused is what failed the render, so the failure is that refusal, whatever Tera made of it.
    /// The nulls left out are counted only when the render succeeds, since a failed one gives no
    /// value to have lost them from.
    pub(crate) fn render(&self, template: &RegisteredTemplate, input: TemplateInput<'_>, omitted: &mut OmittedNulls) -> Result<String> {
        let mut context = Context::new();
        let record = input.record();

        if let Some(fields) = record.as_object() {
            for (key, value) in fields {
                // The context owns its keys as `Cow<'static, str>`, so a borrowed field name has to
                // be cloned into it; the value is serialised in place and need not be owned.
                context.insert(key.clone(), value);
            }
            Self::bind_namespaces(&mut context, template, input);

            if let Some(positional) = Self::positional_array(fields) {
                context.insert(RECORD_VARIABLE, &positional);
            } else {
                context.insert(RECORD_VARIABLE, record);
            }
        } else {
            Self::bind_namespaces(&mut context, template, input);
            context.insert(RECORD_VARIABLE, record);
        }

        let (rendered, log) = render_zone::rendering_in(input.reading().zone(), || {
            reading_log::during(|| self.tera.render(template.name.as_str(), &context))
        });
        match (rendered, log.refusal) {
            (Ok(text), _) => {
                *omitted += log.omitted;
                Ok(text)
            }
            (Err(_), Some(refusal)) => Err(template.origin.unreadable(refusal)),
            (Err(engine), None) => Err(template.origin.fail(diagnose(&self.tera, template, input, engine))),
        }
    }

    /// Binds the namespaces `template` reads beside the record's fields, after them, so each name
    /// always reads its namespace: `vars` for every template, and `ids` and `item` for one compiled
    /// under namespaces that read them. A record with no identifiers bound reads an empty `ids`, and
    /// `item` is bound only when there is one.
    fn bind_namespaces(context: &mut Context, template: &RegisteredTemplate, input: TemplateInput<'_>) {
        context.insert(VARIABLES, input.reading().variables());
        if template.namespaces.reads_entities() {
            match input.ids() {
                Some(ids) => context.insert(IDS, ids),
                None => context.insert(IDS, &JsonValue::Object(Map::new())),
            }
            if let Some(item) = input.item() {
                context.insert(ITEM, item);
            }
        }
    }

    /// Views a record as a positional array when its keys are exactly the contiguous zero-based
    /// indices `0..len`, as a headerless CSV source produces; otherwise returns `None`.
    ///
    /// The values are borrowed, not cloned: the returned slice serialises in place when Tera binds
    /// it to `this`.
    fn positional_array(fields: &Map<String, JsonValue>) -> Option<Vec<&JsonValue>> {
        if fields.is_empty() {
            return None;
        }

        let mut slots: Vec<Option<&JsonValue>> = vec![None; fields.len()];
        for (key, value) in fields {
            let index: usize = key.parse().ok()?;
            let slot = slots.get_mut(index)?;
            if slot.is_some() {
                return None;
            }
            *slot = Some(value);
        }

        slots.into_iter().collect()
    }
}

/// Runs `read` with a null count of its own, and adds that count to `omitted` only when the read
/// succeeds, since a failed read gives no value to have lost nulls from.
fn counted_on_success<T>(omitted: &mut OmittedNulls, read: impl FnOnce(&mut OmittedNulls) -> Result<T, FilterFailure>) -> Result<T, FilterFailure> {
    let mut counted = OmittedNulls::default();
    let value = read(&mut counted)?;
    *omitted += counted;
    Ok(value)
}

/// Keeps a resolved field value, or yields `None` when it is absent: null or empty text.
fn present(value: JsonValue) -> Option<JsonValue> {
    if is_absent(&value) { None } else { Some(value) }
}

/// Whether `template` resolving to `value` gave no value: null, or empty text unless the template is a
/// lone plain reference that keeps empty text (see
/// [`FieldReference::keeps_empty_text`](crate::template::field_reference::FieldReference::keeps_empty_text)), as
/// `{{ t | as_string }}` keeps the empty text the `string` transformation keeps.
fn gives_nothing(template: &CompiledTemplate, value: &JsonValue) -> bool {
    match template {
        CompiledTemplate::Simple { reference, .. } if reference.keeps_empty_text() => value.is_null(),
        CompiledTemplate::Static(_)
        | CompiledTemplate::Simple { .. }
        | CompiledTemplate::Composite { .. }
        | CompiledTemplate::Expression(_)
        | CompiledTemplate::Complex(_) => is_absent(value),
    }
}

/// Whether a resolved value is absent: null, or empty text.
pub(crate) const fn is_absent(value: &JsonValue) -> bool {
    match value {
        JsonValue::Null => true,
        JsonValue::String(text) => text.is_empty(),
        JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_) | JsonValue::Object(_) => false,
    }
}

/// What the templates of a list-form source resolved so far have found of the record.
#[derive(Clone, Copy)]
enum Reads {
    /// No template read the record: every one so far is static.
    Nothing,
    /// Every template that read the record resolved to an absent value.
    OnlyAbsent,
    /// A template that read the record resolved to a value.
    Present,
}

/// Appends one field value to a composite's output, as its printed text (see [`printed_text`]).
fn append_value(out: &mut String, value: &JsonValue) {
    out.push_str(&printed_text(value));
}

#[cfg(test)]
mod tests {
    use crate::{
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::{
            CompiledTemplate,
            TemplatePart,
            TemplateSource,
            error::{ResolutionFailure, TemplateError},
            field_path::FieldPath,
            field_reference::FieldReference,
            input_reading::InputReading,
            registered_template::RegisteredTemplate,
            runner::TemplateRunner,
            template_input::TemplateInput,
            template_name::TemplateName,
            template_namespaces::TemplateNamespaces,
            template_origin::TemplateOrigin,
        },
        template_location::TemplateLocation,
        template_site::TemplateSite,
    };
    use cassiopeia_ngsi_ld::{
        entity::{attribute_path::AttributePath, name::NameBuf},
        value::omitted_nulls::OmittedNulls,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Map, Value as JsonValue, json};
    use std::{
        path::Path,
        sync::{Arc, LazyLock},
    };

    /// A plain reference to `path`, with no filter.
    fn field(path: &str) -> FieldReference {
        FieldReference::new(FieldPath::new(path, TemplateNamespaces::V4), Vec::new())
    }

    /// Where every template a test builds by hand is declared.
    fn origin() -> TemplateOrigin {
        TemplateOrigin::new(TemplateSource::new("{{ … }}"), location())
    }

    /// A lone plain reference to `path`, with no filter.
    fn simple(path: &str) -> CompiledTemplate {
        CompiledTemplate::Simple {
            reference: field(path),
            origin: origin(),
        }
    }

    /// A concatenation of `parts`.
    fn composite(parts: Vec<TemplatePart>) -> CompiledTemplate {
        CompiledTemplate::Composite { parts, origin: origin() }
    }

    /// The empty run variables every record is read with unless a test sets some.
    static NO_VARIABLES: LazyLock<InputReading> = LazyLock::new(InputReading::none);

    /// Reads `record` with no run variables.
    fn input(record: &JsonValue) -> TemplateInput<'_> {
        TemplateInput::new(record, &NO_VARIABLES)
    }

    /// The run variables `network`, set to `bikes`, and `districts`, a list.
    fn network_variables() -> InputReading {
        let mut variables = Map::new();
        variables.insert("network".to_string(), json!("bikes"));
        variables.insert("districts".to_string(), json!(["Center", "Bežigrad"]));
        InputReading::new(variables, None)
    }

    /// Compiles `source` and resolves it against `record` read with `variables`.
    fn resolve_with(source: &str, record: &JsonValue, variables: &InputReading) -> JsonValue {
        let mut runner = TemplateRunner::new();
        let compiled = runner.compile(&TemplateSource::new(source), &location(), TemplateNamespaces::V4).unwrap();
        runner
            .resolver()
            .resolve(&compiled, TemplateInput::new(record, variables), &mut OmittedNulls::default())
            .unwrap()
    }

    #[test]
    fn a_run_variable_is_read_from_vars_and_never_from_a_record_field_of_that_name() {
        let variables = network_variables();
        let record = json!({"id": 1, "vars": {"network": "from the source"}});

        assert_eq!(resolve_with("{{ vars.network }}", &record, &variables), json!("bikes"));
        assert_eq!(resolve_with("{{ vars.network | upper }}", &record, &variables), json!("BIKES"));
        assert_eq!(resolve_with("{{ vars.districts[0] }}", &record, &variables), json!("Center"));
        assert_eq!(resolve_with("{{ vars.network }}-{{ id }}", &record, &variables), json!("bikes-1"));
    }

    #[test]
    fn a_record_field_called_vars_is_read_through_this() {
        let variables = network_variables();
        let record = json!({"id": 1, "vars": {"network": "from the source"}});

        assert_eq!(resolve_with("{{ this['vars'] }}", &record, &variables), json!({"network": "from the source"}));
        assert_eq!(resolve_with("{{ this.vars.network | upper }}", &record, &variables), json!("FROM THE SOURCE"));
    }

    #[test]
    fn the_record_bound_to_this_holds_only_the_source_fields() {
        let variables = network_variables();
        let record = json!({"id": 1, "name": "Main station"});

        assert_eq!(resolve_with("{{ this | json_encode | json_decode }}", &record, &variables), record);
        assert_eq!(resolve_with("{{ this | length }}", &record, &variables), json!(2));
    }

    #[test]
    fn a_headerless_record_binds_this_to_its_columns_beside_the_run_variables() {
        let variables = network_variables();
        let record = json!({"0": "1", "1": "GKA"});

        assert_eq!(
            resolve_with("{{ this[1] | lower }}-{{ vars.network }}", &record, &variables),
            json!("gka-bikes")
        );
    }

    #[test]
    fn a_run_variable_no_level_sets_is_missing() {
        let record = json!({"id": 1});

        assert_eq!(resolve_with("{{ vars.network }}", &record, &NO_VARIABLES), JsonValue::Null);
    }

    fn location() -> TemplateLocation {
        TemplateLocation::new(
            Arc::from(Path::new("sensor.json5")),
            TemplateSite::Attribute(AttributePath::top_level(NameBuf::new("value").unwrap())),
        )
    }

    #[test]
    fn a_static_template_resolves_to_its_literal() {
        let resolver = TemplateRunner::new().resolver();
        let compiled = CompiledTemplate::Static("Start".to_string());

        assert_eq!(
            resolver.resolve(&compiled, input(&json!({})), &mut OmittedNulls::default()).unwrap(),
            json!("Start")
        );
    }

    #[test]
    fn a_simple_template_reads_the_named_field() {
        let resolver = TemplateRunner::new().resolver();
        let compiled = simple("count");

        assert_eq!(
            resolver.resolve(&compiled, input(&json!({"count": 7})), &mut OmittedNulls::default()).unwrap(),
            json!(7)
        );
    }

    #[test]
    fn a_composite_template_concatenates_and_stringifies() {
        let resolver = TemplateRunner::new().resolver();
        let compiled = composite(vec![TemplatePart::Static("Station-".to_string()), TemplatePart::Dynamic(field("id"))]);

        assert_eq!(
            resolver.resolve(&compiled, input(&json!({"id": 42})), &mut OmittedNulls::default()).unwrap(),
            json!("Station-42")
        );
    }

    #[test]
    fn a_composite_with_every_field_present_resolves_to_its_concatenation() {
        let resolver = TemplateRunner::new().resolver();
        let compiled = composite(vec![
            TemplatePart::Dynamic(field("first")),
            TemplatePart::Static(" ".to_string()),
            TemplatePart::Dynamic(field("last")),
        ]);

        assert_eq!(
            resolver
                .resolve(&compiled, input(&json!({"first": "John", "last": "Doe"})), &mut OmittedNulls::default())
                .unwrap(),
            json!("John Doe")
        );
    }

    #[test]
    fn a_composite_with_a_missing_null_or_empty_field_resolves_to_null_rather_than_the_text_null() {
        let resolver = TemplateRunner::new().resolver();
        let compiled = composite(vec![TemplatePart::Static("Station-".to_string()), TemplatePart::Dynamic(field("id"))]);

        for record in [json!({}), json!({"id": null}), json!({"id": ""})] {
            assert_eq!(
                resolver.resolve(&compiled, input(&record), &mut OmittedNulls::default()).unwrap(),
                json!(null),
                "{record}"
            );
        }
    }

    #[test]
    fn a_complete_composite_resolves_to_its_concatenation() {
        let resolver = TemplateRunner::new().resolver();
        let compiled = composite(vec![
            TemplatePart::Static("/".to_string()),
            TemplatePart::Dynamic(field("country")),
            TemplatePart::Static("/".to_string()),
            TemplatePart::Dynamic(field("city")),
        ]);

        assert_eq!(
            resolver
                .resolve_complete(&compiled, input(&json!({"country": "Slovenia", "city": "Ljubljana"})))
                .unwrap(),
            Some(json!("/Slovenia/Ljubljana"))
        );
    }

    #[test]
    fn a_composite_with_a_missing_null_or_empty_field_is_incomplete() {
        let resolver = TemplateRunner::new().resolver();
        let compiled = composite(vec![
            TemplatePart::Static("/".to_string()),
            TemplatePart::Dynamic(field("country")),
            TemplatePart::Static("/".to_string()),
            TemplatePart::Dynamic(field("city")),
        ]);

        for record in [
            json!({"country": "Slovenia"}),
            json!({"country": "Slovenia", "city": null}),
            json!({"country": "Slovenia", "city": ""}),
        ] {
            assert_eq!(resolver.resolve_complete(&compiled, input(&record)).unwrap(), None, "{record}");
        }
    }

    #[test]
    fn a_complete_composite_stringifies_a_non_string_field() {
        let resolver = TemplateRunner::new().resolver();
        let compiled = composite(vec![TemplatePart::Static("/Zone".to_string()), TemplatePart::Dynamic(field("zone"))]);

        assert_eq!(resolver.resolve_complete(&compiled, input(&json!({"zone": 7}))).unwrap(), Some(json!("/Zone7")));
    }

    #[test]
    fn a_simple_template_over_an_absent_field_is_incomplete() {
        let resolver = TemplateRunner::new().resolver();
        let compiled = simple("city");

        assert_eq!(resolver.resolve_complete(&compiled, input(&json!({}))).unwrap(), None);
        assert_eq!(resolver.resolve_complete(&compiled, input(&json!({"city": ""}))).unwrap(), None);
        assert_eq!(
            resolver.resolve_complete(&compiled, input(&json!({"city": "/Ljubljana"}))).unwrap(),
            Some(json!("/Ljubljana"))
        );
    }

    #[test]
    fn a_static_template_is_always_complete() {
        let resolver = TemplateRunner::new().resolver();
        let compiled = CompiledTemplate::Static("/Ljubljana".to_string());

        assert_eq!(resolver.resolve_complete(&compiled, input(&json!({}))).unwrap(), Some(json!("/Ljubljana")));
    }

    #[test]
    fn rendering_a_template_that_was_never_registered_is_an_error() {
        let resolver = TemplateRunner::new().resolver();
        let compiled = CompiledTemplate::Complex(RegisteredTemplate {
            name: TemplateName::for_source("{{ missing | upper }}"),
            origin: TemplateOrigin::new(TemplateSource::new("{{ missing | upper }}"), location()),
            namespaces: TemplateNamespaces::V4,
        });

        assert!(resolver.resolve(&compiled, input(&json!({})), &mut OmittedNulls::default()).is_err());
    }

    #[test]
    fn a_failure_to_render_names_the_declaration_and_the_field_the_record_lacks() {
        let mut runner = TemplateRunner::new();
        let compiled = runner
            .compile(&TemplateSource::new("{{ n + 1 }}"), &location(), TemplateNamespaces::V4)
            .unwrap();

        let error = runner
            .resolver()
            .resolve(&compiled, input(&json!({"id": "a"})), &mut OmittedNulls::default())
            .unwrap_err();

        assert_eq!(error.location, location());
        assert!(matches!(error.failure.as_ref(), ResolutionFailure::MissingField { field, .. } if field.as_str() == "n"));
    }

    #[test]
    fn a_failure_to_render_a_printed_field_the_record_lacks_gives_the_missing_field_hint() {
        let mut runner = TemplateRunner::new();
        let compiled = runner
            .compile(&TemplateSource::new("{{ nothere }}-{{ id | lower }}"), &location(), TemplateNamespaces::V4)
            .unwrap();

        let error = runner
            .resolver()
            .resolve(&compiled, input(&json!({"id": "A"})), &mut OmittedNulls::default())
            .unwrap_err();

        assert_eq!(
            error.failure.to_string(),
            "`{{ nothere }}-{{ id | lower }}` reads `nothere`, which this record does not have: guard it with `{% if nothere %}…{% endif %}` or default it with `nothere | default(value=…)`"
        );
    }

    #[test]
    fn a_failure_to_render_a_printed_nested_field_the_record_lacks_gives_the_missing_field_hint() {
        let mut runner = TemplateRunner::new();
        let compiled = runner
            .compile(&TemplateSource::new("{{ address.city }}-{{ id | lower }}"), &location(), TemplateNamespaces::V4)
            .unwrap();

        let error = runner
            .resolver()
            .resolve(
                &compiled,
                input(&json!({"id": "A", "address": {"street": "Main"}})),
                &mut OmittedNulls::default(),
            )
            .unwrap_err();

        assert_eq!(
            error.failure.to_string(),
            "`{{ address.city }}-{{ id | lower }}` reads `address.city`, which this record does not have: guard it with `{% if address.city %}…{% endif %}` or default it with `address.city | default(value=…)`"
        );
    }

    #[test]
    fn the_default_a_missing_nested_field_hint_suggests_resolves_on_the_same_record() {
        let mut runner = TemplateRunner::new();
        let failing = runner
            .compile(
                &TemplateSource::new("{{ address.street.name }}-{{ id | lower }}"),
                &location(),
                TemplateNamespaces::V4,
            )
            .unwrap();
        let defaulted = runner
            .compile(
                &TemplateSource::new("{{ address.street | default(value='none') }}-{{ id | lower }}"),
                &location(),
                TemplateNamespaces::V4,
            )
            .unwrap();
        let guarded = runner
            .compile(
                &TemplateSource::new("{% if address.street %}{{ address.street.name }}{% endif %}-{{ id | lower }}"),
                &location(),
                TemplateNamespaces::V4,
            )
            .unwrap();
        let record = json!({"id": "A", "address": {}});
        let resolver = runner.resolver();

        let error = resolver.resolve(&failing, input(&record), &mut OmittedNulls::default()).unwrap_err();

        assert!(matches!(error.failure.as_ref(), ResolutionFailure::MissingField { field, .. } if field.as_str() == "address.street"));
        assert_eq!(
            resolver.resolve(&defaulted, input(&record), &mut OmittedNulls::default()).unwrap(),
            json!("none-a")
        );
        assert_eq!(resolver.resolve(&guarded, input(&record), &mut OmittedNulls::default()).unwrap(), json!("-a"));
    }

    #[test]
    fn a_failure_on_a_null_nested_field_names_its_whole_path() {
        let mut runner = TemplateRunner::new();
        let compiled = runner
            .compile(&TemplateSource::new("{{ address.city | upper }}"), &location(), TemplateNamespaces::V4)
            .unwrap();

        let error = runner
            .resolver()
            .resolve(&compiled, input(&json!({"address": {"city": null}})), &mut OmittedNulls::default())
            .unwrap_err();

        assert!(matches!(error.failure.as_ref(), ResolutionFailure::NullField { field, .. } if field.as_str() == "address.city"));
    }

    #[test]
    fn a_failure_on_a_null_field_names_that_field() {
        let mut runner = TemplateRunner::new();
        let compiled = runner
            .compile(&TemplateSource::new("{{ code | split(pat=' ') }}"), &location(), TemplateNamespaces::V4)
            .unwrap();

        let error = runner
            .resolver()
            .resolve(&compiled, input(&json!({"code": null})), &mut OmittedNulls::default())
            .unwrap_err();

        assert!(matches!(error.failure.as_ref(), ResolutionFailure::NullField { field, .. } if field.as_str() == "code"));
    }

    #[test]
    fn a_guard_keeps_a_missing_field_from_failing_the_template() {
        let mut runner = TemplateRunner::new();
        let compiled = runner
            .compile(&TemplateSource::new("{% if n %}{{ n + 1 }}{% endif %}"), &location(), TemplateNamespaces::V4)
            .unwrap();

        assert_eq!(
            runner
                .resolver()
                .resolve(&compiled, input(&json!({"id": "a"})), &mut OmittedNulls::default())
                .unwrap(),
            JsonValue::Null
        );
        assert_eq!(
            runner
                .resolver()
                .resolve(&compiled, input(&json!({"n": 1})), &mut OmittedNulls::default())
                .unwrap(),
            json!(2)
        );
    }

    #[test]
    fn a_held_plain_reference_tells_a_null_field_from_a_missing_one_and_any_other_template_holds_nothing_for_null() {
        let mut runner = TemplateRunner::new();
        let location = TemplateLocation::new(Arc::from(Path::new("sensor.json5")), TemplateSite::Scope);
        let plain = runner
            .compile(&TemplateSource::new("{{ t }}"), &location, TemplateNamespaces::Entities)
            .unwrap();
        let text = runner
            .compile(&TemplateSource::new("T-{{ t }}"), &location, TemplateNamespaces::Entities)
            .unwrap();
        let guarded = runner
            .compile(
                &TemplateSource::new("{% if t %}{{ t | upper }}{% endif %}"),
                &location,
                TemplateNamespaces::Entities,
            )
            .unwrap();
        let resolver = runner.resolver();
        let variables = InputReading::none();
        let held = |template: &CompiledTemplate, record: &JsonValue| {
            resolver
                .resolve_held(template, TemplateInput::new(record, &variables), &mut OmittedNulls::default())
                .unwrap()
        };

        assert_eq!(held(&plain, &json!({"t": null})), Some(JsonValue::Null));
        assert_eq!(held(&plain, &json!({})), None);
        assert_eq!(held(&plain, &json!({"t": 7})), Some(json!(7)));
        assert_eq!(held(&text, &json!({})), None);
        assert_eq!(held(&text, &json!({"t": null})), None);
        assert_eq!(held(&text, &json!({"t": 7})), Some(json!("T-7")));
        assert_eq!(held(&guarded, &json!({})), None);
        assert_eq!(held(&guarded, &json!({"t": "a"})), Some(json!("A")));
    }

    #[test]
    fn resolve_joined_concatenates_and_stringifies_numbers() {
        let resolver = TemplateRunner::new().resolver();
        let templates = vec![CompiledTemplate::Static("Airport-".to_string()), simple("id")];

        assert_eq!(
            resolver.resolve_joined(&templates, input(&json!({"id": 535}))).unwrap().as_deref(),
            Some("Airport-535")
        );
    }

    #[test]
    fn resolve_joined_of_a_lone_absent_field_is_absent_rather_than_the_text_null() {
        let resolver = TemplateRunner::new().resolver();
        let templates = vec![simple("missing")];

        assert_eq!(resolver.resolve_joined(&templates, input(&json!({}))).unwrap(), None);
    }

    #[test]
    fn resolve_joined_is_absent_when_a_field_part_is_absent_rather_than_joining_the_static_parts() {
        let resolver = TemplateRunner::new().resolver();
        let templates = vec![CompiledTemplate::Static("Airport-".to_string()), simple("id")];

        for record in [json!({}), json!({"id": null}), json!({"id": ""})] {
            assert_eq!(resolver.resolve_joined(&templates, input(&record)).unwrap(), None, "{record}");
        }
    }

    /// The list-form source `["{{ street }}", separator, "{{ no }}"]`.
    fn address(separator: &str) -> Vec<CompiledTemplate> {
        vec![simple("street"), CompiledTemplate::Static(separator.to_string()), simple("no")]
    }

    #[test]
    fn resolve_parts_is_absent_when_no_field_the_list_reads_is_present_whatever_its_static_parts_hold() {
        let resolver = TemplateRunner::new().resolver();

        for separator in [" ", ", ", "Station-"] {
            for record in [json!({}), json!({"street": null, "no": ""}), json!({"street": "", "no": null})] {
                assert_eq!(
                    resolver
                        .resolve_parts(&address(separator), input(&record), &mut OmittedNulls::default())
                        .unwrap(),
                    None,
                    "{separator:?} {record}"
                );
            }
        }
    }

    #[test]
    fn resolve_parts_keeps_every_value_absent_ones_included_when_one_field_is_present() {
        let resolver = TemplateRunner::new().resolver();

        assert_eq!(
            resolver
                .resolve_parts(&address(", "), input(&json!({"no": 7})), &mut OmittedNulls::default())
                .unwrap(),
            Some(vec![JsonValue::Null, json!(", "), json!(7)])
        );
    }

    #[test]
    fn resolve_parts_of_static_parts_alone_resolves_to_them() {
        let resolver = TemplateRunner::new().resolver();
        let templates = vec![CompiledTemplate::Static("N/A".to_string()), CompiledTemplate::Static(" ".to_string())];

        assert_eq!(
            resolver.resolve_parts(&templates, input(&json!({})), &mut OmittedNulls::default()).unwrap(),
            Some(vec![json!("N/A"), json!(" ")])
        );
    }

    #[test]
    fn resolve_parts_counts_a_template_that_renders_its_own_fallback_as_present() {
        let mut runner = TemplateRunner::new();
        let source = TemplateSource::new("{% if street %}{{ street }}{% else %}unknown{% endif %}");
        let fallback = runner.compile(&source, &location(), TemplateNamespaces::V4).unwrap();
        let resolver = runner.resolver();
        let templates = vec![fallback, CompiledTemplate::Static(" ".to_string()), simple("no")];

        assert_eq!(
            resolver.resolve_parts(&templates, input(&json!({})), &mut OmittedNulls::default()).unwrap(),
            Some(vec![json!("unknown"), json!(" "), JsonValue::Null])
        );
    }

    #[test]
    fn resolve_joined_joins_static_only_parts() {
        let resolver = TemplateRunner::new().resolver();
        let templates = vec![CompiledTemplate::Static("Airport-".to_string()), CompiledTemplate::Static("LJU".to_string())];

        assert_eq!(resolver.resolve_joined(&templates, input(&json!({}))).unwrap().as_deref(), Some("Airport-LJU"));
    }

    #[test]
    fn resolve_tokens_yields_no_token_for_a_composite_over_an_absent_field() {
        let resolver = TemplateRunner::new().resolver();
        let templates = vec![composite(vec![TemplatePart::Static("Gate-".to_string()), TemplatePart::Dynamic(field("gate"))])];

        assert_eq!(resolver.resolve_tokens(&templates, input(&json!({}))).unwrap(), [] as [String; 0]);
    }

    #[test]
    fn resolve_tokens_splits_a_delimited_source_and_drops_empties() {
        let resolver = TemplateRunner::new().resolver();
        let templates = vec![simple("equipment")];

        assert_eq!(
            resolver.resolve_tokens(&templates, input(&json!({"equipment": "744,  ,777"}))).unwrap(),
            ["744", "777"]
        );
    }

    #[test]
    fn resolve_tokens_yields_no_tokens_for_an_absent_source() {
        let resolver = TemplateRunner::new().resolver();
        let templates = vec![simple("missing")];

        assert_eq!(resolver.resolve_tokens(&templates, input(&json!({}))).unwrap(), [] as [String; 0]);
    }

    #[test]
    fn a_suppressed_expression_is_incomplete() {
        let mut runner = TemplateRunner::new();
        let compiled = runner
            .compile(
                &TemplateSource::new("{% if city %}{{ city | upper }}{% endif %}"),
                &location(),
                TemplateNamespaces::V4,
            )
            .unwrap();
        let resolver = runner.resolver();

        assert_eq!(resolver.resolve_complete(&compiled, input(&json!({"city": null}))).unwrap(), None);
        assert_eq!(resolver.resolve_complete(&compiled, input(&json!({"city": "lj"}))).unwrap(), Some(json!("LJ")));
    }

    #[test]
    fn resolve_tokens_yields_one_token_per_element_of_a_split_expression() {
        let mut runner = TemplateRunner::new();
        let templates = vec![
            runner
                .compile(&TemplateSource::new("{{ equipment | split(pat=';') }}"), &location(), TemplateNamespaces::V4)
                .unwrap(),
        ];
        let resolver = runner.resolver();

        assert_eq!(
            resolver.resolve_tokens(&templates, input(&json!({"equipment": "744;777"}))).unwrap(),
            ["744", "777"]
        );
    }

    #[test]
    fn resolve_joined_writes_an_expression_array_as_compact_json() {
        let mut runner = TemplateRunner::new();
        let templates = vec![
            runner
                .compile(&TemplateSource::new("{{ codes | split(pat=' ') }}"), &location(), TemplateNamespaces::V4)
                .unwrap(),
        ];
        let resolver = runner.resolver();

        assert_eq!(
            resolver.resolve_joined(&templates, input(&json!({"codes": "BS IN"}))).unwrap().as_deref(),
            Some(r#"["BS","IN"]"#)
        );
    }

    #[test]
    fn resolve_tokens_splits_a_source_read_through_the_tokens_filter_as_it_splits_the_field() {
        let mut runner = TemplateRunner::new();
        let filtered = vec![
            runner
                .compile(&TemplateSource::new("{{ equipment | tokens }}"), &location(), TemplateNamespaces::V4)
                .unwrap(),
        ];
        let resolver = runner.resolver();
        let record = json!({"equipment": "744,  ,777 320"});

        assert_eq!(
            resolver.resolve_tokens(&filtered, input(&record)).unwrap(),
            resolver.resolve_tokens(&[simple("equipment")], input(&record)).unwrap()
        );
    }

    #[test]
    fn a_filtered_reference_over_a_missing_null_or_empty_field_resolves_to_nothing_without_tera() {
        let mut runner = TemplateRunner::new();
        for source in ["{{ code | ascii_id }}", "{{ code | tokens }}", "Gate-{{ code | ascii_id }}"] {
            let compiled = runner.compile(&TemplateSource::new(source), &location(), TemplateNamespaces::V4).unwrap();
            assert!(
                matches!(compiled, CompiledTemplate::Simple { .. } | CompiledTemplate::Composite { .. }),
                "{source}"
            );

            for record in [json!({}), json!({"code": null}), json!({"code": ""})] {
                assert_eq!(
                    runner.resolver().resolve(&compiled, input(&record), &mut OmittedNulls::default()).unwrap(),
                    JsonValue::Null,
                    "{source} over {record}"
                );
            }
        }
    }

    #[test]
    fn an_identifier_filter_inside_tera_fails_over_a_missing_field_and_the_hint_names_it() {
        for source in [
            "{{ code | ascii_id | lower }}",
            "{{ code | tokens | length }}",
            "{{ 'urn:ngsi-ld:T:' ~ (code | uri_segment) }}",
        ] {
            let failure = reading(source, &json!({})).0.unwrap_err().failure;

            assert!(
                matches!(failure.as_ref(), ResolutionFailure::MissingField { field, .. } if field.as_str() == "code"),
                "{source}: {failure:?}"
            );
        }
    }

    #[test]
    fn an_identifier_filter_inside_tera_reads_a_null_field_as_null() {
        assert_eq!(read_through("{{ code | ascii_id | lower }}", &json!({"code": null})), json!(""));
        assert_eq!(read_through("{{ code | tokens | length }}", &json!({"code": null})), json!(0));
    }

    #[test]
    fn a_composite_with_a_filtered_reference_joins_the_filtered_text() {
        let mut runner = TemplateRunner::new();
        let compiled = runner
            .compile(
                &TemplateSource::new("urn:ngsi-ld:Dataset:{{ name | ascii_id }}"),
                &location(),
                TemplateNamespaces::V4,
            )
            .unwrap();

        assert_eq!(
            runner
                .resolver()
                .resolve(&compiled, input(&json!({"name": "München Hbf"})), &mut OmittedNulls::default())
                .unwrap(),
            json!("urn:ngsi-ld:Dataset:MunchenHbf")
        );
    }

    #[test]
    fn a_composite_whose_filtered_reference_cleans_to_nothing_is_absent() {
        let mut runner = TemplateRunner::new();
        let compiled = runner
            .compile(&TemplateSource::new("Gate-{{ code | ascii_id }}"), &location(), TemplateNamespaces::V4)
            .unwrap();

        assert_eq!(
            runner
                .resolver()
                .resolve(&compiled, input(&json!({"code": "!?"})), &mut OmittedNulls::default())
                .unwrap(),
            JsonValue::Null
        );
    }

    /// What `source`, compiled, resolves to against `record`, with the nulls its reading filters
    /// left out.
    fn reading(source: &str, record: &JsonValue) -> (Result<JsonValue, TemplateError>, OmittedNulls) {
        let mut runner = TemplateRunner::new();
        let compiled = runner.compile(&TemplateSource::new(source), &location(), TemplateNamespaces::V4).unwrap();
        let mut omitted = OmittedNulls::default();
        let resolved = runner.resolver().resolve(&compiled, input(record), &mut omitted);
        (resolved, omitted)
    }

    /// What `source`, compiled, resolves to against `record`, expecting it to resolve.
    fn read_through(source: &str, record: &JsonValue) -> JsonValue {
        reading(source, record).0.unwrap()
    }

    /// The value a reading filter of `source` refused over `record`.
    fn refused(source: &str, record: &JsonValue) -> ValueRefusal {
        match *reading(source, record).0.unwrap_err().failure {
            ResolutionFailure::Unreadable { refusal, .. } => refusal,
            other @ (ResolutionFailure::Unfit { .. }
            | ResolutionFailure::NotUtf8 { .. }
            | ResolutionFailure::MissingField { .. }
            | ResolutionFailure::NullField { .. }
            | ResolutionFailure::Render { .. }
            | ResolutionFailure::Decode { .. }) => panic!("`{source}` failed otherwise: {other}"),
        }
    }

    #[test]
    fn a_reading_filter_reads_the_value_as_its_transformation_does() {
        assert_eq!(read_through("{{ t | as_number }}", &json!({"t": "21,5"})), json!(21.5));
        assert_eq!(read_through("{{ t | as_integer }}", &json!({"t": "7.9"})), json!(7));
        assert_eq!(read_through("{{ t | as_boolean }}", &json!({"t": "Yes"})), json!(true));
    }

    #[test]
    fn a_value_a_reading_filter_cannot_read_fails_the_template_naming_the_value() {
        assert_eq!(
            refused("{{ t | as_integer }}", &json!({"t": "abc"})),
            ValueRefusal::unusable(RequiredValue::Integer, "abc")
        );
    }

    #[test]
    fn a_reading_filter_over_a_missing_or_empty_field_resolves_to_nothing() {
        for record in [json!({}), json!({"t": null}), json!({"t": ""})] {
            assert_eq!(reading("{{ t | as_number }}", &record).0.unwrap(), JsonValue::Null, "{record}");
        }
        assert_eq!(read_through("{{ t | as_string }}", &json!({"t": ""})), json!(""));
    }

    #[test]
    fn a_reading_filter_inside_a_larger_expression_follows_teras_rules() {
        assert!(matches!(
            *reading("{{ (t + 1) | as_number }}", &json!({})).0.unwrap_err().failure,
            ResolutionFailure::MissingField { .. }
        ));
    }

    #[test]
    fn a_reading_filter_inside_tera_reads_each_item_of_a_list() {
        assert_eq!(read_through("{{ s | split(pat=',') | as_integer }}", &json!({"s": "5,12"})), json!([5, 12]));
        assert_eq!(
            refused("{{ s | split(pat=',') | as_integer }}", &json!({"s": "5,x"})),
            ValueRefusal::unusable(RequiredValue::Integer, "x")
        );
    }

    #[test]
    fn as_json_reads_json_text_and_keeps_any_other_value() {
        for record in [json!({"payload": r#"{"a":1}"#}), json!({"payload": {"a": 1}})] {
            assert_eq!(read_through("{{ payload | as_json }}", &record), json!({"a": 1}), "{record}");
        }
        assert_eq!(
            refused("{{ payload | as_json }}", &json!({"payload": "{oops"})),
            ValueRefusal::unusable(RequiredValue::Json, "{oops")
        );
    }

    #[test]
    fn a_reading_filter_beside_literal_text_writes_what_it_read() {
        assert_eq!(read_through("{{ t | as_number }} °C", &json!({"t": "21,5"})), json!("21.5 °C"));
        assert_eq!(read_through("{{ t | as_number }} °C", &json!({})), JsonValue::Null);
    }

    #[test]
    fn the_number_filter_reads_a_whole_number_as_a_float_and_writes_it_with_its_decimal_point() {
        assert_eq!(read_through("{{ t | as_number }}", &json!({"t": 5})), json!(5.0));
        assert_eq!(read_through("{{ t | as_number }} °C", &json!({"t": 5})), json!("5.0 °C"));
    }

    #[test]
    fn a_reading_filter_decides_a_condition() {
        let condition = "{% if open | as_boolean %}open{% else %}closed{% endif %}";

        assert_eq!(read_through(condition, &json!({"open": "no"})), json!("closed"));
        assert_eq!(read_through(condition, &json!({"open": "On"})), json!("open"));
        assert_eq!(
            refused(condition, &json!({"open": "maybe"})),
            ValueRefusal::unusable(RequiredValue::Boolean, "maybe")
        );
    }

    #[test]
    fn the_nulls_a_reading_filter_leaves_out_are_counted_with_or_without_tera() {
        let record = json!({"tags": ["a", null, null]});

        for (source, resolved) in [
            ("{{ tags | as_string }}", json!(r#"["a"]"#)),
            ("{{ tags | as_string | upper }}", json!(r#"["A"]"#)),
        ] {
            let (value, omitted) = reading(source, &record);
            assert_eq!(value.unwrap(), resolved, "{source}");
            assert_eq!(omitted.array_items, 2, "{source}");
        }
    }

    #[test]
    fn a_template_that_fails_counts_no_null() {
        let (resolved, omitted) = reading("{{ tags | as_string }}{{ missing + 1 }}", &json!({"tags": [null, 1]}));

        assert!(resolved.is_err());
        assert!(omitted.is_empty());
    }

    #[test]
    fn a_refused_reading_is_reported_against_the_templates_declaration() {
        let error = reading("Station-{{ t | as_integer }}", &json!({"t": "abc"})).0.unwrap_err();

        assert_eq!(error.location, location());
        assert!(matches!(error.failure.as_ref(), ResolutionFailure::Unreadable { template, .. } if template.as_str() == "Station-{{ t | as_integer }}"));
    }

    /// What `source`, compiled, resolves to against `record`, with the value a reading filter
    /// refused in place of the failure it caused, and the nulls its reading filters left out.
    fn read_or_refused(source: &str, record: &JsonValue) -> (Result<JsonValue, ValueRefusal>, OmittedNulls) {
        let (resolved, omitted) = reading(source, record);
        let resolved = resolved.map_err(|error| match *error.failure {
            ResolutionFailure::Unreadable { refusal, .. } => refusal,
            other @ (ResolutionFailure::Unfit { .. }
            | ResolutionFailure::NotUtf8 { .. }
            | ResolutionFailure::MissingField { .. }
            | ResolutionFailure::NullField { .. }
            | ResolutionFailure::Render { .. }
            | ResolutionFailure::Decode { .. }) => panic!("`{source}` failed otherwise: {other}"),
        });
        (resolved, omitted)
    }

    #[test]
    fn a_reading_filter_gives_the_same_value_refusal_and_nulls_with_or_without_tera() {
        let inputs = [
            json!("21,5"),
            json!("7.9"),
            json!("Yes"),
            json!("maybe"),
            json!(" HTTP://Example.org/a "),
            json!("URN:Ex:a"),
            json!(r#"{"b":1,"a":null}"#),
            json!("{oops"),
            json!("[1,null]"),
            json!("BS IN"),
            json!(7),
            json!(2.5),
            json!(true),
            json!({"b": 1, "a": [1, null], "c": {"z": null, "y": 2}}),
            json!({"type": "Point", "coordinates": [9.17, 45.47]}),
            json!(["5", 12, null]),
            json!("  "),
            json!(""),
            JsonValue::Null,
        ];

        for filter in [
            "as_string",
            "as_number",
            "as_integer",
            "as_boolean",
            "as_json",
            "as_array",
            "as_object",
            "as_iri",
            "as_urn",
            "as_geometry",
        ] {
            for input in &inputs {
                let record = json!({"t": input});
                // `this.t` is no plain reference, so the second template is rendered by Tera.
                assert_eq!(
                    read_or_refused(&format!("{{{{ t | {filter} }}}}"), &record),
                    read_or_refused(&format!("{{{{ this.t | {filter} }}}}"), &record),
                    "`{filter}` over {input}"
                );
            }
        }
    }

    #[test]
    fn an_object_a_reading_filter_writes_as_text_inside_tera_keeps_its_member_order() {
        let record = json!({"payload": {"b": 1, "a": 2, "c": 3}});

        for _ in 0..8 {
            assert_eq!(read_through("{{ payload | as_string | upper }}", &record), json!(r#"{"B":1,"A":2,"C":3}"#));
        }
    }

    #[test]
    fn the_empty_text_as_string_gives_is_a_value_of_a_list_form_source() {
        let mut runner = TemplateRunner::new();
        let templates = vec![
            runner
                .compile(&TemplateSource::new("{{ t | as_string }}"), &location(), TemplateNamespaces::V4)
                .unwrap(),
        ];
        let resolver = runner.resolver();

        assert_eq!(
            resolver
                .resolve_parts(&templates, input(&json!({"t": ""})), &mut OmittedNulls::default())
                .unwrap(),
            Some(vec![json!("")])
        );
        assert_eq!(
            resolver.resolve_parts(&templates, input(&json!({})), &mut OmittedNulls::default()).unwrap(),
            None
        );
    }

    #[test]
    fn the_empty_text_as_string_gives_still_makes_a_composite_absent() {
        assert_eq!(read_through("Station-{{ t | as_string }}", &json!({"t": ""})), JsonValue::Null);
    }

    #[test]
    fn a_reading_filter_that_reads_nothing_mid_chain_gives_nothing() {
        assert_eq!(read_through("{{ t | as_integer | ascii_id }}", &json!({"t": "  "})), JsonValue::Null);
    }
}

use crate::{entity::context_document_error::ContextDocumentError, typing::Typing, typings::Typings};
use jsonld_syntax::{Context, ContextEntry, TryFromJson, Value as JsonLdValue, context::Definition};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::{borrow::Cow, collections::HashMap, slice, sync::Arc};
use url::Url;

/// One JSON-LD `@context` entry, as ETSI GS CIM 009 v1.9.1 (clause 4.4) and JSON-LD 1.1 (clause
/// 9.15) allow it: `null`, a remote context document, or an inline context definition.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum NgsiLdContextEntry {
    /// `null`, which clears the active context of every definition before it.
    Null,
    /// A URL pointing at a remote context document.
    Remote(Url),
    /// An inline context definition: term definitions, simple or expanded, and the context-level
    /// keywords such as `@version`, `@protected`, and `@vocab`. Boxed because a definition is
    /// several times the size of the other entries.
    Inline(Box<Definition>),
}

/// A JSON-LD `@context`: either a single entry, or an ordered array of entries.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum NgsiLdContext {
    /// A single context entry.
    Single(NgsiLdContextEntry),
    /// An ordered list of context entries, applied left to right.
    List(Vec<NgsiLdContextEntry>),
}

impl NgsiLdContext {
    /// Builds a context from a single remote URL.
    #[must_use]
    pub const fn remote(url: Url) -> NgsiLdContext {
        NgsiLdContext::Single(NgsiLdContextEntry::Remote(url))
    }

    /// Reads the `@context` member of a JSON-LD context document.
    ///
    /// The member is checked against the whole JSON-LD 1.1 context grammar, so expanded term
    /// definitions, `@version`, `@protected`, and terms mapped to `null` are all read, and kept as
    /// written.
    ///
    /// # Errors
    ///
    /// Returns [`ContextDocumentError`] when the text is not JSON, has no top-level `@context`
    /// member, holds a context that is not valid JSON-LD 1.1, or references a remote context by a
    /// relative reference.
    pub fn from_document(text: &str) -> Result<NgsiLdContext, ContextDocumentError> {
        let JsonValue::Object(mut members) = serde_json::from_str(text)? else {
            return Err(ContextDocumentError::ContextMemberMissing);
        };
        let member = members.remove("@context").ok_or(ContextDocumentError::ContextMemberMissing)?;
        let context = Context::try_from_json(&JsonLdValue::from(member))?;
        NgsiLdContext::try_from(context)
    }

    /// The context an entity is written with when several declarations each give it one: the first,
    /// when every other is the same, and otherwise one ordered array of the entries of each in turn
    /// (ETSI GS CIM 009 v1.9.1 clause 4.4), an entry the array already holds left out, so each entry
    /// is applied once, at its first place. `None` when no declaration gives one.
    pub fn joined<'a>(contexts: impl IntoIterator<Item = &'a NgsiLdContext>) -> Option<Cow<'a, NgsiLdContext>> {
        let mut contexts = contexts.into_iter();
        let first = contexts.next()?;
        let mut joined: Option<Vec<NgsiLdContextEntry>> = None;
        for context in contexts.filter(|context| *context != first) {
            // The joined context owns its entries, which each declaration's context keeps for every
            // other entity it is written with.
            let entries = joined.get_or_insert_with(|| first.entries().to_vec());
            for entry in context.entries() {
                if !entries.contains(entry) {
                    // The same holds for each entry another context adds.
                    entries.push(entry.clone());
                }
            }
        }
        match joined {
            Some(entries) if entries.len() > first.entries().len() => Some(Cow::Owned(NgsiLdContext::List(entries))),
            Some(_) | None => Some(Cow::Borrowed(first)),
        }
    }

    /// The entries of the context, in the order they apply.
    #[must_use]
    pub fn entries(&self) -> &[NgsiLdContextEntry] {
        match self {
            NgsiLdContext::Single(entry) => slice::from_ref(entry),
            NgsiLdContext::List(entries) => entries,
        }
    }

    /// The remote URL when this context is a single remote entry (suitable for a Link header).
    #[must_use]
    pub const fn as_url(&self) -> Option<&Url> {
        match self {
            NgsiLdContext::Single(NgsiLdContextEntry::Remote(url)) => Some(url),
            NgsiLdContext::Single(NgsiLdContextEntry::Null | NgsiLdContextEntry::Inline(_)) | NgsiLdContext::List(_) => None,
        }
    }
}

impl TryFrom<Context> for NgsiLdContext {
    type Error = ContextDocumentError;

    fn try_from(context: Context) -> Result<NgsiLdContext, ContextDocumentError> {
        match context {
            Context::One(entry) => NgsiLdContextEntry::try_from(entry).map(NgsiLdContext::Single),
            Context::Many(entries) => entries
                .into_iter()
                .map(NgsiLdContextEntry::try_from)
                .collect::<Result<_, _>>()
                .map(NgsiLdContext::List),
        }
    }
}

impl TryFrom<ContextEntry> for NgsiLdContextEntry {
    type Error = ContextDocumentError;

    fn try_from(entry: ContextEntry) -> Result<NgsiLdContextEntry, ContextDocumentError> {
        match entry {
            ContextEntry::Null => Ok(NgsiLdContextEntry::Null),
            ContextEntry::IriRef(reference) => match Url::parse(reference.as_str()) {
                Ok(url) => Ok(NgsiLdContextEntry::Remote(url)),
                Err(source) => Err(ContextDocumentError::RemoteNotAbsolute { reference, source }),
            },
            ContextEntry::Definition(definition) => Ok(NgsiLdContextEntry::Inline(Box::new(definition))),
        }
    }
}

/// How `@context` is resolved and attached to entities.
#[derive(Debug, Clone)]
pub enum ContextSource {
    /// No `@context` is attached.
    None,
    /// A single context applied to every entity.
    Static(NgsiLdContext),
    /// A context per entity template, keyed by its typing: the types its entities carry and the data
    /// models they follow, since two templates of one type may follow different models.
    PerTyping(HashMap<Arc<Typing>, NgsiLdContext>),
}

impl ContextSource {
    /// Looks up the context the entities of a template declaring `typing` are written with.
    #[must_use]
    pub fn resolve(&self, typing: &Typing) -> Option<&NgsiLdContext> {
        match self {
            ContextSource::None => None,
            ContextSource::Static(context) => Some(context),
            ContextSource::PerTyping(map) => map.get(typing),
        }
    }

    /// The context an entity is written with whose templates declare `typings`: the one context of
    /// the run, or none, whatever they are, and otherwise the context of each typing,
    /// [joined](NgsiLdContext::joined) in order.
    #[must_use]
    pub fn resolve_all(&self, typings: &Typings) -> Option<Cow<'_, NgsiLdContext>> {
        match self {
            ContextSource::None => None,
            ContextSource::Static(context) => Some(Cow::Borrowed(context)),
            ContextSource::PerTyping(map) => NgsiLdContext::joined(typings.iter().filter_map(|typing| map.get(typing))),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        data_models::DataModels,
        entity::{
            context::{ContextSource, NgsiLdContext, NgsiLdContextEntry},
            context_document_error::ContextDocumentError,
            name::NameBuf,
        },
        qualified_data_model::QualifiedDataModel,
        typing::Typing,
        typings::Typings,
    };
    use pretty_assertions::assert_eq;
    use serde_json::{Value as JsonValue, json};
    use std::{borrow::Cow, collections::HashMap, str::FromStr, sync::Arc};
    use url::Url;
    use vec1::Vec1;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    fn read_and_write_back(document: &JsonValue) -> JsonValue {
        let context = NgsiLdContext::from_document(&document.to_string()).unwrap();
        serde_json::to_value(&context).unwrap()
    }

    /// The typing of a template of `entity_type` following `models`.
    fn typing(entity_type: &str, models: &[&str]) -> Arc<Typing> {
        let models = models.iter().map(|model| QualifiedDataModel::from_str(model).unwrap()).collect::<Vec<_>>();
        let models = Vec1::try_from_vec(models).map(DataModels::from).unwrap_or_default();
        Arc::new(Typing::new(NameBuf::new(entity_type).unwrap().into(), models))
    }

    fn building(model: &str) -> Arc<Typing> {
        typing("Building", &[model])
    }

    fn remote(text: &str) -> NgsiLdContext {
        NgsiLdContext::remote(url(text))
    }

    /// A source resolving the typing each pair names to the context it pairs it with.
    fn per_typing(pairs: &[(&Arc<Typing>, &NgsiLdContext)]) -> ContextSource {
        ContextSource::PerTyping(
            pairs
                .iter()
                .map(|(typing, context)| (Arc::clone(typing), (*context).clone()))
                .collect::<HashMap<_, _>>(),
        )
    }

    #[test]
    fn two_templates_of_one_type_following_different_models_resolve_their_own_contexts() {
        let fiware = remote("https://example.org/building.jsonld");
        let saref = remote("https://example.org/s4bldg.jsonld");
        let (building_model, s4bldg) = (building("dataModel.Building/Building"), building("dataModel.S4BLDG/Building"));
        let source = per_typing(&[(&building_model, &fiware), (&s4bldg, &saref)]);

        assert_eq!(source.resolve(&building_model), Some(&fiware));
        assert_eq!(source.resolve(&s4bldg), Some(&saref));
        assert_eq!(source.resolve(&typing("Building", &[])), None);
    }

    #[test]
    fn a_static_context_ignores_the_type_and_the_models() {
        let context = remote("https://example.org/ctx.jsonld");
        let source = ContextSource::Static(context.clone());

        assert_eq!(source.resolve(&building("dataModel.Building/Building")), Some(&context));
        assert_eq!(source.resolve(&typing("Building", &[])), Some(&context));
        assert_eq!(source.resolve_all(&Typings::default()).as_deref(), Some(&context));
        assert_eq!(ContextSource::None.resolve_all(&Typings::of(typing("Building", &[]))), None);
    }

    #[test]
    fn an_entity_of_several_typings_is_written_with_the_context_of_each_in_order() {
        let (shop, venue) = (typing("Shop", &[]), typing("Venue", &[]));
        let source = per_typing(&[
            (
                &shop,
                &NgsiLdContext::List(vec![NgsiLdContextEntry::Remote(url("https://example.org/a.jsonld"))]),
            ),
            (&venue, &remote("https://example.org/b.jsonld")),
        ]);
        let typings: Typings = [Arc::clone(&shop), Arc::clone(&venue)].into_iter().collect();

        assert_eq!(
            serde_json::to_value(source.resolve_all(&typings).unwrap()).unwrap(),
            json!(["https://example.org/a.jsonld", "https://example.org/b.jsonld"])
        );
        assert_eq!(*source.resolve_all(&Typings::of(venue)).unwrap(), remote("https://example.org/b.jsonld"));
    }

    #[test]
    fn typings_sharing_one_context_borrow_it_and_typings_with_none_add_nothing() {
        let context = remote("https://example.org/ctx.jsonld");
        let (shop, venue, custom) = (typing("Shop", &[]), typing("Venue", &[]), typing("Custom", &[]));
        let source = per_typing(&[(&shop, &context), (&venue, &context)]);

        let shared: Typings = [Arc::clone(&shop), venue].into_iter().collect();
        assert!(matches!(source.resolve_all(&shared), Some(Cow::Borrowed(borrowed)) if *borrowed == context));
        let partly: Typings = [custom, shop].into_iter().collect();
        assert!(matches!(source.resolve_all(&partly), Some(Cow::Borrowed(borrowed)) if *borrowed == context));
        assert_eq!(source.resolve_all(&Typings::of(typing("Custom", &[]))), None);
    }

    #[test]
    fn joining_contexts_applies_each_entry_once_at_its_first_place() {
        let (a, b, c) = (
            NgsiLdContextEntry::Remote(url("https://example.org/a.jsonld")),
            NgsiLdContextEntry::Remote(url("https://example.org/b.jsonld")),
            NgsiLdContextEntry::Remote(url("https://example.org/c.jsonld")),
        );
        let first = NgsiLdContext::List(vec![a.clone(), b.clone()]);
        let second = NgsiLdContext::List(vec![b.clone(), c.clone()]);
        let within = NgsiLdContext::Single(a.clone());

        assert_eq!(
            NgsiLdContext::joined([&first, &second]).unwrap().into_owned(),
            NgsiLdContext::List(vec![a, b, c])
        );
        assert!(matches!(NgsiLdContext::joined([&first, &within]), Some(Cow::Borrowed(borrowed)) if *borrowed == first));
        assert_eq!(NgsiLdContext::joined([]), None);
    }

    #[test]
    fn a_single_remote_context_exposes_its_url() {
        let context = NgsiLdContext::remote(url("https://example.org/ctx.jsonld"));
        assert_eq!(context.as_url(), Some(&url("https://example.org/ctx.jsonld")));
    }

    #[test]
    fn a_url_string_deserializes_as_a_single_remote_entry() {
        let context: NgsiLdContext = serde_json::from_str("\"https://example.org/ctx.jsonld\"").unwrap();
        assert!(matches!(context, NgsiLdContext::Single(NgsiLdContextEntry::Remote(_))));
    }

    #[test]
    fn an_array_of_urls_deserializes_as_a_list() {
        let context: NgsiLdContext = serde_json::from_str("[\"https://example.org/a.jsonld\", \"https://example.org/b.jsonld\"]").unwrap();
        assert!(matches!(context, NgsiLdContext::List(_)));
    }

    #[test]
    fn an_inline_object_deserializes_as_an_inline_entry() {
        let context: NgsiLdContext = serde_json::from_str("{\"temp\": \"https://example.org/temperature\"}").unwrap();
        assert!(matches!(context, NgsiLdContext::Single(NgsiLdContextEntry::Inline(_))));
    }

    #[test]
    fn a_document_of_plain_string_terms_is_written_back_as_read() {
        let context = json!({"expectedArrival": "https://example.org/expectedArrival"});
        assert_eq!(read_and_write_back(&json!({"@context": context})), context);
    }

    #[test]
    fn a_document_with_an_expanded_term_definition_is_written_back_as_read() {
        let context = json!({
            "expectedArrival": {"@id": "https://example.org/expectedArrival", "@type": "https://uri.etsi.org/ngsi-ld/DateTime"}
        });
        assert_eq!(read_and_write_back(&json!({"@context": context})), context);
    }

    #[test]
    fn a_document_with_version_protected_container_and_a_null_term_is_written_back_as_read() {
        let context = json!({
            "@version": 1.1,
            "@protected": true,
            "@vocab": "https://example.org/vocab#",
            "tags": {"@id": "https://example.org/tags", "@container": "@set"},
            "unused": null
        });
        assert_eq!(read_and_write_back(&json!({"@context": context})), context);
    }

    #[test]
    fn a_document_mixing_null_a_remote_url_and_a_definition_keeps_every_entry_in_order() {
        let context = json!([
            null,
            "https://uri.etsi.org/ngsi-ld/v1/ngsi-ld-core-context-v1.9.jsonld",
            {"hasModel": {"@id": "https://example.org/hasModel", "@type": "@id"}}
        ]);
        assert_eq!(read_and_write_back(&json!({"@context": context})), context);
    }

    #[test]
    fn a_document_that_is_not_json_is_unparsable() {
        let error = NgsiLdContext::from_document("{\"@context\": ").unwrap_err();
        assert!(matches!(error, ContextDocumentError::Unparsable(_)));
    }

    #[test]
    fn a_document_without_an_at_context_member_is_rejected() {
        let error = NgsiLdContext::from_document("{\"expectedArrival\": \"https://example.org/expectedArrival\"}").unwrap_err();
        assert!(matches!(error, ContextDocumentError::ContextMemberMissing));
    }

    #[test]
    fn a_document_that_is_not_an_object_is_rejected_as_missing_its_context() {
        let error = NgsiLdContext::from_document("[\"https://example.org/ctx.jsonld\"]").unwrap_err();
        assert!(matches!(error, ContextDocumentError::ContextMemberMissing));
    }

    #[test]
    fn a_term_definition_outside_the_json_ld_grammar_is_invalid() {
        let error = NgsiLdContext::from_document("{\"@context\": {\"expectedArrival\": 42}}").unwrap_err();
        assert!(matches!(error, ContextDocumentError::Invalid(_)));
    }

    #[test]
    fn a_relative_remote_reference_is_rejected() {
        let error = NgsiLdContext::from_document("{\"@context\": \"ctx.jsonld\"}").unwrap_err();
        assert!(matches!(error, ContextDocumentError::RemoteNotAbsolute { .. }));
    }
}

//! The identifiers of a lowered v4 document in mapping format v5: an entity's `id`, a
//! relationship's object, the items a `ListRelationship` splits into tokens, and the gate of a
//! synthetic entity.
//!
//! v4 builds every identifier as `urn:ngsi-ld:<Type>:<name>`, where `<name>` is the resolved
//! template cleaned as a whole by `ascii_id`. A literal is cleaned when the mapping is migrated, one
//! reference among literal text that keeps no letter or digit is cleaned by an `ascii_id` filter on
//! the reference, and anything else keeps the filter section that cleans the whole.

use crate::migration::{
    concatenation_guard::gated_identifier,
    entity_migration::EntityMigration,
    migration_error::MigrationError,
    migration_style::MigrationStyle,
    template_migration::{TemplateMigration, TemplateScope},
};
use cassiopeia_mapping::{
    refusal::declaration_path::DeclarationPath,
    template::{
        TemplateSource,
        filter::{
            ascii_id::{ascii_id, kept_characters},
            direct_filter::DirectFilter,
        },
        source_rewrite::{with_safe_expressions, with_trailing_filter},
        template_namespaces::TemplateNamespaces,
        template_shape::{ShapePiece, TemplateShape},
        uri::{
            insertion::Insertion,
            uri_part::UriPart,
            uri_template::{UriForm, UriTemplate},
        },
    },
};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use vec1::Vec1;

/// Why the filter section of an identifier is kept.
const SECTION_CAUSE: &str = "v4 cleans the whole identifier with `ascii_id`, which the filter section keeps";

/// What writing an identifier's template plainly, without its filter section, changes.
const SECTION_DIFFERENCE: &str =
    "each value is encoded instead of the whole identifier being cleaned, so values holding characters `ascii_id` drops give other identifiers";

/// What leaving out the `ascii_id` filter of an identifier's one reference changes.
const ASCII_ID_DIFFERENCE: &str =
    "values holding characters `ascii_id` drops give other identifiers, and a value holding no letter or digit gives an identifier instead of none";

/// Why an identifier that keeps no letter or digit is no identifier in either version.
const NO_LETTER_CAUSE: &str = "the identifier template keeps no letter or digit once cleaned, so it names no entity for any record, in v4 as in v5";

/// Why an identifier holding a comment or whitespace control is rendered whole.
const RENDERED_CAUSE: &str = "the identifier template holds a comment or whitespace control, which a URI template cannot clean as a whole: v5 renders it whole, encoding each value instead of cleaning the identifier";

/// Why the parts of a list joined into one identifier template change what it reads.
const JOINED_CAUSE: &str =
    "the parts of the list are joined into one template the engine renders whole, so a part that renders nothing no longer leaves the identifier absent";

/// Why a gate that is not literal text and plain references cannot be kept.
const UNGATED_CAUSE: &str = "the object of the relationship declaring this entity cannot be written as a guard, so the entity is written for every record, also one whose relationship names no entity";

/// What leaving out the guard on a synthetic entity's `id` changes.
const GATE_DIFFERENCE: &str = "the entity is written for every record, also one whose relationship names no entity";

/// Why the items of a list or tagged `source` are joined into one template.
const TOKENS_CAUSE: &str = "v4 splits the joined output of a list or tagged `source` into tokens, which the `tokens` filter cannot, since it reads one expression's value: the joined template is read as the list";

/// The prefix a v4 identifier starts with.
enum Prefix<'t> {
    /// `urn:ngsi-ld:<Type>:`, which is URI text.
    Uri(&'t str),
    /// The prefix of a type that is no URI text, inserted raw so every identifier built with it is
    /// refused for each record, as v4 refuses it.
    Raw(&'t str),
}

impl Prefix<'_> {
    /// The prefix as the start of a composite URI template.
    fn composite_text(&self) -> String {
        match self {
            Prefix::Uri(text) => (*text).to_owned(),
            Prefix::Raw(text) => format!("{{{{ \"{text}\" | safe }}}}"),
        }
    }

    /// The prefix as literal text a URI template rendered whole writes as it is.
    const fn rendered_text(&self) -> &str {
        match self {
            Prefix::Uri(text) | Prefix::Raw(text) => text,
        }
    }
}

/// A v4 identifier as the lowering builds it: its prefix, then the templates joined and cleaned as
/// a whole.
struct CleanedIdentifier<'t> {
    /// The prefix.
    prefix: Prefix<'t>,
    /// The templates joined and cleaned.
    body: &'t Vec1<TemplateSource>,
}

/// The v4 identifier `template` is, or `None` for a URI template the lowering builds under the
/// namespaces of mapping format v5, which is a v5 template already.
fn cleaned(template: &UriTemplate) -> Option<CleanedIdentifier<'_>> {
    if template.namespaces() != TemplateNamespaces::V4 {
        return None;
    }
    let UriForm::Composite(parts) = template.form() else {
        return None;
    };
    let [prefix, UriPart::Section(section)] = parts.as_slice() else {
        return None;
    };
    if section.filter() != DirectFilter::AsciiId {
        return None;
    }
    let prefix = match prefix {
        UriPart::Literal(text) => Prefix::Uri(text.as_str()),
        UriPart::Expression {
            template,
            insertion: Insertion::Raw,
        } => Prefix::Raw(template.as_str()),
        UriPart::Expression {
            insertion: Insertion::Encoded, ..
        }
        | UriPart::Section(_) => return None,
    };
    Some(CleanedIdentifier { prefix, body: section.body() })
}

/// What a v4 identifier converts to.
enum IdentifierForm {
    /// A form that writes what v4 writes, with an idiomatic alternative when one exists.
    Exact {
        /// The template's text.
        text: String,
        /// An idiomatic alternative, written only when the migration is asked to.
        alternative: Option<String>,
    },
    /// A form that writes what v4 writes, but more wordily than a v5 author would.
    Rewritten {
        /// The template's text.
        text: String,
        /// The idiomatic form, when one is a URI template.
        idiomatic: Option<String>,
        /// Why the wordy form is kept.
        cause: String,
        /// What the idiomatic form changes.
        difference: String,
    },
    /// A form whose output differs from v4's.
    Changed {
        /// The template's text.
        text: String,
        /// How the output differs.
        cause: &'static str,
    },
}

impl IdentifierForm {
    /// The text a v5 author would write, and what writing it changes from the form's own text: the
    /// alternative or the idiomatic form, when the form has one, and its own text otherwise, which
    /// changes nothing.
    fn into_idiomatic(self) -> (String, Option<String>) {
        match self {
            IdentifierForm::Exact {
                alternative: Some(alternative),
                ..
            } => (alternative, Some(ASCII_ID_DIFFERENCE.to_owned())),
            IdentifierForm::Rewritten {
                idiomatic: Some(idiomatic),
                difference,
                ..
            } => (idiomatic, Some(difference)),
            IdentifierForm::Exact { text, alternative: None }
            | IdentifierForm::Rewritten { text, idiomatic: None, .. }
            | IdentifierForm::Changed { text, .. } => (text, None),
        }
    }
}

/// Whether `text` classifies as a URI template.
fn is_uri_template(text: &str) -> bool {
    UriForm::classify(&TemplateSource::new(text)).is_ok()
}

/// The text of the filter section cleaning `body` after `start`.
fn section_text(start: &str, body: &TemplateSource) -> String {
    format!("{start}{{% filter ascii_id %}}{}{{% endfilter %}}", with_safe_expressions(body))
}

/// The form of one plain reference among literal text keeping no letter or digit once cleaned: the
/// kept literal text around the reference cleaned by an `ascii_id` filter, and, as its alternative,
/// the reference unfiltered. `None` when the pieces hold another reference, or literal text keeping
/// a letter or digit.
fn cleaned_reference(start: &str, pieces: &[ShapePiece<'_>]) -> Option<IdentifierForm> {
    let mut references = 0_usize;
    let mut text = start.to_owned();
    let mut alternative = start.to_owned();
    for piece in pieces {
        match piece {
            ShapePiece::Literal(literal) => {
                let kept = kept_characters(literal);
                if kept.chars().any(char::is_alphanumeric) {
                    return None;
                }
                text.push_str(&kept);
                alternative.push_str(&kept);
            }
            ShapePiece::Reference(reference) => {
                references += 1;
                text.push_str(with_trailing_filter(&TemplateSource::new(reference.written()), DirectFilter::AsciiId)?.as_str());
                alternative.push_str(reference.written());
            }
        }
    }
    (references == 1).then_some(IdentifierForm::Exact {
        text,
        alternative: Some(alternative),
    })
}

/// The form a v4 identifier of `prefix` cleaning `body`, a v5 template, converts to.
fn identifier_form(prefix: &Prefix<'_>, body: &TemplateSource) -> IdentifierForm {
    let start = prefix.composite_text();
    let pieces = match TemplateShape::of(body, TemplateNamespaces::Entities) {
        TemplateShape::Literal(literal) => {
            let clean = ascii_id(literal);
            return if clean.is_empty() {
                IdentifierForm::Changed {
                    text: section_text(&start, body),
                    cause: NO_LETTER_CAUSE,
                }
            } else {
                IdentifierForm::Exact {
                    text: format!("{start}{clean}"),
                    alternative: None,
                }
            };
        }
        TemplateShape::Reference(reference) => vec![ShapePiece::Reference(reference)],
        TemplateShape::Composite(pieces) => pieces,
        TemplateShape::Engine => Vec::new(),
    };
    if let Some(form) = cleaned_reference(&start, &pieces) {
        return form;
    }
    let text = section_text(&start, body);
    match UriForm::classify(&TemplateSource::new(text.as_str())) {
        Ok(UriForm::Composite(parts)) if matches!(parts.last(), UriPart::Section(_)) => {
            let idiomatic = format!("{start}{body}");
            IdentifierForm::Rewritten {
                text,
                idiomatic: is_uri_template(&idiomatic).then_some(idiomatic),
                cause: SECTION_CAUSE.to_owned(),
                difference: SECTION_DIFFERENCE.to_owned(),
            }
        }
        Ok(UriForm::Literal(_) | UriForm::Whole(_) | UriForm::Composite(_) | UriForm::Rendered(_)) | Err(_) => {
            IdentifierForm::Changed { text, cause: RENDERED_CAUSE }
        }
    }
}

impl EntityMigration<'_> {
    /// The mapping format v5 URI template of the identifier, relationship object or link
    /// `template` lowers a v4 one to, at `path`.
    ///
    /// # Errors
    /// Returns [`MigrationError::UnclassifiableIdentifier`] for an identifier whose text is no URI
    /// template, which the migration never writes.
    pub(crate) fn identifier(&mut self, path: &DeclarationPath, template: &UriTemplate) -> Result<UriTemplate, MigrationError> {
        let Some(identifier) = cleaned(template) else {
            // The migrated document owns its templates, apart from the lowered one.
            return Ok(template.clone());
        };
        let body = self.joined(path, identifier.body);
        let form = identifier_form(&identifier.prefix, &body);
        self.written(path, form)
    }

    /// The `id` of a synthetic entity v4 writes only when `gate`, the object of the relationship
    /// `relationship` declaring it, names an entity: the identifier `template` lowers to, guarded.
    ///
    /// # Errors
    /// Returns the errors of [`identifier`](Self::identifier).
    pub(crate) fn gated_identifier(
        &mut self,
        path: &DeclarationPath,
        template: &UriTemplate,
        gate: &UriTemplate,
        relationship: &NameBuf,
    ) -> Result<UriTemplate, MigrationError> {
        let (Some(name), Some(gate)) = (cleaned(template), cleaned(gate)) else {
            return self.identifier(path, template);
        };
        let name_body = self.joined(path, name.body);
        let gate_body = self.joined(path, gate.body);
        let plain = identifier_form(&name.prefix, &name_body);
        let Some(guarded) = gated_identifier(name.prefix.rendered_text(), &gate_body, &name_body) else {
            self.log.changed(path, UNGATED_CAUSE.to_owned());
            return self.written(path, plain);
        };
        // Without its guard, the `id` is written as an identifier a v5 author would write.
        let (idiomatic, plain_difference) = plain.into_idiomatic();
        let difference = plain_difference.map_or_else(|| GATE_DIFFERENCE.to_owned(), |plain| format!("{GATE_DIFFERENCE}; {plain}"));
        let form = IdentifierForm::Rewritten {
            text: guarded.as_str().to_owned(),
            idiomatic: Some(idiomatic),
            cause: format!(
                "v4 writes this entity only for a record whose `{relationship}` names an entity, which the guard on its `id` keeps; v5 warns `expander-id-absent` for each record the guard refuses, where v4 left the entity out without a warning"
            ),
            difference,
        };
        self.written(path, form)
    }

    /// The template of the items a v4 `ListRelationship` splits into tokens: one plain reference
    /// with the `tokens` filter appended, or, for a list or tagged `source`, the joined template,
    /// which reads the list differently.
    pub(crate) fn token_items(&mut self, path: &DeclarationPath, templates: &Vec1<TemplateSource>) -> TemplateSource {
        let mut record = TemplateMigration::new(TemplateScope::Record);
        let converted = templates.iter().map(|template| record.template(template)).collect::<Vec<TemplateSource>>();
        if let [single] = converted.as_slice()
            && matches!(TemplateShape::of(single, TemplateNamespaces::Entities), TemplateShape::Reference(_))
            && let Some(tokens) = with_trailing_filter(single, DirectFilter::Tokens)
        {
            return tokens;
        }
        self.log.changed(path, TOKENS_CAUSE.to_owned());
        TemplateSource::new(converted.iter().map(TemplateSource::as_str).collect::<String>())
    }

    /// The templates of a v4 identifier converted and joined into one, which reads what they read
    /// when each is literal text and plain references, and is listed as changed otherwise.
    fn joined(&mut self, path: &DeclarationPath, templates: &Vec1<TemplateSource>) -> TemplateSource {
        let converted = templates
            .iter()
            .map(|template| self.templates.template(template))
            .collect::<Vec<TemplateSource>>();
        if converted.len() > 1
            && converted
                .iter()
                .any(|template| matches!(TemplateShape::of(template, TemplateNamespaces::Entities), TemplateShape::Engine))
        {
            self.log.changed(path, JOINED_CAUSE.to_owned());
        }
        TemplateSource::new(converted.iter().map(TemplateSource::as_str).collect::<String>())
    }

    /// The URI template `form` is written as at `path`, listing what it is: an idiomatic alternative
    /// written in place of an exact form when the migration is asked to.
    fn written(&mut self, path: &DeclarationPath, form: IdentifierForm) -> Result<UriTemplate, MigrationError> {
        let text = match (form, self.log.style()) {
            (
                IdentifierForm::Exact {
                    alternative: Some(alternative),
                    ..
                },
                MigrationStyle::Idiomatic,
            ) => {
                self.log.applied(path, ASCII_ID_DIFFERENCE.to_owned());
                alternative
            }
            (IdentifierForm::Exact { text, .. }, MigrationStyle::Exact | MigrationStyle::Idiomatic) => text,
            (
                IdentifierForm::Rewritten {
                    idiomatic: Some(idiomatic),
                    difference,
                    ..
                },
                MigrationStyle::Idiomatic,
            ) => {
                self.log.applied(path, difference);
                idiomatic
            }
            (
                IdentifierForm::Rewritten {
                    text,
                    idiomatic,
                    cause,
                    difference,
                },
                MigrationStyle::Exact | MigrationStyle::Idiomatic,
            ) => {
                self.log
                    .rewritten(path, cause, idiomatic.map(|idiomatic| format!("`{idiomatic}`, where {difference}")));
                text
            }
            (IdentifierForm::Changed { text, cause }, MigrationStyle::Exact | MigrationStyle::Idiomatic) => {
                self.log.changed(path, cause.to_owned());
                text
            }
        };
        UriTemplate::classify(&TemplateSource::new(text), TemplateNamespaces::Entities).map_err(|source| MigrationError::UnclassifiableIdentifier {
            // The error owns its path, apart from the conversion that walks it.
            declaration: path.clone(),
            source,
        })
    }
}

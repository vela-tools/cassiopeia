//! Templates that join the parts of a v4 list, or gate a v4 identifier, the way v4 does, written
//! with Tera's presence tests.
//!
//! A part of a v4 list that reads a field counts only when the field is present: defined, not null,
//! and not empty text. Tera 2.4 tests the first two with `is defined` and `is not none`, and the
//! third is a comparison, so `{{ x }}` counts when `x is defined and x is not none and x != ""`. A
//! path is tested segment by segment, since Tera refuses to read beneath a name that is undefined.
//! Presence is tested, not truthiness, so `0` and `false` count.

use cassiopeia_mapping::template::{
    TemplateSource,
    template_namespaces::TemplateNamespaces,
    template_shape::{PlainReference, ShapePiece, TemplateShape},
};

/// The quotes Tera delimits a string literal with, in the order they are tried.
const QUOTES: [char; 3] = ['"', '\'', '`'];

/// One part of a list, written as a Tera expression.
struct ExpressionPart {
    /// The expression giving the part's text.
    expression: String,
    /// The condition under which the part counts, or `None` for literal text, which reads no field.
    presence: Option<String>,
}

/// `text` as a Tera string literal, or `None` when it holds every quote Tera delimits one with,
/// since a Tera string literal has no escapes.
fn quoted(text: &str) -> Option<String> {
    QUOTES.iter().find(|quote| !text.contains(**quote)).map(|quote| format!("{quote}{text}{quote}"))
}

/// The expression of a plain reference: the body of its `{{ }}`, parenthesised.
fn reference_expression(reference: &PlainReference<'_>) -> String {
    let written = reference.written();
    format!("({})", written[2..written.len() - 2].trim())
}

/// The condition under which `reference` gives a value: every segment of its path defined and not
/// null, and the value not empty text, unless the reference keeps empty text as a value, as
/// `{{ t | as_string }}` does.
fn presence(reference: &PlainReference<'_>) -> String {
    let path = reference.path();
    let mut clauses = Vec::new();
    let levels = if path.contains('[') {
        vec![path.to_owned()]
    } else {
        path.split('.')
            .scan(String::new(), |prefix, segment| {
                if !prefix.is_empty() {
                    prefix.push('.');
                }
                prefix.push_str(segment);
                Some(prefix.clone())
            })
            .collect()
    };
    for level in levels {
        clauses.push(format!("{level} is defined"));
        clauses.push(format!("{level} is not none"));
    }
    if !reference.reference().keeps_empty_text() {
        clauses.push(format!("{path} != \"\""));
    }
    clauses.join(" and ")
}

/// The expression part `source` is, read under the namespaces of mapping format v5, or `None` when
/// it is anything but literal text and plain references, or holds literal text no Tera string
/// literal can quote.
fn expression_part(source: &TemplateSource) -> Option<ExpressionPart> {
    let shape = TemplateShape::of(source, TemplateNamespaces::Entities);
    let expression = match &shape {
        TemplateShape::Literal(literal) => {
            return Some(ExpressionPart {
                expression: quoted(literal)?,
                presence: None,
            });
        }
        TemplateShape::Reference(reference) => reference_expression(reference),
        TemplateShape::Composite(pieces) => pieces
            .iter()
            .map(|piece| match piece {
                ShapePiece::Literal(literal) => quoted(literal),
                ShapePiece::Reference(reference) => Some(reference_expression(reference)),
            })
            .collect::<Option<Vec<String>>>()?
            .join(" ~ "),
        TemplateShape::Engine => return None,
    };
    let presence = shape.references().into_iter().map(presence).collect::<Vec<String>>().join(" and ");
    Some(ExpressionPart {
        expression,
        presence: Some(presence),
    })
}

/// One template joining `parts` the way v4 joins a list read as text: each part that reads a field
/// written only when every field it reads is present, literal parts as written, and nothing at all
/// when no part that reads a field is present, as in
/// `{% if (a) or (b) %}{{ ((street) if (a) else "") ~ " " ~ ((number) if (b) else "") }}{% endif %}`.
///
/// The whole is one expression behind a guard, so a record for which no part counts gives no value
/// rather than empty text. A list of literal text alone is that text. Gives `None` when a part is
/// anything but literal text and plain references.
pub(crate) fn guarded_join(parts: &[TemplateSource]) -> Option<TemplateSource> {
    if parts
        .iter()
        .all(|part| matches!(TemplateShape::of(part, TemplateNamespaces::Entities), TemplateShape::Literal(_)))
    {
        return Some(TemplateSource::new(parts.iter().map(TemplateSource::as_str).collect::<String>()));
    }
    let parts = parts.iter().map(expression_part).collect::<Option<Vec<ExpressionPart>>>()?;
    let any = parts
        .iter()
        .filter_map(|part| part.presence.as_deref())
        .map(|presence| format!("({presence})"))
        .collect::<Vec<String>>()
        .join(" or ");
    let joined = if let [ExpressionPart { presence: Some(_), .. }] = parts.as_slice() {
        parts.into_iter().map(|part| part.expression).collect::<String>()
    } else {
        parts
            .into_iter()
            .map(|part| match part.presence {
                Some(presence) => format!("(({}) if ({presence}) else \"\")", part.expression),
                None => part.expression,
            })
            .collect::<Vec<String>>()
            .join(" ~ ")
    };
    Some(TemplateSource::new(format!("{{% if {any} %}}{{{{ {joined} }}}}{{% endif %}}")))
}

/// The URI template text of an identifier v4 writes only when `gate`, the object of the
/// relationship declaring it, names an entity: `prefix` and `name` cleaned by `ascii_id`, both
/// guarded, as in `{% if <presence> and ((gate) | ascii_id) != "" and ((name) | ascii_id) != "" %}`
/// `urn:ngsi-ld:T:{{ (name) | ascii_id }}{% endif %}`.
///
/// A clause both test is written once. Gives `None` when `gate` or `name` is anything but literal
/// text and plain references.
pub(crate) fn gated_identifier(prefix: &str, gate: &TemplateSource, name: &TemplateSource) -> Option<TemplateSource> {
    let gate = expression_part(gate)?;
    let name = expression_part(name)?;
    let mut conditions = Vec::new();
    let clauses = [gate.presence, name.presence]
        .into_iter()
        .flatten()
        .flat_map(|presence| presence.split(" and ").map(str::to_owned).collect::<Vec<String>>())
        .chain([
            format!("(({}) | ascii_id) != \"\"", gate.expression),
            format!("(({}) | ascii_id) != \"\"", name.expression),
        ]);
    for clause in clauses {
        if !conditions.contains(&clause) {
            conditions.push(clause);
        }
    }
    Some(TemplateSource::new(format!(
        "{{% if {} %}}{prefix}{{{{ ({}) | ascii_id }}}}{{% endif %}}",
        conditions.join(" and "),
        name.expression
    )))
}

#[cfg(test)]
mod tests {
    use crate::migration::concatenation_guard::{gated_identifier, guarded_join};
    use cassiopeia_mapping::template::TemplateSource;
    use pretty_assertions::assert_eq;

    fn joined(parts: &[&str]) -> Option<String> {
        guarded_join(&parts.iter().map(|part| TemplateSource::new(*part)).collect::<Vec<TemplateSource>>()).map(|source| source.as_str().to_owned())
    }

    #[test]
    fn each_field_part_is_guarded_by_the_presence_of_its_field_and_the_whole_by_any() {
        let street = r#"street is defined and street is not none and street != """#;
        let number = r#"number is defined and number is not none and number != """#;
        assert_eq!(
            joined(&["{{ street }}", " ", "{{ number }}"]).as_deref(),
            Some(
                format!(
                    r#"{{% if ({street}) or ({number}) %}}{{{{ (((street)) if ({street}) else "") ~ " " ~ (((number)) if ({number}) else "") }}}}{{% endif %}}"#
                )
                .as_str()
            )
        );
    }

    #[test]
    fn a_lone_field_part_is_guarded_whole() {
        assert_eq!(
            joined(&["{{ x }}"]).as_deref(),
            Some(r#"{% if (x is defined and x is not none and x != "") %}{{ (x) }}{% endif %}"#)
        );
    }

    #[test]
    fn a_nested_path_is_tested_segment_by_segment_and_a_kept_empty_text_is_a_value() {
        assert_eq!(
            joined(&["{{ a.b | as_string }}"]).as_deref(),
            Some("{% if (a is defined and a is not none and a.b is defined and a.b is not none) %}{{ (a.b | as_string) }}{% endif %}")
        );
    }

    #[test]
    fn literal_parts_alone_are_their_text_and_a_part_the_engine_renders_is_no_join() {
        assert_eq!(joined(&["B-", "12"]).as_deref(), Some("B-12"));
        assert_eq!(joined(&["{{ x | lower }}", "-"]), None);
    }

    #[test]
    fn a_gated_identifier_is_written_only_when_the_gate_and_the_name_name_an_entity() {
        let gated = gated_identifier("urn:ngsi-ld:T:", &TemplateSource::new("B-{{ b }}"), &TemplateSource::new("{{ name }}")).unwrap();

        assert_eq!(
            gated.as_str(),
            r#"{% if b is defined and b is not none and b != "" and name is defined and name is not none and name != "" and (("B-" ~ (b)) | ascii_id) != "" and (((name)) | ascii_id) != "" %}urn:ngsi-ld:T:{{ ((name)) | ascii_id }}{% endif %}"#
        );
    }
}

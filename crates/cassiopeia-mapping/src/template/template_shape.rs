use crate::template::{TemplateSource, direct_form::field_reference, field_reference::FieldReference, template_namespaces::TemplateNamespaces};

/// One plain reference of a template (see [`FieldReference`]), with the text it is written as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlainReference<'s> {
    /// The whole expression as written, delimiters included, such as `{{ code | ascii_id }}`.
    written: &'s str,
    /// The field path as written, without its filters and the whitespace around it, such as `code`
    /// or `this['a b']`.
    path: &'s str,
    /// The reference the expression holds.
    reference: FieldReference,
}

impl<'s> PlainReference<'s> {
    /// The whole expression as written, delimiters included.
    #[must_use]
    pub const fn written(&self) -> &'s str {
        self.written
    }

    /// The field path as written, without its filters.
    #[must_use]
    pub const fn path(&self) -> &'s str {
        self.path
    }

    /// The reference the expression holds.
    #[must_use]
    pub const fn reference(&self) -> &FieldReference {
        &self.reference
    }

    /// The reference, taken out of its written form.
    #[must_use]
    pub fn into_reference(self) -> FieldReference {
        self.reference
    }
}

/// One piece of a template made of literal text and plain references alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShapePiece<'s> {
    /// Literal text, rendered as written.
    Literal(&'s str),
    /// A plain reference.
    Reference(PlainReference<'s>),
}

/// The shape of a template's text: what it is made of, which decides whether it is resolved without
/// the template engine.
///
/// A template resolves directly when it holds no `{%` tag and no `{#` comment, and every `{{` is
/// closed by a `}}` around exactly one plain reference. Text outside the delimiters is literal,
/// exactly as Tera emits it. This is the one definition of the direct forms: compiling a template
/// (see the `direct_form` module) and rewriting its text both read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateShape<'s> {
    /// Text with no expression, empty text included.
    Literal(&'s str),
    /// One plain reference with nothing around it.
    Reference(PlainReference<'s>),
    /// Literal text and plain references, at least two pieces, in the order they are written.
    Composite(Vec<ShapePiece<'s>>),
    /// Anything the engine has to render: a tag, a comment, an expression that is no plain reference,
    /// or malformed text the engine reports.
    Engine,
}

impl<'s> TemplateShape<'s> {
    /// The shape of `source`, its plain references read under `namespaces`.
    #[must_use]
    pub fn of(source: &'s TemplateSource, namespaces: TemplateNamespaces) -> TemplateShape<'s> {
        let text = source.as_str();
        if text.contains("{%") || text.contains("{#") {
            return TemplateShape::Engine;
        }

        let mut pieces = Vec::new();
        let mut rest = text;
        while let Some((literal, opened)) = rest.split_once("{{") {
            let Some((body, closed)) = opened.split_once("}}") else {
                return TemplateShape::Engine;
            };
            let Some((reference, path)) = field_reference(body, namespaces) else {
                return TemplateShape::Engine;
            };
            if !literal.is_empty() {
                pieces.push(ShapePiece::Literal(literal));
            }
            let start = literal.len();
            pieces.push(ShapePiece::Reference(PlainReference {
                written: &rest[start..start + body.len() + 4],
                path,
                reference,
            }));
            rest = closed;
        }
        if !rest.is_empty() {
            pieces.push(ShapePiece::Literal(rest));
        }

        match <[ShapePiece<'s>; 1]>::try_from(pieces) {
            Ok([ShapePiece::Literal(literal)]) => TemplateShape::Literal(literal),
            Ok([ShapePiece::Reference(reference)]) => TemplateShape::Reference(reference),
            Err(pieces) if pieces.is_empty() => TemplateShape::Literal(""),
            Err(pieces) => TemplateShape::Composite(pieces),
        }
    }

    /// The plain references of this shape, in the order they are written: none for a literal and
    /// for a template the engine renders.
    #[must_use]
    pub fn references(&self) -> Vec<&PlainReference<'s>> {
        match self {
            TemplateShape::Literal(_) | TemplateShape::Engine => Vec::new(),
            TemplateShape::Reference(reference) => vec![reference],
            TemplateShape::Composite(pieces) => pieces
                .iter()
                .filter_map(|piece| match piece {
                    ShapePiece::Reference(reference) => Some(reference),
                    ShapePiece::Literal(_) => None,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::template::{
        TemplateSource,
        template_namespaces::TemplateNamespaces,
        template_shape::{ShapePiece, TemplateShape},
    };
    use pretty_assertions::assert_eq;

    /// What `text`'s shape is, as `Literal`, `Reference` or `Composite` followed by the written text
    /// of each piece, or `Engine`.
    fn shape(text: &str) -> (String, Vec<String>) {
        let source = TemplateSource::new(text);
        match TemplateShape::of(&source, TemplateNamespaces::Entities) {
            TemplateShape::Literal(literal) => ("Literal".to_owned(), vec![literal.to_owned()]),
            TemplateShape::Reference(reference) => ("Reference".to_owned(), vec![reference.written().to_owned(), reference.path().to_owned()]),
            TemplateShape::Composite(pieces) => (
                "Composite".to_owned(),
                pieces
                    .iter()
                    .map(|piece| match piece {
                        ShapePiece::Literal(literal) => (*literal).to_owned(),
                        ShapePiece::Reference(reference) => reference.written().to_owned(),
                    })
                    .collect(),
            ),
            TemplateShape::Engine => ("Engine".to_owned(), Vec::new()),
        }
    }

    #[test]
    fn text_without_an_expression_is_a_literal() {
        assert_eq!(shape("Owner 1"), ("Literal".to_owned(), vec!["Owner 1".to_owned()]));
        assert_eq!(shape(""), ("Literal".to_owned(), vec![String::new()]));
    }

    #[test]
    fn one_plain_reference_alone_is_a_reference_with_its_written_text_and_its_path() {
        assert_eq!(
            shape("{{ station_id }}"),
            ("Reference".to_owned(), vec!["{{ station_id }}".to_owned(), "station_id".to_owned()])
        );
        assert_eq!(
            shape("{{ this['a b'] | ascii_id }}"),
            (
                "Reference".to_owned(),
                vec!["{{ this['a b'] | ascii_id }}".to_owned(), "this['a b']".to_owned()]
            )
        );
    }

    #[test]
    fn literal_text_around_plain_references_is_a_composite() {
        assert_eq!(
            shape("-{{ x }}-"),
            ("Composite".to_owned(), vec!["-".to_owned(), "{{ x }}".to_owned(), "-".to_owned()])
        );
    }

    #[test]
    fn a_filter_the_engine_applies_or_a_tag_needs_the_engine() {
        for text in ["{{ x | lower }}", "{% if a %}{{ a }}{% endif %}", "{# note #}{{ x }}", "{{ x"] {
            assert_eq!(shape(text), ("Engine".to_owned(), Vec::new()), "{text}");
        }
    }

    #[test]
    fn the_references_of_a_shape_are_listed_in_order() {
        let source = TemplateSource::new("{{ a }}-{{ b }}");
        let shape = TemplateShape::of(&source, TemplateNamespaces::Entities);

        assert_eq!(shape.references().iter().map(|reference| reference.path()).collect::<Vec<_>>(), ["a", "b"]);
    }
}

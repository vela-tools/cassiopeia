use crate::percent_decoding::PercentDecoding;
use cassiopeia_mapping::template::{
    TemplateSource,
    filter::direct_filter::DirectFilter,
    template_namespaces::TemplateNamespaces,
    template_shape::TemplateShape,
};
use cassiopeia_ngsi_v2::{
    attribute_name::AttributeName,
    metadata_name::MetadataName,
    record_member::{ATTRIBUTES_MEMBER, ENTITY_MEMBER, GEOMETRY_MEMBER},
    served_member::{ID_MEMBER, METADATA_MEMBER, VALUE_MEMBER},
};
use derive_more::Display;

/// The quotes a bracket read can hold a name in, in the order they are tried.
const QUOTES: [char; 2] = ['\'', '"'];

/// The member of an attribute, or of a metadata, a template reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadMember {
    /// Its value, as served.
    Value,
    /// The geometry the record holds beside an attribute of a location type.
    Geometry,
}

impl ReadMember {
    /// The member's name in the record.
    const fn name(self) -> &'static str {
        match self {
            ReadMember::Value => VALUE_MEMBER,
            ReadMember::Geometry => GEOMETRY_MEMBER,
        }
    }
}

/// An expression of the template language that reads a member of a record, such as
/// `attributes.NO2.value`, `attributes['t-max'].metadata` or `entity.id`.
#[derive(Debug, Clone, PartialEq, Eq, Display)]
pub struct RecordPath(String);

impl RecordPath {
    /// The path of the id of the record's entity, `entity.id`.
    #[must_use]
    pub fn entity_id() -> RecordPath {
        RecordPath(format!("{ENTITY_MEMBER}.{ID_MEMBER}"))
    }
}

/// How a reference reads its names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// Each by a dot: the reference is a plain reference, which Cassiopeia reads itself, and which
    /// gives nothing where the record lacks a member.
    Dotted,
    /// One at least by brackets: the engine evaluates the reference, and reading beneath a member
    /// the record lacks fails the template.
    Bracketed,
}

/// Where a template reads one attribute, or one metadata of one, in a record: each name read by a
/// dot where it is a plain name, and by brackets otherwise, such as `attributes.NO2` or
/// `attributes['temperature-max']`.
///
/// A name is a plain name where both the template engine and the direct reading of a reference read
/// it with a dot: an ASCII identifier, which a direct reference reads alone and Tera's lexer, which
/// accepts only ASCII identifiers, reads too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordReference {
    /// The path, such as `attributes.NO2.metadata.unitCode`.
    path: RecordPath,
    /// The same path with every read beneath its first name optional, such as
    /// `attributes?['t-max']?.metadata`: Tera gives nothing beneath a member the record lacks,
    /// where it fails the template on a plain read.
    optional: RecordPath,
    /// How it reads its names.
    reading: Reading,
}

impl RecordReference {
    /// The reference to the attribute `name`, or `None` when no template can name it: it holds a `\`,
    /// which the engine unescapes, or both quotes.
    #[must_use]
    pub fn attribute(name: &AttributeName) -> Option<RecordReference> {
        RecordReference {
            path: RecordPath(ATTRIBUTES_MEMBER.to_owned()),
            optional: RecordPath(ATTRIBUTES_MEMBER.to_owned()),
            reading: Reading::Dotted,
        }
        .member(name.as_str())
    }

    /// The reference to this attribute's metadata `name`, or `None` when no template can name it.
    #[must_use]
    pub fn metadata(&self, name: &MetadataName) -> Option<RecordReference> {
        RecordReference {
            path: RecordPath(format!("{}.{METADATA_MEMBER}", self.path)),
            optional: RecordPath(format!("{}?.{METADATA_MEMBER}", self.optional)),
            reading: self.reading,
        }
        .member(name.as_str())
    }

    /// The expression reading `member` of what this reference names, such as
    /// `attributes.refDevice.value`.
    #[must_use]
    pub fn expression(&self, member: ReadMember) -> RecordPath {
        RecordPath(format!("{}.{}", self.path, member.name()))
    }

    /// The path, such as `attributes['temperature-max']`.
    #[must_use]
    pub const fn path(&self) -> &RecordPath {
        &self.path
    }

    /// The template reading `member` of what this reference names as a value, through
    /// `percent_decode` when `decoding` is [`PercentDecoding::Decoded`]: a plain reference, or a
    /// bracket read behind a guard that leaves the member out where the record lacks what it reads.
    ///
    /// A bracket read is guarded by what it reads from, so a value that is `0`, `false` or empty text
    /// is still written. A decoded one is guarded by the value itself, since `percent_decode` fails
    /// on a value the record lacks, as it lacks a value served as `null`: a plain reference through
    /// the filter gives nothing for it, and for empty text, so the guard does the same.
    #[must_use]
    pub fn read(&self, member: ReadMember, decoding: PercentDecoding) -> TemplateSource {
        let expression = self.expression(member);
        let (filter, guard) = match decoding {
            PercentDecoding::AsServed => (String::new(), &self.path),
            PercentDecoding::Decoded => (format!(" | {}", DirectFilter::PercentDecode), &expression),
        };
        let read = format!("{{{{ {expression}{filter} }}}}");
        TemplateSource::new(match self.reading {
            Reading::Dotted => read,
            Reading::Bracketed => format!("{{% if {guard} %}}{read}{{% endif %}}"),
        })
    }

    /// The URI template reading `member` of what this reference names as one URI, or as one URI per
    /// item of an array in a list.
    ///
    /// A URI template that is one expression and nothing else gives its value as the URI, and an
    /// array item by item, where any other is rendered by the engine into one text, its values
    /// encoded. So a bracket read is that one expression too, with no guard around it: every read
    /// beneath the attributes is optional, which gives nothing where the record lacks a member, as
    /// a plain reference does, and nothing renders as no value through `or none`.
    #[must_use]
    pub fn uri_read(&self, member: ReadMember) -> TemplateSource {
        TemplateSource::new(match self.reading {
            Reading::Dotted => format!("{{{{ {} }}}}", self.expression(member)),
            Reading::Bracketed => format!("{{{{ {}?.{} or none }}}}", self.optional, member.name()),
        })
    }

    /// This reference followed by its member `name`, or `None` when no template can name it.
    fn member(self, name: &str) -> Option<RecordReference> {
        if is_plain(name) {
            return Some(RecordReference {
                path: RecordPath(format!("{}.{name}", self.path)),
                optional: RecordPath(format!("{}?.{name}", self.optional)),
                reading: self.reading,
            });
        }
        if name.contains('\\') {
            return None;
        }
        QUOTES.into_iter().find(|quote| !name.contains(*quote)).map(|quote| RecordReference {
            path: RecordPath(format!("{}[{quote}{name}{quote}]", self.path)),
            optional: RecordPath(format!("{}?[{quote}{name}{quote}]", self.optional)),
            reading: Reading::Bracketed,
        })
    }
}

/// Whether `name` is read by a dot: an ASCII identifier, which a direct reference reads as one
/// member of a path, holding no `.`, which would read as two members.
fn is_plain(name: &str) -> bool {
    let source = TemplateSource::new(format!("{{{{ {ATTRIBUTES_MEMBER}.{name} }}}}"));
    name.is_ascii() && !name.contains('.') && matches!(TemplateShape::of(&source, TemplateNamespaces::Entities), TemplateShape::Reference(_))
}

#[cfg(test)]
mod tests {
    use crate::{
        percent_decoding::PercentDecoding,
        record_reference::{ReadMember, RecordReference},
    };
    use cassiopeia_mapping::template::TemplateSource;
    use cassiopeia_ngsi_v2::{attribute_name::AttributeName, metadata_name::MetadataName};
    use pretty_assertions::assert_eq;

    fn attribute(name: &str) -> Option<RecordReference> {
        RecordReference::attribute(&AttributeName::from(name.to_owned()))
    }

    fn metadata(name: &str) -> MetadataName {
        MetadataName::from(name.to_owned())
    }

    fn text(source: &TemplateSource) -> &str {
        source.as_str()
    }

    #[test]
    fn a_plain_name_is_read_by_a_dot_unguarded() {
        let no2 = attribute("NO2").unwrap();

        assert_eq!(text(&no2.read(ReadMember::Value, PercentDecoding::AsServed)), "{{ attributes.NO2.value }}");
        assert_eq!(
            text(&no2.read(ReadMember::Value, PercentDecoding::Decoded)),
            "{{ attributes.NO2.value | percent_decode }}"
        );
        assert_eq!(text(&no2.uri_read(ReadMember::Value)), "{{ attributes.NO2.value }}");
        assert_eq!(
            text(&no2.metadata(&metadata("unitCode")).unwrap().read(ReadMember::Value, PercentDecoding::AsServed)),
            "{{ attributes.NO2.metadata.unitCode.value }}"
        );
    }

    #[test]
    fn any_other_name_is_read_by_brackets_behind_a_guard() {
        assert_eq!(
            text(&attribute("temperature-max").unwrap().read(ReadMember::Value, PercentDecoding::AsServed)),
            "{% if attributes['temperature-max'] %}{{ attributes['temperature-max'].value }}{% endif %}"
        );
        for name in ["ns:temp", "größe", "a.b", "true", "two words"] {
            assert!(attribute(name).unwrap().path().to_string().contains('['), "{name}");
        }
    }

    #[test]
    fn a_decoded_bracket_read_is_guarded_by_the_value() {
        assert_eq!(
            text(&attribute("display-name").unwrap().read(ReadMember::Value, PercentDecoding::Decoded)),
            "{% if attributes['display-name'].value %}{{ attributes['display-name'].value | percent_decode }}{% endif %}"
        );
    }

    #[test]
    fn a_metadata_of_a_bracketed_attribute_is_guarded_by_the_metadata() {
        assert_eq!(
            text(
                &attribute("t-max")
                    .unwrap()
                    .metadata(&metadata("TimeInstant"))
                    .unwrap()
                    .read(ReadMember::Value, PercentDecoding::AsServed)
            ),
            "{% if attributes['t-max'].metadata.TimeInstant %}{{ attributes['t-max'].metadata.TimeInstant.value }}{% endif %}"
        );
    }

    #[test]
    fn a_bracket_read_of_a_uri_is_one_expression_whose_every_read_is_optional() {
        assert_eq!(
            text(&attribute("ns:hasPart").unwrap().uri_read(ReadMember::Value)),
            "{{ attributes?['ns:hasPart']?.value or none }}"
        );
        assert_eq!(
            text(
                &attribute("t-max")
                    .unwrap()
                    .metadata(&metadata("measuredBy"))
                    .unwrap()
                    .uri_read(ReadMember::Value)
            ),
            "{{ attributes?['t-max']?.metadata?.measuredBy?.value or none }}"
        );
        assert_eq!(
            text(
                &attribute("NO2")
                    .unwrap()
                    .metadata(&metadata("measured-by"))
                    .unwrap()
                    .uri_read(ReadMember::Value)
            ),
            "{{ attributes?.NO2?.metadata?['measured-by']?.value or none }}"
        );
    }

    #[test]
    fn a_name_with_a_quote_takes_the_other_and_one_no_template_can_name_gives_none() {
        assert_eq!(attribute("it's").unwrap().path().to_string(), "attributes[\"it's\"]");
        assert_eq!(attribute("a'b\"c"), None);
        assert_eq!(attribute("a\\b"), None);
    }
}

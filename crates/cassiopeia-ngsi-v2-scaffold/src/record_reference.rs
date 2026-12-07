use crate::percent_decoding::PercentDecoding;
use cassiopeia_mapping::template::{
    TemplateSource,
    filter::direct_filter::DirectFilter,
    template_namespaces::TemplateNamespaces,
    template_shape::TemplateShape,
};
use cassiopeia_ngsi_v2::{record_member::ATTRIBUTES_MEMBER, served_member::METADATA_MEMBER};

/// The quotes a bracket read can hold a name in, in the order they are tried.
const QUOTES: [char; 2] = ['\'', '"'];

/// Where a template reads one attribute, or one metadata of one, in a record: each name read by a
/// dot where it is a plain name, and by brackets otherwise, such as `attributes.NO2` or
/// `attributes['temperature-max']`.
///
/// A name is a plain name where both the template engine and the direct reading of a reference read
/// it with a dot: an ASCII identifier, which a direct reference reads alone and Tera's lexer, which
/// accepts only ASCII identifiers, reads too. A bracket read is no plain reference, so the engine
/// evaluates it, and reading a member the record lacks fails the template; every read through
/// brackets is therefore guarded by the member it reads from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordReference {
    /// The path, such as `attributes.NO2.metadata.unitCode`.
    path: String,
    /// Whether a name of the path is read by brackets.
    bracketed: bool,
}

impl RecordReference {
    /// The reference to the attribute served as `name`, or `None` when no template can name it: it
    /// holds a `\`, which the engine unescapes, or both quotes.
    #[must_use]
    pub fn attribute(name: &str) -> Option<RecordReference> {
        RecordReference {
            path: ATTRIBUTES_MEMBER.to_owned(),
            bracketed: false,
        }
        .member(name)
    }

    /// The reference to this attribute's metadata served as `name`, or `None` when no template can
    /// name it.
    #[must_use]
    pub fn metadata(&self, name: &str) -> Option<RecordReference> {
        RecordReference {
            path: format!("{}.{METADATA_MEMBER}", self.path),
            bracketed: self.bracketed,
        }
        .member(name)
    }

    /// The expression reading the member `member` of what this reference names, such as
    /// `attributes.refDevice.value`.
    #[must_use]
    pub fn expression(&self, member: &str) -> String {
        format!("{}.{member}", self.path)
    }

    /// The path, such as `attributes['temperature-max']`.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The template reading the member `member` of what this reference names, through
    /// `percent_decode` when `decoding` is [`PercentDecoding::Decoded`]: a plain reference, or a
    /// bracket read behind a guard that leaves the member out where the record lacks what it is read
    /// from.
    #[must_use]
    pub fn read(&self, member: &str, decoding: PercentDecoding) -> String {
        let filter = match decoding {
            PercentDecoding::AsServed => String::new(),
            PercentDecoding::Decoded => format!(" | {}", DirectFilter::PercentDecode),
        };
        let read = format!("{{{{ {}{filter} }}}}", self.expression(member));
        if self.bracketed {
            format!("{{% if {} %}}{read}{{% endif %}}", self.path)
        } else {
            read
        }
    }

    /// This reference followed by its member `name`, or `None` when no template can name it.
    fn member(self, name: &str) -> Option<RecordReference> {
        if is_plain(name) {
            return Some(RecordReference {
                path: format!("{}.{name}", self.path),
                bracketed: self.bracketed,
            });
        }
        if name.contains('\\') {
            return None;
        }
        QUOTES.into_iter().find(|quote| !name.contains(*quote)).map(|quote| RecordReference {
            path: format!("{}[{quote}{name}{quote}]", self.path),
            bracketed: true,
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
    use crate::{percent_decoding::PercentDecoding, record_reference::RecordReference};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_plain_name_is_read_by_a_dot_unguarded() {
        let no2 = RecordReference::attribute("NO2").unwrap();

        assert_eq!(no2.read("value", PercentDecoding::AsServed), "{{ attributes.NO2.value }}");
        assert_eq!(no2.read("value", PercentDecoding::Decoded), "{{ attributes.NO2.value | percent_decode }}");
        assert_eq!(
            no2.metadata("unitCode").unwrap().read("value", PercentDecoding::AsServed),
            "{{ attributes.NO2.metadata.unitCode.value }}"
        );
    }

    #[test]
    fn any_other_name_is_read_by_brackets_behind_a_guard() {
        assert_eq!(
            RecordReference::attribute("temperature-max").unwrap().read("value", PercentDecoding::AsServed),
            "{% if attributes['temperature-max'] %}{{ attributes['temperature-max'].value }}{% endif %}"
        );
        for name in ["ns:temp", "größe", "a.b", "true", "two words"] {
            assert!(RecordReference::attribute(name).unwrap().path().contains('['), "{name}");
        }
    }

    #[test]
    fn a_metadata_of_a_bracketed_attribute_is_guarded_by_the_metadata() {
        assert_eq!(
            RecordReference::attribute("t-max")
                .unwrap()
                .metadata("TimeInstant")
                .unwrap()
                .read("value", PercentDecoding::AsServed),
            "{% if attributes['t-max'].metadata.TimeInstant %}{{ attributes['t-max'].metadata.TimeInstant.value }}{% endif %}"
        );
    }

    #[test]
    fn a_name_with_a_quote_takes_the_other_and_one_no_template_can_name_gives_none() {
        assert_eq!(RecordReference::attribute("it's").unwrap().path(), "attributes[\"it's\"]");
        assert_eq!(RecordReference::attribute("a'b\"c"), None);
        assert_eq!(RecordReference::attribute("a\\b"), None);
    }
}

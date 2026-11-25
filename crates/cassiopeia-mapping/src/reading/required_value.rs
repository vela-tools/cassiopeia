use strum::Display;

/// What a declaration needs its value to be, for an NGSI-LD attribute kind that refuses a value it
/// cannot hold rather than holding it as text, or a transformation that refuses a value it cannot
/// read.
#[derive(Clone, Copy, Debug, Display, Eq, Hash, PartialEq)]
pub enum RequiredValue {
    /// The `boolean` transformation reads a boolean, or the text or number that spells one.
    #[strum(to_string = "a boolean")]
    Boolean,
    /// The `integer` transformation reads a 64-bit signed integer, or the text or number that spells
    /// one.
    #[strum(to_string = "an integer")]
    Integer,
    /// The `float` transformation reads a finite double-precision number, or the text that spells
    /// one.
    #[strum(to_string = "a number")]
    Float,
    /// The `iri` transformation, and a `VocabProperty`'s `vocab` member, which names a vocabulary IRI
    /// (ETSI GS CIM 009 v1.9.1 clause 4.5.20), read an absolute IRI (RFC 3987 clause 2.2).
    #[strum(to_string = "an IRI")]
    Iri,
    /// The `urn` transformation reads a URN (RFC 8141 clause 2).
    #[strum(to_string = "a URN")]
    Urn,
    /// A `LanguageProperty`'s `languageMap` holds text keyed by BCP-47 language tag (ETSI GS CIM 009
    /// v1.9.1 clause 4.5.18).
    #[strum(to_string = "a language map of text keyed by language tag")]
    LanguageMap,
    /// The `json` transformation reads text as the JSON value it is written as (RFC 8259 clause 2).
    #[strum(to_string = "JSON")]
    Json,
    /// The `object` transformation keeps a JSON object, or reads text as one (RFC 8259 clause 4).
    #[strum(to_string = "a JSON object")]
    JsonObject,
    /// A geometry transformation, and a `GeoProperty` declaring none, reads a value as the `GeoJSON`
    /// geometry it spells (RFC 7946 clause 3.1), or as the coordinates of the type it names.
    #[strum(to_string = "a GeoJSON geometry")]
    Geometry,
    /// A `Property` and a `ListProperty` hold a value with no null in it (ETSI GS CIM 009 v1.9.1
    /// clause 4.5.0), so an object or an array holding nothing but nulls leaves nothing to write.
    #[strum(to_string = "a value holding something other than null")]
    NonNull,
    /// A `VocabProperty`'s `vocab` holds terms, compact IRIs or IRIs (ETSI GS CIM 009 v1.9.1 clause
    /// 4.5.20.2): text that holds no whitespace and does not start with `@`.
    #[strum(to_string = "a vocab value")]
    Vocab,
    /// A value inserted into the literal text of a URI template is text, or a number written as its
    /// text: a boolean, an array or an object would make a URI the source never named.
    #[strum(to_string = "text to insert into a URI")]
    UriText,
}

#[cfg(test)]
mod tests {
    use crate::reading::required_value::RequiredValue;
    use pretty_assertions::assert_eq;

    #[test]
    fn each_requirement_reads_as_the_value_it_asks_for() {
        assert_eq!(RequiredValue::Boolean.to_string(), "a boolean");
        assert_eq!(RequiredValue::Integer.to_string(), "an integer");
        assert_eq!(RequiredValue::Float.to_string(), "a number");
        assert_eq!(RequiredValue::Iri.to_string(), "an IRI");
        assert_eq!(RequiredValue::Urn.to_string(), "a URN");
        assert_eq!(RequiredValue::LanguageMap.to_string(), "a language map of text keyed by language tag");
        assert_eq!(RequiredValue::Json.to_string(), "JSON");
        assert_eq!(RequiredValue::JsonObject.to_string(), "a JSON object");
        assert_eq!(RequiredValue::Geometry.to_string(), "a GeoJSON geometry");
        assert_eq!(RequiredValue::NonNull.to_string(), "a value holding something other than null");
        assert_eq!(RequiredValue::Vocab.to_string(), "a vocab value");
        assert_eq!(RequiredValue::UriText.to_string(), "text to insert into a URI");
    }
}

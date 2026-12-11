use strum::{Display, EnumCount, EnumIter, EnumMessage};

/// Why an entity's attribute values could not be extracted from its source record.
#[derive(Clone, Copy, Debug, Display, EnumCount, EnumIter, EnumMessage, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[strum(serialize_all = "kebab-case")]
pub enum ExtractorCode {
    /// An attribute's template could not be evaluated against the record.
    TemplateUnresolvable,
    /// The mapping's nested attributes recursed past the guard depth.
    RecursionLimitExceeded,
    /// An attribute declared a temporal transformation and its source carried text that reads as no
    /// supported spelling of a date-time, so the attribute was dropped. An `observedAt` that does not
    /// read is the qualifier loss of the attribute it qualifies instead, whatever transformation it
    /// declares.
    TimestampUnreadable,
    /// An attribute's source value held nulls, which NGSI-LD admits nowhere in an entity, so the
    /// attribute was written without them.
    NullDropped,
    /// A `JsonProperty`'s source was no JSON object or array of objects, so the attribute was
    /// dropped.
    JsonPayloadMisshapen,
    /// An attribute read as an IRI, a `VocabProperty` or one declaring the `iri` transformation,
    /// carried a value that is no absolute IRI, so the attribute was dropped.
    IriUnreadable,
    /// An attribute read as a URN, by the `urn` transformation, carried a value that is no URN, so
    /// the attribute was dropped.
    UrnUnreadable,
    /// A `LanguageProperty`'s source was no map of text keyed by language tag, so the attribute was
    /// dropped.
    LanguageMapMisshapen,
    /// An attribute declared the `json` transformation and its source carried text that is not
    /// JSON, so the attribute was dropped.
    JsonTextUnreadable,
    /// An attribute declared the `object` transformation and its source carried no JSON object,
    /// either as a value or as JSON text, so the attribute was dropped.
    ObjectMisshapen,
    /// An attribute read as a geometry, a `GeoProperty` or one declaring a geometry transformation,
    /// carried a value that spells no `GeoJSON` geometry, so the attribute was dropped.
    GeometryUnreadable,
    /// An attribute declared the `boolean` transformation and its source carried a value that spells
    /// no boolean, so the attribute was dropped.
    BooleanUnreadable,
    /// An attribute declared the `integer` or `float` transformation and its source carried a value
    /// that spells no number of that kind, so the attribute was dropped.
    NumberUnreadable,
    /// An attribute's source value was an object or an array holding nothing but nulls, which
    /// NGSI-LD admits nowhere in a Property's value, so nothing was left to write and the attribute
    /// was dropped.
    ValueOnlyNull,
    /// An attribute's `datasetId` was neither an absolute URI nor `@none`, so the instance carrying
    /// it, or the attribute, was dropped.
    DatasetIdNotAUri,
    /// A `VocabProperty`'s `vocab` value held whitespace or started with `@`, so it is no term,
    /// compact IRI or IRI (ETSI GS CIM 009 v1.9.1 clause 4.5.20.2), and the attribute was dropped.
    VocabUnreadable,
    /// A boolean, an array or an object was inserted into a composite `datasetId` or `vocab`
    /// template, whose text would name what the source never named, so the instance, or the
    /// attribute, was dropped.
    UriValueNotText,
    /// Two instances of one attribute resolved in one record to the same `datasetId`, or both to
    /// the default instance (ETSI GS CIM 009 v1.9.1 clause 4.5.5), so every instance after the first
    /// was dropped.
    DatasetIdDuplicate,
    /// The `datasetId` an item of an attribute declaration's `each` rendered held a comma. The
    /// `datasetId` query parameter of the NGSI-LD API is a comma-separated list of URIs (ETSI GS CIM
    /// 009 v1.9.1 clauses 6.4.3.2, 6.5.3.1 and 6.18.3.2), so no consumer could select the instance,
    /// and the item's instance was dropped.
    DatasetIdHasComma,
}

#[cfg(test)]
mod tests {
    use crate::code::extractor_code::ExtractorCode;
    use pretty_assertions::assert_eq;

    #[test]
    fn an_extractor_code_renders_a_kebab_case_token() {
        assert_eq!(ExtractorCode::TemplateUnresolvable.to_string(), "template-unresolvable");
        assert_eq!(ExtractorCode::TimestampUnreadable.to_string(), "timestamp-unreadable");
        assert_eq!(ExtractorCode::NullDropped.to_string(), "null-dropped");
        assert_eq!(ExtractorCode::JsonPayloadMisshapen.to_string(), "json-payload-misshapen");
        assert_eq!(ExtractorCode::IriUnreadable.to_string(), "iri-unreadable");
        assert_eq!(ExtractorCode::UrnUnreadable.to_string(), "urn-unreadable");
        assert_eq!(ExtractorCode::LanguageMapMisshapen.to_string(), "language-map-misshapen");
        assert_eq!(ExtractorCode::JsonTextUnreadable.to_string(), "json-text-unreadable");
        assert_eq!(ExtractorCode::ObjectMisshapen.to_string(), "object-misshapen");
        assert_eq!(ExtractorCode::GeometryUnreadable.to_string(), "geometry-unreadable");
        assert_eq!(ExtractorCode::BooleanUnreadable.to_string(), "boolean-unreadable");
        assert_eq!(ExtractorCode::NumberUnreadable.to_string(), "number-unreadable");
        assert_eq!(ExtractorCode::ValueOnlyNull.to_string(), "value-only-null");
        assert_eq!(ExtractorCode::DatasetIdNotAUri.to_string(), "dataset-id-not-a-uri");
        assert_eq!(ExtractorCode::VocabUnreadable.to_string(), "vocab-unreadable");
        assert_eq!(ExtractorCode::UriValueNotText.to_string(), "uri-value-not-text");
        assert_eq!(ExtractorCode::DatasetIdDuplicate.to_string(), "dataset-id-duplicate");
        assert_eq!(ExtractorCode::DatasetIdHasComma.to_string(), "dataset-id-has-comma");
    }
}

use crate::{
    detail::Detail,
    entity_template_name::EntityTemplateName,
    json_pointer::JsonPointer,
    schema_keyword::SchemaKeyword,
    schema_label::SchemaLabel,
    unit_text::UnitText,
};
use cassiopeia_common::{captured_body::CapturedBody, collection::CollectionName, input::Input, masked_url::MaskedUrl};
use cassiopeia_csv_column::renamed_column::RenamedColumn;
use cassiopeia_ngsi_ld::entity::{attribute_path::AttributePath, entity_types::EntityTypes, ngsi_ld_uri::NgsiLdUri};
use http::StatusCode;
use iri_rs::IriBuf;
use std::path::PathBuf;
use strum::EnumDiscriminants;

/// One typed fact attached to a diagnostic.
///
/// Every payload is a domain type rather than text, so a field cannot be confused with a message and
/// the renderer never has to guess what it is looking at. Which fields take part in a diagnostic's
/// identity is decided by [`ContextField::role`](crate::field_role), not by the caller.
#[derive(Clone, Debug, EnumDiscriminants, Eq, Hash, PartialEq)]
#[strum_discriminants(name(ContextFieldKind))]
#[strum_discriminants(derive(Hash, Ord, PartialOrd, strum::EnumCount, strum::EnumIter))]
pub enum ContextField {
    /// The HTTP status a peer answered with.
    HttpStatus(StatusCode),
    /// The URL a request was addressed to, masked.
    Endpoint(MaskedUrl),
    /// The RFC 7807 problem-type identifier a peer named. It is a URI *reference* because RFC 7807
    /// section 3.1.1 permits a relative form, which a plain IRI would reject.
    ProblemType(iri_rs::IriRefBuf),
    /// The NGSI-LD entity type involved.
    EntityType(EntityTypes),
    /// The entity template of a mapping format v5 document that declares the attribute involved, so
    /// two templates declaring an attribute of one name stay two findings, while the entities one
    /// template produces for the items of an `each` stay one.
    EntityTemplate(EntityTemplateName),
    /// The schema an entity was checked against, so the findings of two schemas an entity type is
    /// checked against stay two findings.
    Schema(SchemaLabel),
    /// The attribute involved, named by its path from the top-level attribute so that two
    /// sub-attributes of one name under different attributes stay two findings.
    Attribute(AttributePath),
    /// Where inside the instance a schema violation sits.
    InstancePath(JsonPointer),
    /// Where inside the schema the violated rule lives.
    SchemaPath(JsonPointer),
    /// The JSON Schema keyword that raised a violation.
    Keyword(SchemaKeyword),
    /// The peer's own explanation of the failure.
    Detail(Detail),
    /// A CSV column read by a key other than the one its header asks for, because another column
    /// already holds that key.
    RenamedColumn(RenamedColumn),
    /// The text given as an attribute's `unitCode` that is no UN/CEFACT Recommendation No. 20 code
    /// (ETSI GS CIM 009 v1.9.1 clause 4.5.2).
    UnitText(UnitText),
    /// The entities a diagnostic covers: the first one named, the rest counted.
    Entities {
        /// The first entity's identifier.
        first: IriBuf,
        /// How many further entities the diagnostic covers.
        additional: u64,
    },
    /// The source involved: a local file, or the URL a downloaded one was fetched from, which stays
    /// the same across runs where the downloaded copy's path does not.
    Source(Input),
    /// The source collection involved, named verbatim: a folder of a KML document, a layer of a
    /// Shapefile, a table of a `GeoPackage`, or an entity type of an NGSI-v2 snapshot, so two
    /// collections that fail alike stay two findings.
    Collection(CollectionName),
    /// The mapping document involved, as the path it was loaded from, so two documents declaring
    /// the same attribute stay two findings.
    MappingDocument(PathBuf),
    /// Which retry attempt this was, out of how many.
    Attempt {
        /// The 1-based attempt number.
        attempt: u64,
        /// The attempt ceiling.
        limit: u64,
    },
    /// How large the request body was, in bytes.
    PayloadBytes(u64),
    /// The peer's response body, captured for echoing.
    BodyEcho(CapturedBody),
    /// The registration a broker attributed an entity's outcome to (ETSI GS CIM 009 v1.9.1 Table
    /// 5.2.17-1).
    RegistrationId(IriBuf),
    /// How many entities the batch carried.
    BatchSize(u64),
}

impl ContextField {
    /// Which kind of field this is.
    #[must_use]
    pub fn kind(&self) -> ContextFieldKind {
        ContextFieldKind::from(self)
    }
}

/// Renders an entity identifier as the identifier a diagnostic carries.
///
/// An entity's `id` is a URI (ETSI GS CIM 009 v1.9.1 clause 4.5.1), whether Cassiopeia wrote it or
/// a broker echoed it, and RFC 3987 section 3.1 makes every URI an IRI, so the conversion cannot
/// fail in practice; it is fallible in type only, and an identifier that somehow did not convert is
/// reported without its id rather than not reported at all.
#[must_use]
pub fn entity_iri(id: &NgsiLdUri) -> Option<IriBuf> {
    IriBuf::new(id.to_string()).ok()
}

#[cfg(test)]
mod tests {
    use crate::{
        context_field::{ContextField, ContextFieldKind, entity_iri},
        detail::Detail,
        entity_template_name::EntityTemplateName,
        schema_label::SchemaLabel,
    };
    use cassiopeia_ngsi_ld::entity::ngsi_ld_uri::NgsiLdUri;
    use http::StatusCode;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_field_reports_its_own_kind() {
        assert_eq!(ContextField::HttpStatus(StatusCode::UNPROCESSABLE_ENTITY).kind(), ContextFieldKind::HttpStatus);
        assert_eq!(ContextField::Detail(Detail::new("bad")).kind(), ContextFieldKind::Detail);
        assert_eq!(
            ContextField::EntityTemplate(EntityTemplateName::new("models")).kind(),
            ContextFieldKind::EntityTemplate
        );
        assert_eq!(
            ContextField::Schema(SchemaLabel::new("dataModel.Building/Building")).kind(),
            ContextFieldKind::Schema
        );
    }

    #[test]
    fn a_minted_urn_converts_into_an_identifier() {
        let urn: NgsiLdUri = "urn:ngsi-ld:AirQualityObserved:LJ-001".parse().unwrap();

        assert_eq!(entity_iri(&urn).unwrap().as_str(), "urn:ngsi-ld:AirQualityObserved:LJ-001");
    }
}

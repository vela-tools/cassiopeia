use crate::{
    conversion::reading_name::ReadingName,
    document::{entity_label::EntityLabel, invalid_entity_label::InvalidEntityLabel},
    reading::required_value::RequiredValue,
    refusal::{json_shape::JsonShape, specification_table::SpecificationTable},
    template::uri::uri_template_error::UriTemplateError,
};
use cassiopeia_geometry::error::GeometryError;
use cassiopeia_ngsi_ld::{
    data_model::DataModelRepository,
    entity::{attribute::NgsiLdAttributeKind, error::NgsiLdError, reserved_member::ReservedName, type_name::TypeName},
    qualified_data_model::QualifiedDataModel,
    value::types::TemporalValueType,
};
use thiserror::Error;

/// Why one declaration of a mapping format v5 document cannot load. Each reads after the path of
/// the declaration it names, as "is a `GeoProperty`, which has no `unitCode`" reads after the path
/// `station.location`.
#[derive(Debug, Error)]
pub enum RefusalReason {
    /// The declaration has to be an object.
    #[error("is {found}, but has to be an object")]
    NotAnObject {
        /// What it is instead.
        found: JsonShape,
    },

    /// The declaration has to be a template or a literal, which is text.
    #[error("is {found}, but has to be text")]
    NotText {
        /// What it is instead.
        found: JsonShape,
    },

    /// The top level of a document holds only `version` and `entities`.
    #[error("is not a key of a mapping format v5 document, which holds only `version` and `entities`")]
    TopLevelKey,

    /// A document declares at least one entity template.
    #[error("declares no entity template")]
    NoEntityTemplate,

    /// A label is an ASCII letter followed by ASCII letters, digits and underscores.
    #[error("is not an entity label")]
    Label(#[source] InvalidEntityLabel),

    /// Every entity template declares `id` and `type` (ETSI GS CIM 009 v1.9.1 clause 4.5.1).
    #[error("declares no `{member}`, which every entity has (ETSI GS CIM 009 v1.9.1 clause 4.5.1)")]
    MissingEntityMember {
        /// The member it lacks.
        member: &'static str,
    },

    /// An entity's `scope` and `expiresAt` hold templates, not attribute declarations.
    #[error("is a member of the entity, which holds a template, not an attribute declaration")]
    EntityMemberShape,

    /// An entity's `type`, and a Relationship's `objectType`, are written exactly as declared.
    #[error("is written exactly as declared, so it holds no template")]
    TemplatedType,

    /// The text is neither a type name nor an absolute IRI.
    #[error("is no type")]
    InvalidType(#[source] NgsiLdError),

    /// An array of types declares at least one.
    #[error("is an empty array, which declares no type")]
    EmptyTypes,

    /// A literal empty object or array where a value is read gives no value for any record, as an
    /// empty object or array read from a record gives none.
    #[error("holds nothing, so it never gives a value; leave it out")]
    EmptyLiteral,

    /// An array of types names each type once, as an entity is of each of its types once (ETSI GS
    /// CIM 009 v1.9.1 clause 4.16).
    #[error("names `{type_name}` again, which the array already names")]
    RepeatedType {
        /// The type named twice.
        type_name: TypeName,
    },

    /// A `dataModel` names a model together with the repository that publishes it.
    #[error(
        "names no repository, so it names no Smart Data Model: write it as `dataModel.<Repository>/<Type>`, such as `dataModel.Weather/WeatherObserved`; a custom type needs only `type`"
    )]
    UnqualifiedDataModel,

    /// Smart Data Models publishes every model from a repository named `dataModel.<Subject>`.
    #[error(
        "names the repository `{repository}`, which no Smart Data Model is published from: write it as `dataModel.<Repository>/<Type>`, such as `dataModel.Weather/WeatherObserved`"
    )]
    UnpublishedRepository {
        /// The repository as written.
        repository: DataModelRepository,
    },

    /// The text is no qualified Smart Data Model identifier.
    #[error("is no Smart Data Model")]
    InvalidDataModel(#[source] NgsiLdError),

    /// An array of data models names at least one.
    #[error("is an empty array, which names no Smart Data Model")]
    EmptyDataModels,

    /// An entity template names each data model once.
    #[error("names `{model}` again, which the entity template already follows")]
    RepeatedDataModel {
        /// The model named twice.
        model: QualifiedDataModel,
    },

    /// A declared `type` includes the type of every data model the entity template follows.
    #[error(
        "names no type of `{model}`: include `{}` or `https://smartdatamodels.org/{model}`, since the model's `@context` would not give the written type the model's meaning",
        model.name()
    )]
    TypeOmitsDataModel {
        /// The model whose type is missing.
        model: QualifiedDataModel,
    },

    /// An attribute name follows the NGSI-LD name grammar (clause 4.6.2).
    #[error("is no NGSI-LD name")]
    InvalidName(#[source] NgsiLdError),

    /// The name is one NGSI-LD keeps from attributes.
    #[error("takes a name NGSI-LD reserves: {reason} (ETSI GS CIM 009 v1.9.1 clause 4.5.1), so rename the attribute")]
    ReservedName {
        /// Why the name is reserved.
        reason: ReservedName,
    },

    /// `each` and `dataModel` are directives of an entity template.
    #[error("is a directive of an entity template, so no attribute takes its name; declare the attribute under another name the run's `@context` maps")]
    EntityDirectiveName,

    /// `as` and `geometry` are directives of an attribute declaration.
    #[error(
        "is a directive of the declaration holding it, so no sub-attribute takes its name; declare the sub-attribute under another name the run's `@context` maps"
    )]
    AttributeDirectiveName,

    /// `location`, `observationSpace` and `operationSpace` are each a `GeoProperty`.
    #[error("is always a `GeoProperty` (ETSI GS CIM 009 v1.9.1 Table 5.2.4-1)")]
    GeoPropertyOnly,

    /// The `type` names no attribute type.
    #[error(
        "is `{written}`, which is no NGSI-LD attribute type: Property, GeoProperty, LanguageProperty, VocabProperty, ListProperty, JsonProperty, Relationship or ListRelationship"
    )]
    UnknownAttributeType {
        /// The type as written.
        written: Box<str>,
    },

    /// Every attribute declares its type's value member.
    #[error("is a `{kind}` without `{member}` ({table})")]
    MissingValueMember {
        /// The attribute type.
        kind: NgsiLdAttributeKind,
        /// The value member it lacks.
        member: &'static str,
        /// The table that lists the member.
        table: SpecificationTable,
    },

    /// The key is a member of another attribute type.
    #[error("is a `{kind}`, which has no `{member}` ({table})")]
    NotAMember {
        /// The member as written.
        member: Box<str>,
        /// The attribute type.
        kind: NgsiLdAttributeKind,
        /// The table that lists the type's members.
        table: SpecificationTable,
    },

    /// A broker generates the member.
    #[error("is generated by the system holding the entity, so a mapping does not declare it (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2)")]
    SystemGenerated,

    /// A broker writes the member only when it answers.
    #[error("is written only by a broker, in notifications and linked entity retrieval (ETSI GS CIM 009 v1.9.1 clauses 4.5.2.2, 4.5.20.2 and 4.5.23.2)")]
    OutputOnly,

    /// `ngsildproof` signs an entity, which Cassiopeia does not do.
    #[error("signs the attribute, which Cassiopeia does not do (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2)")]
    Proof,

    /// A sub-attribute is an attribute declaration object, or an array of them.
    #[error("is {found}, but a sub-attribute is an attribute declaration object, or an array of them")]
    SubAttributeShape {
        /// What it is instead.
        found: JsonShape,
    },

    /// A value position holds no `null`.
    #[error("is `null`, which NGSI-LD admits only to delete an attribute (ETSI GS CIM 009 v1.9.1 clause 4.5.0)")]
    NullLiteral,

    /// `as` takes the name of a reading.
    #[error("takes the name of a reading: string, number, integer, boolean, json, array, object, iri, urn or geometry")]
    ReadingNotNamed,

    /// The text names no reading.
    #[error("is `{written}`, which names no reading: string, number, integer, boolean, json, array, object, iri, urn or geometry")]
    UnknownReading {
        /// The reading as written.
        written: Box<str>,
    },

    /// The attribute type does not read its value with the reading.
    #[error("is `{reading}`, which a `{kind}` does not read; it reads {}", admitted_list(admitted))]
    ReadingNotAdmitted {
        /// The reading declared.
        reading: ReadingName,
        /// The attribute type.
        kind: NgsiLdAttributeKind,
        /// The readings the type admits.
        admitted: &'static [ReadingName],
    },

    /// A time `valueType` already names the reading of the value.
    #[error("is declared beside a time `valueType`, which already reads the value as that time")]
    ReadingWithTimeValueType,

    /// A Property's `geometry` directive needs the geometry reading.
    #[error("needs `as: \"geometry\"`, since only the geometry reading builds a geometry")]
    GeometryWithoutGeometryReading,

    /// A `geometry` directive holds `type`, `convert`, `winding` and `altitude`.
    #[error("is not a key of a `geometry` directive, which holds `type`, `convert`, `winding` and `altitude`")]
    GeometryKey,

    /// The text names no geometry type.
    #[error("is `{written}`, which is no RFC 7946 geometry type: Point, MultiPoint, LineString, MultiLineString, Polygon or MultiPolygon")]
    GeometryType {
        /// The type as written.
        written: Box<str>,
    },

    /// The text is no value the `geometry` member it sits in takes.
    #[error("is `{written}`, which this member of a `geometry` directive does not take")]
    GeometryMember {
        /// The value as written.
        written: Box<str>,
    },

    /// The geometry directive declares a conversion that cannot run.
    #[error("declares a geometry conversion that cannot run")]
    Geometry(#[source] GeometryError),

    /// The URI template can never render a URI.
    #[error("can never render a URI")]
    Uri(#[source] UriTemplateError),

    /// The `valueType` names a time, which only a `Property` or a `ListProperty` holds as its value.
    #[error("names a `{time}`, which a `{kind}` does not hold; only a `Property` or a `ListProperty` reads its value as one")]
    TimeValueTypeNotHeld {
        /// The time the `valueType` names.
        time: TemporalValueType,
        /// The attribute's type.
        kind: NgsiLdAttributeKind,
    },

    /// The literal is no vocab value.
    #[error("is no vocab value")]
    VocabLiteral(#[source] NgsiLdError),

    /// The literal is not the identifier the declaration's `as` names.
    #[error("is not {required}, which the `as` of this `VocabProperty` admits")]
    VocabLiteralUnread {
        /// What the literal had to be.
        required: RequiredValue,
    },

    /// The key is no language tag and not `@none`.
    #[error("is no languageMap key")]
    LanguageKey(#[source] NgsiLdError),

    /// A languageMap entry is a template, or an array of them.
    #[error("is {found}, but a languageMap entry is a template, or an array of templates")]
    LanguageEntryShape {
        /// What it is instead.
        found: JsonShape,
    },

    /// The text is no `valueType`.
    #[error("is no valueType")]
    ValueType(#[source] NgsiLdError),

    /// Every instance of a multi-attribute shares one type.
    #[error("declares instances of a `{first}` and of a `{other}`, but every instance of a multi-attribute has one type")]
    MixedInstanceTypes {
        /// The type of the first instance.
        first: NgsiLdAttributeKind,
        /// The type of an instance that differs.
        other: NgsiLdAttributeKind,
    },

    /// At most one instance is the default instance.
    #[error("declares two default instances, without `datasetId` or with `@none`, but an attribute has at most one (ETSI GS CIM 009 v1.9.1 clause 4.5.5)")]
    SeveralDefaultInstances,

    /// Two instances declare one dataset.
    #[error("declares two instances of the `datasetId` `{dataset_id}`, which tells instances apart (ETSI GS CIM 009 v1.9.1 clause 4.5.5)")]
    RepeatedDatasetId {
        /// The dataset both declare.
        dataset_id: Box<str>,
    },

    /// An array of instances declares at least one.
    #[error("is an empty array, which declares no instance")]
    EmptyInstances,

    /// A template reads a reserved namespace.
    #[error("reads `{name}`, which mapping format v5 reserves; read a field of that name as `this['{name}']`")]
    ReservedTemplateName {
        /// The name the template reads.
        name: &'static str,
    },

    /// A template reads `item` where no list gives one.
    #[error(
        "reads `item`, which only the templates of an entity template with `each`, the templates of an attribute declaration with `each` but the `each` itself, and the `object` of an `objectList` element with `each` read; read a field of that name as `this['item']`"
    )]
    ItemOutsideEach,

    /// An `each` reads `item`, which the items it gives are bound as, where no other list gives one.
    #[error("reads `item`, but `each` gives the items, so no item is known yet; read a field of that name as `this['item']`")]
    ItemInEach,

    /// The `each` of an attribute declaration is one template, the list it gives one instance per
    /// item of.
    #[error(
        "holds `each` as {found}, but `each` is the directive giving the list the declaration has one instance per item of, a template, so no sub-attribute takes its name"
    )]
    EachShape {
        /// What `each` holds instead.
        found: JsonShape,
    },

    /// A declaration with `each` tells the instances of its items apart by the `datasetId` each
    /// renders.
    #[error(
        "declares `each`, but an `each` needs a `datasetId` template that reads `item`, the only member that tells the instance of one item from another's (ETSI GS CIM 009 v1.9.1 clause 4.5.5)"
    )]
    EachWithoutItemDatasetId,

    /// An entity's `id` or `each` reads `ids`, which holds the identifiers only once every `each`
    /// and every `id` of the record is resolved.
    #[error(
        "reads `{}`, but the identifiers `ids` holds are known only once every `each` and `id` is resolved, so neither reads them; read a field of that name as `this['ids']`",
        label.as_ref().map_or_else(|| "ids".to_owned(), |label| format!("ids.{label}"))
    )]
    IdsBeforeIdentifiers {
        /// The label read, when the template names one that can label an entity template.
        label: Option<EntityLabel>,
    },

    /// A template reads `ids` under a label no entity template of the document is declared under.
    #[error("reads `ids.{label}`, but no entity template of the document is labelled `{label}`")]
    UnknownLabel {
        /// The label as the template writes it.
        label: Box<str>,
    },

    /// An `objectList` element holds `each` and `object`.
    #[error("is not a key of an `objectList` element, which holds `each` and `object`")]
    ObjectListElementKey,

    /// An `objectList` element declares both `each` and `object`.
    #[error("declares no `{member}`, which an `objectList` element with `each` declares")]
    MissingElementMember {
        /// The member it lacks.
        member: &'static str,
    },

    /// An array of URI templates declares at least one.
    #[error("is an empty array, which names no object")]
    EmptyObjects,

    /// An array of vocab values declares at least one.
    #[error("is an empty array, which declares no vocab value")]
    EmptyVocab,
}

/// The readings of `admitted`, written as a list, or that the type reads none.
fn admitted_list(admitted: &[ReadingName]) -> String {
    match admitted {
        [] => "no reading, so it takes no `as`".to_owned(),
        [only] => format!("only `{only}`"),
        [first @ .., last] => format!(
            "{} and `{last}`",
            first.iter().map(|reading| format!("`{reading}`")).collect::<Vec<_>>().join(", ")
        ),
    }
}

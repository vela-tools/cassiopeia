use cassiopeia_mapping::refusal::declaration_path::DeclarationPath;
use thiserror::Error;

/// Why a mapping document cannot be printed as mapping format v5 text: a value of the model that
/// reading v5 text never gives, at the declaration it is found at.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{path} cannot be printed as mapping format v5: {construct}")]
pub struct PrintError {
    /// Where in the document the value is.
    pub path: DeclarationPath,
    /// What the value is.
    pub construct: UnprintableConstruct,
}

impl PrintError {
    /// The refusal to print `construct`, found at `path`.
    #[must_use]
    pub const fn new(path: DeclarationPath, construct: UnprintableConstruct) -> PrintError {
        PrintError { path, construct }
    }
}

/// A value of the mapping model that reading mapping format v5 text never gives, so no v5 text
/// reads as it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum UnprintableConstruct {
    /// A document or URI template whose templates read the namespaces of mapping format v4.
    #[error("its templates read the namespaces of mapping format v4")]
    V4Namespaces,
    /// A mapping format v4 synthetic entity, produced beside the relationship that declares it.
    #[error("it is a mapping format v4 synthetic entity, produced only beside the relationship declaring it")]
    V4Declarer,
    /// An `each` whose items replace the record as a positional record.
    #[error("its items replace the record as positional records, as a mapping format v4 synthetic entity reads its tokens")]
    PositionalRecord,
    /// Items split into the tokens of several templates' joined output.
    #[error("its items are the tokens of several templates' joined output")]
    V4Tokens,
    /// A value joined from the parts of a list.
    #[error("its value is joined from the parts of a list")]
    Parts,
    /// A value built member by member, each read as its own declaration.
    #[error("its value is built member by member, each read as its own declaration")]
    Members,
    /// A literal that is text, null or a structure, which v5 text writes as a template or a
    /// structure of value declarations.
    #[error("it is a literal of text, null or a structure, which v5 writes as a template or a structure")]
    Literal,
    /// A `vocab` read from a source as mapping format v4 reads it.
    #[error("its `vocab` is read from a source as mapping format v4 reads it")]
    V4Vocab,
    /// A `languageMap` read as mapping format v4 reads it.
    #[error("its `languageMap` is read as mapping format v4 reads it")]
    V4LanguageMap,
    /// A `languageMap` entry, or a whole map, that is no template or array of templates.
    #[error("its `languageMap` is not one template, nor templates keyed by language")]
    LanguageEntry,
    /// Coordinates of a `GeoJSON` object read as the numbers they already are.
    #[error("it reads the coordinates of a GeoJSON object as the numbers they already are")]
    V4Coordinates,
    /// A `datasetId` read as text and parsed as a URI, as mapping format v4 reads it.
    #[error("its `datasetId` is read as mapping format v4 reads it")]
    V4DatasetId,
    /// A qualifier that is not one template read as text.
    #[error("it is a qualifier that is not one template read as text")]
    QualifierReading,
    /// A time reading without the time `valueType` that names it.
    #[error("it reads a time but declares no `valueType` naming that time")]
    TemporalWithoutValueType,
    /// A time `valueType` beside a reading that reads no time.
    #[error("it declares a time `valueType` but reads no time")]
    TimeValueTypeWithoutTimeReading,
    /// A time `valueType` on a type that reads no time.
    #[error("it declares a time `valueType` on a type that reads no time")]
    TimeValueTypeNotHeld,
    /// A list whose items are each read as they are, which naming no reading reads the whole list
    /// as instead.
    #[error("it reads each item of its list as it is")]
    ItemReadAsIs,
    /// A geometry type or policy on a value no geometry reading reads.
    #[error("it declares a geometry type or policy for a value it reads as no geometry")]
    GeometryWithoutGeometryReading,
    /// A URI template whose text classifies as another form.
    #[error("its URI template is written as text that reads as another template")]
    UriForm,
    /// A vocab value that is a URI template with no template syntax, which v5 text reads as a
    /// literal.
    #[error("its `vocab` value is a URI template without template syntax")]
    VocabLiteralTemplate,
    /// A type the data models it follows are not all named by.
    #[error("its `type` does not name every data model it follows")]
    TypeOmitsDataModel,
    /// An attribute named as a member of the entity template.
    #[error("it is an attribute named as a member of the entity template")]
    AttributeName,
    /// An attribute named as one of the entity's `GeoProperty` attributes that is no `GeoProperty`.
    #[error("it is an attribute ETSI GS CIM 009 v1.9.1 Table 5.2.4-1 names as a GeoProperty, but it is no GeoProperty")]
    GeoPropertyName,
    /// A sub-attribute named as a member or directive of the declaration holding it.
    #[error("it is a sub-attribute named as a member or directive of the declaration holding it")]
    SubAttributeName,
}

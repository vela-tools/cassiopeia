//! The attribute declarations of a lowered v4 document in mapping format v5, one type at a time, with
//! their instances and sub-attributes.

use crate::{
    attribute::Attribute,
    migration::{
        declared_transformation::{declares_transformation, sub_attribute},
        entity_migration::EntityMigration,
        migration_error::MigrationError,
        value_migration::PartsMerge,
    },
};
use cassiopeia_mapping::{
    document::{
        attribute_declaration::{AttributeDeclaration, SubAttributes},
        attribute_instances::AttributeInstances,
        coordinate_reading::CoordinateReading,
        dataset_id_declaration::DatasetIdDeclaration,
        geo_property_declaration::{GeoPropertyDeclaration, GeoPropertyValue},
        item_source::ItemSource,
        json_property_declaration::{JsonPropertyDeclaration, JsonPropertyValue},
        language_map_reading::LanguageMapReading,
        language_property_declaration::{LanguagePropertyDeclaration, LanguageValue},
        list_property_declaration::{ListPropertyDeclaration, ListPropertyValue},
        list_relationship_declaration::ListRelationshipDeclaration,
        object_list_declaration::ObjectListDeclaration,
        property_declaration::{PropertyDeclaration, PropertyValue},
        qualifiers::{QualifierDeclaration, Qualifiers},
        relationship_declaration::RelationshipDeclaration,
        relationship_objects::RelationshipObjects,
        template_form::Written,
        vocab_property_declaration::{VocabPropertyDeclaration, VocabPropertyValue},
    },
    refusal::declaration_path::DeclarationPath,
    template::uri::uri_template::{UriForm, UriTemplate},
};
use cassiopeia_mapping_v5::{
    empty_literal::EmptyLiteral,
    key_class::{KeyClass, classify},
};
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, entity_types::EntityTypes, ngsi_ld_uri::NgsiLdUri, value_type::ValueType};
use vec1::Vec1;

/// Why a sub-attribute v5 reads as a member or directive is left out.
const SUB_ATTRIBUTE_NAME_CAUSE: &str = "v5 reads a key of this name as a member or a directive of the declaration holding it, so the sub-attribute is left out";

/// Why a declaration keyed by its templated `datasetId` changes what current-state output keeps.
const TEMPLATED_DATASET_ID_CAUSE: &str = "the `datasetId` is a template and the declaration has an `observedAt` of its own: in current-state output v4 keeps one instance per declaration, while v5 keeps one per `datasetId` the records of an entity render";

/// Why an instance that is a further default instance is left out.
const SEVERAL_DEFAULTS_CAUSE: &str = "this instance is a further default instance, without a `datasetId` or with `@none`, which v5 refuses, so it is left out and the first default instance is kept";

/// Why an instance repeating the literal `datasetId` of an earlier one is left out.
const REPEATED_DATASET_ID_CAUSE: &str =
    "this instance repeats the literal `datasetId` of an earlier instance, which v5 refuses, so it is left out and the earlier instance is kept";

/// What one declaration converts to before its sub-attributes are added.
enum Head {
    /// A `Property`: its value, `valueType`, `unitCode` and qualifiers.
    Property(
        PropertyValue<Written>,
        Option<ValueType>,
        Option<QualifierDeclaration<Written>>,
        Qualifiers<Written>,
    ),
    /// A `GeoProperty`: its value, `valueType` and qualifiers.
    GeoProperty(GeoPropertyValue<Written>, Option<ValueType>, Qualifiers<Written>),
    /// A `LanguageProperty`: its `languageMap`, `valueType` and qualifiers.
    LanguageProperty(LanguageValue<Written>, Option<ValueType>, Qualifiers<Written>),
    /// A `VocabProperty`: its `vocab`, `valueType` and qualifiers.
    VocabProperty(VocabPropertyValue<Written>, Option<ValueType>, Qualifiers<Written>),
    /// A `ListProperty`: its `valueList`, `valueType` and qualifiers.
    ListProperty(ListPropertyValue<Written>, Option<ValueType>, Qualifiers<Written>),
    /// A `JsonProperty`: its `json`, `valueType` and qualifiers.
    JsonProperty(JsonPropertyValue<Written>, Option<ValueType>, Qualifiers<Written>),
    /// A `Relationship`: its `object`, `objectType` and qualifiers.
    Relationship(RelationshipObjects<Written>, Option<EntityTypes>, Qualifiers<Written>),
    /// A `ListRelationship`: its `objectList`, `objectType` and qualifiers.
    ListRelationship(ObjectListDeclaration<Written>, Option<EntityTypes>, Qualifiers<Written>),
}

impl Head {
    /// The declaration this head and `sub_attributes` make.
    fn with_sub_attributes(self, sub_attributes: SubAttributes<Written>) -> AttributeDeclaration<Written> {
        match self {
            Head::Property(value, value_type, unit_code, qualifiers) => AttributeDeclaration::Property(
                PropertyDeclaration::builder()
                    .value(value)
                    .value_type(value_type)
                    .unit_code(unit_code)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            Head::GeoProperty(value, value_type, qualifiers) => AttributeDeclaration::GeoProperty(
                GeoPropertyDeclaration::builder()
                    .value(value)
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            Head::LanguageProperty(value, value_type, qualifiers) => AttributeDeclaration::LanguageProperty(
                LanguagePropertyDeclaration::builder()
                    .value(value)
                    .reading(LanguageMapReading::Localized)
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            Head::VocabProperty(value, value_type, qualifiers) => AttributeDeclaration::VocabProperty(
                VocabPropertyDeclaration::builder()
                    .value(value)
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            Head::ListProperty(value, value_type, qualifiers) => AttributeDeclaration::ListProperty(
                ListPropertyDeclaration::builder()
                    .value(value)
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            Head::JsonProperty(value, value_type, qualifiers) => AttributeDeclaration::JsonProperty(
                JsonPropertyDeclaration::builder()
                    .value(value)
                    .value_type(value_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            Head::Relationship(object, object_type, qualifiers) => AttributeDeclaration::Relationship(
                RelationshipDeclaration::builder()
                    .object(object)
                    .object_type(object_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
            Head::ListRelationship(object_list, object_type, qualifiers) => AttributeDeclaration::ListRelationship(
                ListRelationshipDeclaration::builder()
                    .object_list(object_list)
                    .object_type(object_type)
                    .qualifiers(qualifiers)
                    .sub_attributes(sub_attributes)
                    .build(),
            ),
        }
    }
}

impl EntityMigration<'_> {
    /// The v5 form of the attribute, or sub-attribute, at `path`, lowered from the v4 `attribute`:
    /// its declaration, or its instances, or `None` when nothing of it is left.
    ///
    /// # Errors
    /// Returns the [`MigrationError`] of an identifier the migration cannot write.
    pub(crate) fn instances(
        &mut self,
        path: &DeclarationPath,
        instances: &AttributeInstances<Written>,
        attribute: Option<&Attribute>,
    ) -> Result<Option<AttributeInstances<Written>>, MigrationError> {
        match instances {
            AttributeInstances::Single(declaration) => {
                let converted = self.declaration(path, declaration, attribute)?;
                if converted.as_ref().is_some_and(AttributeDeclaration::is_keyed_by_dataset_id) {
                    self.log.changed(path, TEMPLATED_DATASET_ID_CAUSE.to_owned());
                }
                Ok(converted.map(|declaration| AttributeInstances::Single(Box::new(declaration))))
            }
            AttributeInstances::Multiple(declarations) => {
                let mut converted = Vec::with_capacity(declarations.len());
                for (index, declaration) in declarations.iter().enumerate() {
                    let instance_path = path.element(index);
                    if let Some(instance) = self.declaration(&instance_path, declaration, attribute)? {
                        converted.push((instance_path, instance));
                    }
                }
                let distinct = self.distinct_instances(path, converted);
                Ok(Vec1::try_from_vec(distinct).ok().map(AttributeInstances::Multiple))
            }
        }
    }

    /// The instances of the multi-attribute at `path` v5 reads (ETSI GS CIM 009 v1.9.1 clause
    /// 4.5.5): at most one default instance, and no two of one literal `datasetId`, each further one
    /// left out and listed as changed at its own path, as an instance keyed by its templated
    /// `datasetId` is at the path of the attribute. Each of `instances` comes with its own path.
    fn distinct_instances(
        &mut self,
        path: &DeclarationPath,
        instances: Vec<(DeclarationPath, AttributeDeclaration<Written>)>,
    ) -> Vec<AttributeDeclaration<Written>> {
        let mut kept = Vec::with_capacity(instances.len());
        let mut default_kept = false;
        let mut literals: Vec<NgsiLdUri> = Vec::new();
        let mut keyed = false;
        for (instance_path, instance) in instances {
            match instance.qualifiers().dataset_id() {
                None | Some(DatasetIdDeclaration::DefaultInstance) if default_kept => {
                    self.log.changed(&instance_path, SEVERAL_DEFAULTS_CAUSE.to_owned());
                    continue;
                }
                None | Some(DatasetIdDeclaration::DefaultInstance) => default_kept = true,
                Some(DatasetIdDeclaration::Uri(template)) => match template.form() {
                    UriForm::Literal(dataset_id) if literals.contains(dataset_id) => {
                        self.log.changed(&instance_path, REPEATED_DATASET_ID_CAUSE.to_owned());
                        continue;
                    }
                    // The list keeps its own copy of each literal, while the instance moves on.
                    UriForm::Literal(dataset_id) => literals.push(dataset_id.clone()),
                    UriForm::Whole(_) | UriForm::Composite(_) | UriForm::Rendered(_) => {}
                },
                // A format v4 document declares no `each`, so lowering gives none.
                Some(DatasetIdDeclaration::V4(_) | DatasetIdDeclaration::Each { .. }) => {}
            }
            keyed |= instance.is_keyed_by_dataset_id();
            kept.push(instance);
        }
        if keyed {
            self.log.changed(path, TEMPLATED_DATASET_ID_CAUSE.to_owned());
        }
        kept
    }

    /// The v5 form of the declaration at `path`, lowered from the v4 `attribute`, or `None` when v4
    /// writes nothing for it. The declaration counts as exact when converting it, its
    /// sub-attributes apart, lists no finding.
    fn declaration(
        &mut self,
        path: &DeclarationPath,
        declaration: &AttributeDeclaration<Written>,
        attribute: Option<&Attribute>,
    ) -> Result<Option<AttributeDeclaration<Written>>, MigrationError> {
        let start = self.log.start();
        let Some(head) = self.head(path, declaration, attribute)? else {
            return Ok(None);
        };
        let exact = !self.log.listed_since(start);
        let sub_attributes = self.sub_attributes(path, declaration.kind(), declaration.sub_attributes(), attribute)?;
        if exact {
            self.log.count_exact();
        }
        Ok(Some(head.with_sub_attributes(sub_attributes)))
    }

    /// The sub-attributes of the declaration of `kind` at `path`, each converted, and each v5 reads
    /// as a member or directive of the declaration left out and listed as changed.
    fn sub_attributes(
        &mut self,
        path: &DeclarationPath,
        kind: NgsiLdAttributeKind,
        sub_attributes: &SubAttributes<Written>,
        attribute: Option<&Attribute>,
    ) -> Result<SubAttributes<Written>, MigrationError> {
        let mut converted = SubAttributes::with_capacity(sub_attributes.len());
        for (name, instances) in sub_attributes {
            let sub_path = path.key(name.as_str());
            if classify(kind, name.as_str()) != KeyClass::SubAttribute {
                self.log.changed(&sub_path, SUB_ATTRIBUTE_NAME_CAUSE.to_owned());
                continue;
            }
            if let Some(instances) = self.instances(&sub_path, instances, sub_attribute(attribute, name))? {
                // The migrated document owns its names, apart from the lowered one.
                converted.insert(name.clone(), instances);
            }
        }
        Ok(converted)
    }

    /// What the declaration at `path` converts to before its sub-attributes, or `None` when v4
    /// writes nothing for it.
    fn head(
        &mut self,
        path: &DeclarationPath,
        declaration: &AttributeDeclaration<Written>,
        attribute: Option<&Attribute>,
    ) -> Result<Option<Head>, MigrationError> {
        // The migrated document owns its value types and object types, apart from the lowered ones.
        Ok(match declaration {
            AttributeDeclaration::Property(property) => self.property_head(path, property, attribute),
            AttributeDeclaration::GeoProperty(geo) => {
                let lowered = geo.value();
                let Some(value) = self.value(
                    &path.key("value"),
                    lowered.value(),
                    PartsMerge::of_geo_property(lowered.target()),
                    EmptyLiteral::Refused,
                ) else {
                    return Ok(None);
                };
                let qualifiers = self.qualifiers(path, geo.qualifiers());
                Some(Head::GeoProperty(
                    GeoPropertyValue::new(value.into(), lowered.target(), lowered.geometry(), CoordinateReading::FromText),
                    self.held_value_type(path, geo.value_type().as_ref()),
                    qualifiers,
                ))
            }
            AttributeDeclaration::LanguageProperty(language) => {
                let Some(value) = self.language_value(&path.key("languageMap"), language.value()) else {
                    return Ok(None);
                };
                let qualifiers = self.qualifiers(path, language.qualifiers());
                Some(Head::LanguageProperty(
                    value,
                    self.held_value_type(path, language.value_type().as_ref()),
                    qualifiers,
                ))
            }
            AttributeDeclaration::VocabProperty(vocab) => {
                let value = match vocab.value() {
                    VocabPropertyValue::V4 { value, reading } => self.vocab_value(&path.key("vocab"), value, *reading),
                    // The migrated document owns its terms; the lowered ones are only borrowed.
                    terms @ VocabPropertyValue::Terms { .. } => Some(terms.clone()),
                };
                let Some(value) = value else {
                    return Ok(None);
                };
                let qualifiers = self.qualifiers(path, vocab.qualifiers());
                Some(Head::VocabProperty(value, self.held_value_type(path, vocab.value_type().as_ref()), qualifiers))
            }
            AttributeDeclaration::ListProperty(list) => {
                let lowered = list.value();
                let Some(value) = self.value(&path.key("valueList"), lowered.value(), PartsMerge::Gathered, EmptyLiteral::Refused) else {
                    return Ok(None);
                };
                let (reading, value_type) = self.list_reading(path, lowered.reading(), list.value_type().as_ref());
                let qualifiers = self.qualifiers(path, list.qualifiers());
                Some(Head::ListProperty(
                    ListPropertyValue::new(value.into(), reading, lowered.geometry()),
                    value_type,
                    qualifiers,
                ))
            }
            AttributeDeclaration::JsonProperty(json) => {
                let lowered = json.value();
                let Some(value) = self.value(
                    &path.key("json"),
                    lowered.value(),
                    PartsMerge::of_json_property(lowered.reading()),
                    EmptyLiteral::Kept,
                ) else {
                    return Ok(None);
                };
                let qualifiers = self.qualifiers(path, json.qualifiers());
                Some(Head::JsonProperty(
                    JsonPropertyValue::new(value.into(), lowered.reading()),
                    self.held_value_type(path, json.value_type().as_ref()),
                    qualifiers,
                ))
            }
            AttributeDeclaration::Relationship(relationship) => {
                let object = self.objects(&path.key("object"), relationship.object())?;
                let qualifiers = self.qualifiers(path, relationship.qualifiers());
                // The migrated declaration owns its object type; the lowered one is only borrowed.
                Some(Head::Relationship(object, relationship.object_type().clone(), qualifiers))
            }
            AttributeDeclaration::ListRelationship(relationship) => {
                let object_list = self.object_list(&path.key("objectList"), relationship.object_list())?;
                let qualifiers = self.qualifiers(path, relationship.qualifiers());
                // The migrated declaration owns its object type; the lowered one is only borrowed.
                Some(Head::ListRelationship(object_list, relationship.object_type().clone(), qualifiers))
            }
        })
    }

    /// What the `Property` at `path`, lowered from the v4 `attribute`, converts to before its
    /// sub-attributes, or `None` when v4 writes nothing for it.
    fn property_head(&mut self, path: &DeclarationPath, property: &PropertyDeclaration<Written>, attribute: Option<&Attribute>) -> Option<Head> {
        let lowered = property.value();
        let value = self.value(
            &path.key("value"),
            lowered.value(),
            PartsMerge::of_property(lowered.reading()),
            EmptyLiteral::Refused,
        )?;
        let (reading, value_type) = self.property_reading(path, lowered.reading(), declares_transformation(attribute), property.value_type().as_ref());
        let unit_code = property
            .unit_code()
            .as_ref()
            .and_then(|unit_code| self.unit_code(&path.key("unitCode"), unit_code));
        let qualifiers = self.qualifiers(path, property.qualifiers());
        Some(Head::Property(
            PropertyValue::new(value.into(), reading, lowered.geometry()),
            value_type,
            unit_code,
            qualifiers,
        ))
    }

    /// The `object` at `path` a `Relationship` lowered from v4 links to.
    fn objects(&mut self, path: &DeclarationPath, objects: &RelationshipObjects<Written>) -> Result<RelationshipObjects<Written>, MigrationError> {
        Ok(match objects {
            RelationshipObjects::One(template) => RelationshipObjects::One(self.identifier(path, template)?),
            RelationshipObjects::List(templates) => RelationshipObjects::List(self.identifiers(path, templates)?),
        })
    }

    /// The `objectList` at `path` a `ListRelationship` lowered from v4 links to: the tokens of its
    /// `source` read as the items of an `each` element.
    fn object_list(&mut self, path: &DeclarationPath, object_list: &ObjectListDeclaration<Written>) -> Result<ObjectListDeclaration<Written>, MigrationError> {
        Ok(match object_list {
            ObjectListDeclaration::Template(template) => ObjectListDeclaration::Template(self.identifier(path, template)?),
            ObjectListDeclaration::Elements(templates) => ObjectListDeclaration::Elements(self.identifiers(path, templates)?),
            ObjectListDeclaration::Each { items, object } => ObjectListDeclaration::Each {
                items: ItemSource::Template(match items {
                    ItemSource::Template(template) => self.templates.template(template),
                    ItemSource::V4Tokens(templates) => self.token_items(&path.key("each"), templates),
                }),
                object: self.identifier(&path.key("object"), object)?,
            },
        })
    }

    /// The URI templates of the array at `path`, each converted.
    fn identifiers(&mut self, path: &DeclarationPath, templates: &Vec1<UriTemplate>) -> Result<Vec1<UriTemplate>, MigrationError> {
        let mut index = 0;
        templates.try_mapped_ref(|template| {
            let element = path.element(index);
            index += 1;
            self.identifier(&element, template)
        })
    }
}

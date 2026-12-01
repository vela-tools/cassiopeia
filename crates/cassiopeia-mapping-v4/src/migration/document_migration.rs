//! A lowered v4 document in mapping format v5: its entity templates in the lowering's labels and
//! order, each synthetic entity a peer of its own, without the v4 declarer.

use crate::{
    attribute::Attributes,
    mapping::Mapping,
    migration::{
        declared_transformation::inert_relationships,
        entity_migration::EntityMigration,
        migration_error::MigrationError,
        migration_log::MigrationLog,
        template_migration::{DATE_SHIFT_CAUSE, TemplateScope},
    },
    synthetic_entity::SyntheticEntity,
};
use cassiopeia_mapping::{
    document::{
        attribute_declaration::AttributeDeclaration,
        attribute_instances::AttributeInstances,
        each_declaration::EachDeclaration,
        entity_label::EntityLabel,
        entity_template::EntityTemplate,
        item_binding::ItemBinding,
        item_source::ItemSource,
        mapping_document::MappingDocument,
        object_list_declaration::ObjectListDeclaration,
        scope_declaration::ScopeDeclaration,
        template_form::Written,
    },
    refusal::declaration_path::DeclarationPath,
    template::{
        namespace_reads::{BoundNamespace, NamespaceRead, namespace_reads},
        template_namespaces::TemplateNamespaces,
        uri::uri_template::UriTemplate,
    },
};
use cassiopeia_mapping_v5::entity_keys::{ENTITY_MEMBERS, GEO_PROPERTIES};
use cassiopeia_ngsi_ld::{data_models::DataModels, entity::attribute::NgsiLdAttributeKind};
use indexmap::IndexMap;
use vec1::Vec1;

/// Why a synthetic entity reading `observedAt` changes.
const RANKED_CAUSE: &str = "v4 never ranks the records of a synthetic entity by `observedAt`, while v5 ranks those of every entity template";

/// Why a synthetic entity following other data models than its mapping's own entity changes.
const CONTEXT_CAUSE: &str = "v4 writes a synthetic entity with the `@context` of its mapping's own entity, while v5 writes this entity template with the `@context` of its own data models, so under the `default` context mode its `@context` can differ, and with it the extension of the file it is written to";

/// Why a token's entity reading the record changes.
const TOKEN_RECORD_CAUSE: &str =
    "a template of this entity reads the record beyond its token, which v4 replaced by the token, so v4 read nothing there and v5 reads the record";

/// Why an attribute named as a member of the entity template is left out.
const ENTITY_MEMBER_CAUSE: &str = "v5 reads a key of this name as a member of the entity template, so the attribute is left out";

/// Why an attribute ETSI GS CIM 009 v1.9.1 Table 5.2.4-1 types as a `GeoProperty` is left out.
const GEO_PROPERTY_CAUSE: &str =
    "ETSI GS CIM 009 v1.9.1 Table 5.2.4-1 makes an attribute of this name a GeoProperty, which v5 requires, so the attribute is left out";

/// Why a link to a synthetic entity v4 never writes is left out.
const UNPRODUCED_CAUSE: &str =
    "the relationship links to the synthetic entity it declares, which v4 writes for no record, since the relationship has no `source`";

/// Why a relationship of a synthetic entity is left out.
const INERT_CAUSE: &str = "a relationship of a synthetic entity links nothing, since v4 builds no object for it";

/// Why a data model of a repository Smart Data Models does not publish is left out, after the
/// model it names.
const UNPUBLISHED_REPOSITORY_CAUSE: &str = "is of a repository not named `dataModel.<Subject>`, as Smart Data Models names every repository it publishes, which v5 refuses, so the entity template declares its type alone: its entities are checked against the schema named after the type at the schemas folder root, where v4 looked under the repository";

/// The v5 form of the lowered v4 document `lowered`, listing what the conversion finds in `log`;
/// `mapping` is the v4 document it is lowered from.
///
/// # Errors
/// Returns the [`MigrationError`] of an identifier the migration cannot write.
pub(crate) fn migrate_document(mapping: &Mapping, lowered: &MappingDocument, log: &mut MigrationLog) -> Result<MappingDocument, MigrationError> {
    let labels = lowered.entities().keys().collect::<Vec<&EntityLabel>>();
    let own_models = lowered
        .entities()
        .values()
        .find(|template| template.declarer().is_none())
        .map(EntityTemplate::data_models);
    let mut entities = IndexMap::with_capacity(lowered.entities().len());
    for (label, template) in lowered.entities() {
        let path = DeclarationPath::document().label(label);
        let attributes = match template.declarer() {
            Some(declarer) => mapping
                .attributes()
                .get(declarer.relationship())
                .and_then(|relationship| relationship.synthetic_entity().as_deref())
                .map(SyntheticEntity::attributes),
            None => Some(mapping.attributes()),
        };
        let migrated = migrate_entity(&path, template, attributes, &labels, own_models, log)?;
        // The migrated document owns its labels, apart from the lowered one.
        entities.insert(label.clone(), migrated);
    }
    Ok(MappingDocument::new(TemplateNamespaces::Entities, entities))
}

/// The v5 form of the entity template at `path`, lowered from the v4 `attributes`; `labels` are the
/// labels of the document's entity templates, and `own_models` the data models of its own entity.
fn migrate_entity(
    path: &DeclarationPath,
    template: &EntityTemplate,
    attributes: Option<&Attributes>,
    labels: &[&EntityLabel],
    own_models: Option<&DataModels>,
    log: &mut MigrationLog,
) -> Result<EntityTemplate, MigrationError> {
    let per_token = template.each().as_ref().is_some_and(|each| each.binding() == ItemBinding::PositionalRecord);
    let scope = if per_token { TemplateScope::Token } else { TemplateScope::Record };
    let mut migration = EntityMigration::new(log, scope);
    let start = migration.log.start();
    let id_path = path.key("id");
    let id = match template.declarer() {
        Some(declarer) => match declarer.gate() {
            Some(gate) => migration.gated_identifier(&id_path, template.id(), gate, declarer.relationship())?,
            None => migration.identifier(&id_path, template.id())?,
        },
        None => migration.identifier(&id_path, template.id())?,
    };
    let each = template.each().as_ref().map(|each| {
        let items = match each.items() {
            ItemSource::Template(items) => migration.templates.template(items),
            ItemSource::V4Tokens(templates) => migration.token_items(&path.key("each"), templates),
        };
        EachDeclaration::new(ItemSource::Template(items), ItemBinding::Namespace)
    });
    let scope = template
        .scope()
        .as_ref()
        .map(|scope| ScopeDeclaration::new(scope.templates().mapped_ref(|template| migration.templates.template(template))));
    let expires_at = template.expires_at().as_ref().map(|expires_at| migration.templates.template(expires_at));
    let data_models = published_models(&path.key("dataModel"), template.data_models(), migration.log);
    if template.declarer().is_some() && template.attributes().values().any(observes) {
        migration.log.changed(path, RANKED_CAUSE.to_owned());
    }
    // v4 resolves no `@context` for a synthetic entity, which takes the one its mapping's own entity
    // is written with, so under the `default` mode only a peer of other data models resolves another.
    if template.declarer().is_some() && own_models.is_some_and(|models| models != template.data_models()) {
        migration.log.changed(path, CONTEXT_CAUSE.to_owned());
    }
    let mut exact = !migration.log.listed_since(start);

    let mut migrated = IndexMap::with_capacity(template.attributes().len());
    for (name, instances) in template.attributes() {
        let attribute_path = path.key(name.as_str());
        if ENTITY_MEMBERS.contains(&name.as_str()) {
            migration.log.changed(&attribute_path, ENTITY_MEMBER_CAUSE.to_owned());
            continue;
        }
        if GEO_PROPERTIES.contains(&name.as_str()) && instances.first().kind() != NgsiLdAttributeKind::GeoProperty {
            migration.log.changed(&attribute_path, GEO_PROPERTY_CAUSE.to_owned());
            continue;
        }
        if links_unproduced(instances, labels) {
            migration.log.dropped(&attribute_path, UNPRODUCED_CAUSE.to_owned());
            continue;
        }
        let attribute = attributes.and_then(|attributes| attributes.get(name));
        if let Some(instances) = migration.instances(&attribute_path, instances, attribute)? {
            // The migrated document owns its names, apart from the lowered one.
            migrated.insert(name.clone(), instances);
        }
    }
    if per_token && migration.templates.reads_record() {
        migration.log.changed(path, TOKEN_RECORD_CAUSE.to_owned());
        exact = false;
    }
    if migration.templates.shifts_dates() {
        migration.log.changed(path, DATE_SHIFT_CAUSE.to_owned());
        exact = false;
    }
    if exact {
        migration.log.count_exact();
    }
    if let (Some(_), Some(attributes)) = (template.declarer(), attributes) {
        for relationship in inert_relationships(attributes) {
            // The fold grows its own path from the entity's, which the loop still reads.
            let relationship_path = relationship.iter().fold(path.clone(), |owner, name| owner.key(name.as_str()));
            migration.log.dropped(&relationship_path, INERT_CAUSE.to_owned());
        }
    }

    // The migrated template owns its types and models, apart from the lowered one.
    Ok(EntityTemplate::builder()
        .id(id)
        .entity_type(template.entity_type().clone())
        .data_models(data_models)
        .scope(scope)
        .expires_at(expires_at)
        .each(each)
        .attributes(migrated)
        .build())
}

/// The data models of `models` v5 reads at `path`: those of a repository Smart Data Models publishes,
/// each other one left out and listed as changed.
fn published_models(path: &DeclarationPath, models: &DataModels, log: &mut MigrationLog) -> DataModels {
    let mut published = Vec::with_capacity(models.iter().len());
    for model in models {
        if model.repository().has_published_name() {
            // The migrated template owns its models, apart from the lowered one.
            published.push(model.clone());
        } else {
            log.changed(path, format!("`{model}` {UNPUBLISHED_REPOSITORY_CAUSE}"));
        }
    }
    Vec1::try_from_vec(published).map_or_else(|_| DataModels::default(), DataModels::from)
}

/// Whether any declaration of `instances`, or of their sub-attributes, declares an `observedAt`.
fn observes(instances: &AttributeInstances<Written>) -> bool {
    instances
        .declarations()
        .iter()
        .any(|declaration| declaration.qualifiers().observed_at().is_some() || declaration.sub_attributes().values().any(observes))
}

/// Whether a declaration of `instances` links to the entity template of a label none of `labels` is:
/// the peer of a synthetic entity v4 writes for no record, which the lowering produces no template
/// for.
fn links_unproduced(instances: &AttributeInstances<Written>, labels: &[&EntityLabel]) -> bool {
    instances.declarations().iter().any(|declaration| match declaration {
        AttributeDeclaration::Relationship(relationship) => relationship.object().templates().iter().any(|template| reads_unknown_label(template, labels)),
        AttributeDeclaration::ListRelationship(relationship) => match relationship.object_list() {
            ObjectListDeclaration::Template(template) => reads_unknown_label(template, labels),
            ObjectListDeclaration::Elements(templates) => templates.iter().any(|template| reads_unknown_label(template, labels)),
            ObjectListDeclaration::Each { object, .. } => reads_unknown_label(object, labels),
        },
        AttributeDeclaration::Property(_)
        | AttributeDeclaration::GeoProperty(_)
        | AttributeDeclaration::LanguageProperty(_)
        | AttributeDeclaration::VocabProperty(_)
        | AttributeDeclaration::ListProperty(_)
        | AttributeDeclaration::JsonProperty(_) => false,
    })
}

/// Whether `template`, read under v5's namespaces, reads the identifiers of a label none of `labels`
/// is.
fn reads_unknown_label(template: &UriTemplate, labels: &[&EntityLabel]) -> bool {
    template.namespaces() == TemplateNamespaces::Entities
        && namespace_reads(&template.form().to_string(), BoundNamespace::Ids)
            .iter()
            .any(|read| matches!(read, NamespaceRead::Member(read) if !labels.iter().any(|label| label.as_str() == *read)))
}

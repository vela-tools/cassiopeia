use crate::attribute::{
    declaration_output::DeclarationOutput,
    declared_instances::declared_instances,
    declared_value::DeclaredValue,
    earlier_instance::EarlierInstance,
    metadata::MetadataExtractor,
    relationship_content::relationship_content,
    resolution_context::ResolutionContext,
    resolution_error::{ResolutionError, Result},
    value_resolution::{convert_declared, read_declared},
};
use cassiopeia_ir::{
    attribute_content::AttributeContent,
    attribute_metadata::AttributeMetadata,
    instance_index::InstanceIndex,
    instance_name::InstanceName,
    metadata::MetadataStorage,
    resolved_attribute::ResolvedAttribute,
    resolved_instance::ResolvedInstance,
};
use cassiopeia_mapping::{
    declaration_trail::{DeclarationTrail, Nesting},
    document::{attribute_declaration::AttributeDeclaration, attribute_instances::AttributeInstances, template_form::Compiled},
    instance_key::InstanceKey,
};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use smallvec::SmallVec;

/// Where the metadata of a declaration being resolved goes.
#[derive(Debug, Clone, Copy)]
enum MetadataSite<'d> {
    /// A top-level attribute, whose qualifiers and sub-attributes are recorded under its name.
    TopLevel(&'d AttributeInstances<Compiled>),
    /// A sub-attribute, whose own qualifiers and sub-attributes the metadata extractor gathers as
    /// it resolves it.
    Nested,
}

/// What one instance of a top-level attribute resolved to against the record: the declaration it
/// was resolved through, the instance an item of its `each` names, and what it carries and is
/// qualified by.
pub(crate) struct ResolvedEntry {
    /// The position of the declaration among the attribute's declarations.
    pub(crate) declaration: usize,
    /// The instance the item the instance was rendered for names, or `None` for the one instance a
    /// declaration without `each` gives.
    pub(crate) key: Option<InstanceKey>,
    /// What the instance carries, `None` when it resolved to nothing.
    pub(crate) content: Option<AttributeContent>,
    /// What the instance is qualified by.
    pub(crate) metadata: AttributeMetadata,
}

/// Resolves one top-level attribute into what it carries against the record, or `None` when it
/// carries nothing.
///
/// Only a top-level attribute can declare instances (ETSI GS CIM 009 v1.9.1 clause 4.5.5). A
/// relationship's objects, of every instance, were minted by the expander and travel on the
/// entity, so it resolves to its metadata alone, unless a declaration of it is keyed by the
/// `datasetId` each record, or each item of its `each`, renders: it gives one instance per dataset
/// its records named, which resolves as a Property-family instance does, to the objects the record
/// gave that instance. A declaration with `each` gives one instance per item, so even declared once
/// it resolves as instances do.
pub(crate) fn resolve(ctx: &mut ResolutionContext, attr_name: &NameBuf, instances: &AttributeInstances<Compiled>) -> Result<Option<ResolvedAttribute>> {
    match instances {
        AttributeInstances::Single(declaration) if declaration.each().is_none() => {
            resolve_declaration(ctx, attr_name, declaration, MetadataSite::TopLevel(instances))
        }
        AttributeInstances::Multiple(declarations)
            if !instances.is_keyed_by_dataset_id()
                && matches!(
                    declarations.first(),
                    AttributeDeclaration::Relationship(_) | AttributeDeclaration::ListRelationship(_)
                ) =>
        {
            resolve_relationship(ctx, attr_name, MetadataSite::TopLevel(instances))?;
            Ok(None)
        }
        AttributeInstances::Single(_) | AttributeInstances::Multiple(_) => resolve_instances(ctx, attr_name, instances),
    }
}

/// Resolves a sub-attribute's declaration into the one content it contributes.
pub(crate) fn resolve_content(ctx: &ResolutionContext, key: &NameBuf, declaration: &AttributeDeclaration<Compiled>) -> Result<Option<AttributeContent>> {
    resolve_declaration(&mut ctx.child(ctx.input.record()), key, declaration, MetadataSite::Nested)
}

/// Resolves one declaration into what it produces where it sits (see [`DeclarationOutput`]), or
/// `None` when it carries nothing.
///
/// Its value is read first, then its metadata resolved, then its value converted, so a template
/// failure anywhere costs the declaration before any refusal of its value is recorded.
fn resolve_declaration<O: DeclarationOutput>(
    ctx: &mut ResolutionContext,
    attr_name: &NameBuf,
    declaration: &AttributeDeclaration<Compiled>,
    site: MetadataSite<'_>,
) -> Result<Option<O>> {
    if ctx.recursion_limit_exceeded() {
        return Err(ResolutionError::RecursionLimitExceeded { depth: ctx.depth });
    }
    let Some(declared) = DeclaredValue::of_declaration(declaration) else {
        return resolve_declared_relationship(ctx, attr_name, declaration, site);
    };
    let read = read_declared(ctx, attr_name, declared)?;
    record_metadata(ctx, attr_name, site)?;
    Ok(convert_declared(ctx, attr_name, read))
}

/// Resolves a top-level attribute declaring instances, or one instance per item of an `each`, into
/// one entry per instance, with the per-item metadata recorded at the same position, or `None` when
/// no instance resolved.
///
/// An instance that resolved to nothing keeps its entry, carrying no content, so the entry at index
/// `i` stays aligned with the per-item metadata recorded for it (ETSI GS CIM 009 v1.9.1 clause
/// 4.5.5).
fn resolve_instances(ctx: &mut ResolutionContext, attr_name: &NameBuf, instances: &AttributeInstances<Compiled>) -> Result<Option<ResolvedAttribute>> {
    let (resolved, metadata): (Vec<ResolvedInstance>, Vec<AttributeMetadata>) = resolve_entries(ctx, attr_name, instances)?
        .into_iter()
        .map(|entry| (ResolvedInstance::new(InstanceIndex::from(entry.declaration), entry.content), entry.metadata))
        .unzip();
    if let Some(sink) = &mut ctx.metadata {
        // The map owns its key, which is only borrowed from the mapping's declaration.
        sink.insert(attr_name.clone(), MetadataStorage::per_item(metadata));
    }
    Ok(resolved
        .iter()
        .any(|instance| instance.content().is_some())
        .then_some(ResolvedAttribute::Instances(resolved)))
}

/// Resolves every instance the declarations of the top-level attribute `attr_name` give against the
/// record `ctx` reads (see [`declared_instances`]), each into what it carries and what it is
/// qualified by, in order.
///
/// Each instance's value is read through its own declaration, then its metadata resolved, then its
/// value converted, and the objects of a relationship instance are read as its content when a
/// declaration of the attribute is keyed by `datasetId` (see [`relationship_content`]). Every
/// template of an instance an item of an `each` gives reads that item, and one that fails to render
/// costs that instance alone, recorded under the attribute and the item's position. A qualifier or
/// sub-attribute an instance without an item declares exactly as an earlier one did takes what that
/// one resolved to (see [`EarlierInstance`]).
///
/// # Errors
/// Returns [`ResolutionError::Template`] when a template of an instance no item gives fails to
/// render, which costs the attribute, and [`ResolutionError::RecursionLimitExceeded`] past the
/// guard depth.
pub(crate) fn resolve_entries(ctx: &ResolutionContext, attr_name: &NameBuf, instances: &AttributeInstances<Compiled>) -> Result<Vec<ResolvedEntry>> {
    let owner = DeclarationTrail::below(attr_name, Nesting::SubAttribute, ctx.owners);
    let declarations = instances.declarations();
    let mut entries: Vec<ResolvedEntry> = Vec::with_capacity(declarations.len());
    for declared in declared_instances(ctx, attr_name, declarations) {
        let instance = match instances {
            AttributeInstances::Single(_) => None,
            AttributeInstances::Multiple(_) => Some(InstanceIndex::from(declared.index)),
        };
        let Some(item) = declared.item else {
            let (content, metadata) = {
                let earlier: SmallVec<[EarlierInstance<'_>; 4]> = entries
                    .iter()
                    .filter(|entry| entry.key.is_none())
                    .filter_map(|entry| {
                        Some(EarlierInstance {
                            declaration: declarations.get(entry.declaration)?,
                            metadata: &entry.metadata,
                        })
                    })
                    .collect();
                resolve_entry(ctx, &owner, attr_name, instance, declared.declaration, &earlier)?
            };
            entries.push(ResolvedEntry {
                declaration: declared.index,
                key: None,
                content,
                metadata,
            });
            continue;
        };
        match resolve_entry(&ctx.with_item(&item.value), &owner, attr_name, instance, declared.declaration, &[]) {
            Ok((content, metadata)) => entries.push(ResolvedEntry {
                declaration: declared.index,
                key: Some(item.key),
                content,
                metadata,
            }),
            Err(ResolutionError::Template { source }) => {
                // The key owns the name, which is only borrowed from the mapping's declaration.
                ctx.dropped
                    .templates
                    .record(&ctx.sited(InstanceName::of_item(attr_name.clone(), item.position)), ctx.entity, source);
            }
            Err(other @ ResolutionError::RecursionLimitExceeded { .. }) => return Err(other),
        }
    }
    Ok(entries)
}

/// Resolves one instance of the top-level attribute `attr_name`, given by `declaration`, the one at
/// `instance` among its declarations when it declares several, into what it carries and what it is
/// qualified by, beneath `owner`.
fn resolve_entry(
    ctx: &ResolutionContext,
    owner: &DeclarationTrail<'_>,
    attr_name: &NameBuf,
    instance: Option<InstanceIndex>,
    declaration: &AttributeDeclaration<Compiled>,
    earlier: &[EarlierInstance<'_>],
) -> Result<(Option<AttributeContent>, AttributeMetadata)> {
    if ctx.recursion_limit_exceeded() {
        return Err(ResolutionError::RecursionLimitExceeded { depth: ctx.depth });
    }
    let path = MetadataExtractor::base_path(ctx, attr_name, instance, declaration);
    let Some(declared) = DeclaredValue::of_declaration(declaration) else {
        let metadata = MetadataExtractor::metadata_of(ctx, owner, &path, declaration, earlier)?;
        return Ok((relationship_content(ctx, attr_name, instance, declaration), metadata));
    };
    let read = read_declared(ctx, attr_name, declared)?;
    let metadata = MetadataExtractor::metadata_of(ctx, owner, &path, declaration, earlier)?;
    Ok((convert_declared::<AttributeContent>(ctx, attr_name, read), metadata))
}

/// Resolves a relationship declaration of the attribute `attr_name`, which holds no value to read.
///
/// A declaration keyed by the `datasetId` each record renders gives the instance its record names,
/// whose content is the objects the record gave it (see [`relationship_content`]), and records the
/// metadata of the instance only when it has some. Any other relationship's objects travel on the
/// entity, so it resolves to its metadata alone (see [`resolve_relationship`]).
fn resolve_declared_relationship<O: DeclarationOutput>(
    ctx: &mut ResolutionContext,
    attr_name: &NameBuf,
    declaration: &AttributeDeclaration<Compiled>,
    site: MetadataSite<'_>,
) -> Result<Option<O>> {
    if matches!(site, MetadataSite::TopLevel(_)) && declaration.is_keyed_by_dataset_id() {
        let Some(content) = relationship_content(ctx, attr_name, None, declaration) else {
            return Ok(None);
        };
        record_metadata(ctx, attr_name, site)?;
        return Ok(Some(O::single(content.into())));
    }
    resolve_relationship(ctx, attr_name, site)?;
    Ok(None)
}

/// Resolves a relationship attribute.
///
/// The relationship's objects were minted by the expander and travel on the entity, directly or
/// grouped per instance; the value itself is materialised later, so this only records the
/// attribute's metadata and contributes no entry to the value map.
fn resolve_relationship(ctx: &mut ResolutionContext, attr_name: &NameBuf, site: MetadataSite<'_>) -> Result<()> {
    if ctx.relationships.has_objects(attr_name) {
        record_metadata(ctx, attr_name, site)?;
    }
    Ok(())
}

/// Extracts a top-level attribute's metadata and records it on the root context.
///
/// Only the root context carries a metadata sink; a sub-attribute's own metadata is gathered
/// directly by the metadata extractor as it resolves it, so extracting it here would duplicate that
/// work at every level of nesting.
fn record_metadata(ctx: &mut ResolutionContext, attr_name: &NameBuf, site: MetadataSite<'_>) -> Result<()> {
    let MetadataSite::TopLevel(instances) = site else {
        return Ok(());
    };
    if ctx.metadata.is_none() {
        return Ok(());
    }
    if let Some(storage) = MetadataExtractor::extract(ctx, attr_name, instances)?
        && let Some(metadata) = &mut ctx.metadata
    {
        // The map owns its key, which is only borrowed from the mapping's declaration.
        metadata.insert(attr_name.clone(), storage);
    }

    Ok(())
}

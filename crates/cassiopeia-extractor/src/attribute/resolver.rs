use crate::attribute::{
    declaration_output::DeclarationOutput,
    declared_value::DeclaredValue,
    metadata::MetadataExtractor,
    resolution_context::ResolutionContext,
    resolution_error::{ResolutionError, Result},
    value_resolution::{convert_declared, read_declared},
};
use cassiopeia_ir::{attribute_content::AttributeContent, resolved_attribute::ResolvedAttribute};
use cassiopeia_mapping::document::{attribute_declaration::AttributeDeclaration, attribute_instances::AttributeInstances, template_form::Compiled};
use cassiopeia_ngsi_ld::entity::name::NameBuf;

/// Where the metadata of a declaration being resolved goes.
#[derive(Debug, Clone, Copy)]
enum MetadataSite<'d> {
    /// A top-level attribute, whose qualifiers and sub-attributes are recorded under its name.
    TopLevel(&'d AttributeInstances<Compiled>),
    /// A sub-attribute, whose own qualifiers and sub-attributes the metadata extractor gathers as
    /// it resolves it.
    Nested,
}

/// Resolves one top-level attribute into what it carries against the record, or `None` when it
/// carries nothing.
///
/// Only a top-level attribute can declare instances (ETSI GS CIM 009 v1.9.1 clause 4.5.5). A
/// relationship's objects, of every instance, were minted by the expander and travel on the
/// entity, so it resolves to its metadata alone.
pub(crate) fn resolve(ctx: &mut ResolutionContext, attr_name: &NameBuf, instances: &AttributeInstances<Compiled>) -> Result<Option<ResolvedAttribute>> {
    match instances {
        AttributeInstances::Single(declaration) => resolve_declaration(ctx, attr_name, declaration, MetadataSite::TopLevel(instances)),
        AttributeInstances::Multiple(declarations) => match declarations.first() {
            AttributeDeclaration::Relationship(_) | AttributeDeclaration::ListRelationship(_) => {
                resolve_relationship(ctx, attr_name, MetadataSite::TopLevel(instances))?;
                Ok(None)
            }
            AttributeDeclaration::Property(_)
            | AttributeDeclaration::GeoProperty(_)
            | AttributeDeclaration::LanguageProperty(_)
            | AttributeDeclaration::VocabProperty(_)
            | AttributeDeclaration::ListProperty(_)
            | AttributeDeclaration::JsonProperty(_) => resolve_instances(ctx, attr_name, instances, declarations.as_slice()),
        },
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
        resolve_relationship(ctx, attr_name, site)?;
        return Ok(None);
    };
    let read = read_declared(ctx, attr_name, declared)?;
    record_metadata(ctx, attr_name, site)?;
    Ok(convert_declared(ctx, attr_name, read))
}

/// Resolves a top-level attribute declaring instances into one entry per declared instance, or
/// `None` when no instance resolved.
///
/// Each instance's value is read and converted through its own declaration. An instance that
/// resolved to nothing keeps its entry, carrying no content, so the entry at index `i` stays aligned
/// with the per-item metadata recorded for instance `i` (ETSI GS CIM 009 v1.9.1 clause 4.5.5). An
/// instance the context does not select is not read at all and carries no content either.
fn resolve_instances(
    ctx: &mut ResolutionContext,
    attr_name: &NameBuf,
    instances: &AttributeInstances<Compiled>,
    declarations: &[AttributeDeclaration<Compiled>],
) -> Result<Option<ResolvedAttribute>> {
    let mut contents = Vec::with_capacity(declarations.len());
    for (index, declaration) in declarations.iter().enumerate() {
        let content = match DeclaredValue::of_declaration(declaration) {
            Some(declared) if ctx.instances.selects(index) => {
                let read = read_declared(ctx, attr_name, declared)?;
                convert_declared::<AttributeContent>(ctx, attr_name, read)
            }
            Some(_) | None => None,
        };
        contents.push(content);
    }

    record_metadata(ctx, attr_name, MetadataSite::TopLevel(instances))?;

    if contents.iter().all(Option::is_none) {
        return Ok(None);
    }

    Ok(Some(ResolvedAttribute::per_declaration(contents)))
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

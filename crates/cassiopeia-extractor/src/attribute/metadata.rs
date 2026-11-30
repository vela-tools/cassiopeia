use crate::attribute::{
    earlier_instance::EarlierInstance,
    qualifier_resolution::resolve_qualifiers,
    resolution_context::ResolutionContext,
    resolution_error::Result,
    resolver::resolve_content,
};
use cassiopeia_ir::{
    attribute_metadata::AttributeMetadata,
    instance_index::InstanceIndex,
    metadata::MetadataStorage,
    path_step::PathStep,
    relationship_path::RelationshipPath,
    sub_attribute::{SubAttribute, SubAttributeInstances, SubAttributes},
};
use cassiopeia_mapping::{
    declaration_trail::{DeclarationTrail, Nesting},
    document::{
        attribute_declaration::{AttributeDeclaration, SubAttributes as DeclaredSubAttributes},
        attribute_instances::AttributeInstances,
        relationship_objects::RelationshipObjects,
        template_form::Compiled,
    },
    instance_key::InstanceKey,
};
use cassiopeia_ngsi_ld::{
    entity::{name::NameBuf, ngsi_ld_uri::NgsiLdUri},
    value::types::Value,
};
use compact_str::CompactString;
use smallvec::SmallVec;
use vec1::Vec1;

/// Extracts an attribute's qualifiers and sub-attributes into metadata storage.
pub(crate) struct MetadataExtractor;

impl MetadataExtractor {
    /// Extracts metadata for one top-level attribute, choosing shared or per-instance storage by
    /// its shape.
    ///
    /// A multi-instance attribute carries one metadata entry per `datasetId`-tagged instance (ETSI GS
    /// CIM 009 v1.9.1 clause 4.5.5); every other attribute, a `ListRelationship` included, shares one
    /// metadata entry across the attribute: its sub-attributes qualify the attribute as a whole
    /// (clause 4.5.2.2). Its qualifiers and sub-attributes resolve beneath it, so a loss among them
    /// is named by its path.
    pub(crate) fn extract(ctx: &ResolutionContext, attr_name: &NameBuf, instances: &AttributeInstances<Compiled>) -> Result<Option<MetadataStorage>> {
        let owner = DeclarationTrail::below(attr_name, Nesting::SubAttribute, ctx.owners);
        match instances {
            AttributeInstances::Single(declaration) => {
                let metadata = Self::metadata_of(ctx, &owner, &Self::base_path(ctx, attr_name, None, declaration), declaration, &[])?;
                Ok((!metadata.is_empty()).then(|| MetadataStorage::shared(metadata)))
            }
            AttributeInstances::Multiple(declarations) => Self::extract_instances(ctx, &owner, attr_name, declarations.as_slice()).map(Some),
        }
    }

    /// The path to the top-level `declaration` of an attribute, or of its `instance`, used as the
    /// base for looking up its nested relationships. Empty when the entity has no nested
    /// relationships, so the common case allocates nothing.
    ///
    /// The relationships nested beneath a declaration keyed by the `datasetId` each record renders
    /// were minted under the dataset their record named, so the record this context resolves names
    /// the dataset they are looked up under, and an instance takes the objects of the records naming
    /// its own dataset alone (ETSI GS CIM 009 v1.9.1 clause 4.5.5). An instance whose `datasetId`
    /// names no dataset is dropped, and nothing was minted beneath it.
    fn base_path(ctx: &ResolutionContext, attr_name: &NameBuf, instance: Option<InstanceIndex>, declaration: &AttributeDeclaration<Compiled>) -> Vec<PathStep> {
        if ctx.relationships.nested().is_none() {
            return Vec::new();
        }
        let step = Self::step(attr_name, instance);
        let step = match InstanceKey::named_by(declaration, ctx.resolver, ctx.input) {
            Some(InstanceKey::Instance(dataset)) => step.in_dataset(dataset),
            Some(InstanceKey::Unwritable) | None => step,
        };
        vec![step]
    }

    /// The step into the attribute `name`, or into its `instance` when it has several.
    fn step(name: &NameBuf, instance: Option<InstanceIndex>) -> PathStep {
        // The step owns its name, which is only borrowed from the mapping's declaration.
        match instance {
            None => PathStep::new(name.clone()),
            Some(index) => PathStep::of_instance(name.clone(), index),
        }
    }

    /// Resolves per-instance metadata for a multi-instance attribute.
    ///
    /// Each instance declares its own qualifiers and sub-attributes, notably its `datasetId`. Entry
    /// `i` of the result belongs to declared instance `i`, whatever that instance resolves to: a
    /// Property-family instance's value sits at the same index in its value array, and a
    /// relationship instance's objects were minted under the same
    /// [`InstanceIndex`](cassiopeia_ir::instance_index::InstanceIndex), so an instance that resolved
    /// to nothing cannot move another onto the wrong metadata (ETSI GS CIM 009 v1.9.1 clause 4.5.5).
    /// An instance the context does not select is not read and holds no metadata. A qualifier or
    /// sub-attribute an instance declares exactly as an earlier one did takes what that one
    /// resolved to (see [`EarlierInstance`]).
    fn extract_instances(
        ctx: &ResolutionContext,
        owner: &DeclarationTrail<'_>,
        attr_name: &NameBuf,
        declarations: &[AttributeDeclaration<Compiled>],
    ) -> Result<MetadataStorage> {
        let mut per_item: Vec<AttributeMetadata> = Vec::with_capacity(declarations.len());
        for (index, declaration) in declarations.iter().enumerate() {
            let metadata = if ctx.instances.selects(index) {
                let earlier: SmallVec<[EarlierInstance<'_>; 4]> = declarations
                    .iter()
                    .zip(&per_item)
                    .enumerate()
                    .filter(|(earlier, _)| ctx.instances.selects(*earlier))
                    .map(|(_, (declaration, metadata))| EarlierInstance { declaration, metadata })
                    .collect();
                Self::metadata_of(
                    ctx,
                    owner,
                    &Self::base_path(ctx, attr_name, Some(InstanceIndex::from(index)), declaration),
                    declaration,
                    &earlier,
                )?
            } else {
                AttributeMetadata::default()
            };
            per_item.push(metadata);
        }
        Ok(MetadataStorage::per_item(per_item))
    }

    /// Resolves what `declaration`, resolved in `ctx` and named by `owner`, is qualified by: its
    /// qualifiers, then its sub-attributes, each beneath it, so a loss among them is named by its
    /// path.
    ///
    /// `path` is the path to the declaration, used only to key nested relationships; it is empty
    /// when the entity has no nested relationships. `earlier` holds the instances of the same
    /// attribute already resolved, when the declaration is one of its instances.
    fn metadata_of(
        ctx: &ResolutionContext,
        owner: &DeclarationTrail<'_>,
        path: &[PathStep],
        declaration: &AttributeDeclaration<Compiled>,
        earlier: &[EarlierInstance<'_>],
    ) -> Result<AttributeMetadata> {
        let qualifiers = resolve_qualifiers(ctx, owner, declaration, earlier)?;
        let sub_attributes = Self::resolve_sub_attributes(&ctx.beneath(owner), path, declaration.sub_attributes(), earlier)?;
        Ok(AttributeMetadata::new(qualifiers, sub_attributes))
    }

    /// Resolves a set of sub-attribute declarations against the record, dropping any that resolve
    /// to nothing.
    ///
    /// `path` grows only when nested relationships exist, so the common metadata path allocates
    /// nothing extra.
    ///
    /// Each sub-attribute keeps the NGSI-LD kind it declared and, recursively, its own qualifiers
    /// and sub-attributes, so a nested Property subclass survives to arbitrary depth (ETSI GS CIM
    /// 009 v1.9.1 clause 4.5.2.2). Its value is resolved through its own declaration, so a
    /// `GeoProperty` sub-attribute is converted under its own `geometry` policy, with a refusal
    /// recorded in the same sink as a top-level one, and is stored exactly as resolved. A nested
    /// Relationship or `ListRelationship` reads its pre-minted object(s) by path rather than being
    /// resolved as a value (clause 4.5.3); one absent from the entity's nested relationships is
    /// dropped, in lockstep with the expander's minting. A sub-attribute one of the `earlier`
    /// instances of the same attribute declares alike takes what it resolved to (see
    /// [`EarlierInstance`]).
    fn resolve_sub_attributes(
        ctx: &ResolutionContext,
        path: &[PathStep],
        declared: &DeclaredSubAttributes<Compiled>,
        earlier: &[EarlierInstance<'_>],
    ) -> Result<SubAttributes> {
        let mut sub_attributes = SubAttributes::default();
        for (name, sub) in declared {
            let alike = earlier.iter().find(|instance| instance.declaration.sub_attributes().get(name) == Some(sub));
            if let Some(instance) = alike {
                // Each instance owns its metadata, so what an identical declaration resolved is copied
                // into it rather than resolved again; one that resolved to nothing stays absent.
                if let Some(resolved) = instance.metadata.sub_attributes().get(name) {
                    // The map owns its key, which is only borrowed from the mapping's declaration.
                    sub_attributes.insert(name.clone(), resolved.clone());
                }
                continue;
            }
            let resolved = match sub {
                AttributeInstances::Single(declaration) => {
                    Self::resolve_sub_attribute(ctx, path, name, None, declaration)?.map(|sub| SubAttributeInstances::Single(Box::new(sub)))
                }
                AttributeInstances::Multiple(declarations) => {
                    let mut instances = Vec::with_capacity(declarations.len());
                    for (index, declaration) in declarations.iter().enumerate() {
                        instances.extend(Self::resolve_sub_attribute(ctx, path, name, Some(InstanceIndex::from(index)), declaration)?);
                    }
                    Vec1::try_from_vec(instances).ok().map(SubAttributeInstances::Multiple)
                }
            };
            if let Some(resolved) = resolved {
                // The map owns its key, which is only borrowed from the mapping's declaration.
                sub_attributes.insert(name.clone(), resolved);
            }
        }
        Ok(sub_attributes)
    }

    /// Resolves one sub-attribute declaration, or the `instance` of a multi-attribute declared as a
    /// sub-attribute, or `None` when it resolves to nothing.
    fn resolve_sub_attribute(
        ctx: &ResolutionContext,
        path: &[PathStep],
        name: &NameBuf,
        instance: Option<InstanceIndex>,
        sub: &AttributeDeclaration<Compiled>,
    ) -> Result<Option<SubAttribute>> {
        match sub {
            AttributeDeclaration::Relationship(_) | AttributeDeclaration::ListRelationship(_) if ctx.relationships.nested().is_some() => {
                Self::resolve_nested_relationship(ctx, path, name, instance, sub)
            }
            AttributeDeclaration::Property(_)
            | AttributeDeclaration::GeoProperty(_)
            | AttributeDeclaration::LanguageProperty(_)
            | AttributeDeclaration::VocabProperty(_)
            | AttributeDeclaration::ListProperty(_)
            | AttributeDeclaration::JsonProperty(_)
            | AttributeDeclaration::Relationship(_)
            | AttributeDeclaration::ListRelationship(_) => Self::resolve_valued(ctx, path, name, instance, sub),
        }
    }

    /// Resolves a sub-attribute that holds a value of its own, with its own metadata beneath it, or
    /// `None` when it resolves to nothing, which loses its metadata with it.
    fn resolve_valued(
        ctx: &ResolutionContext,
        path: &[PathStep],
        name: &NameBuf,
        instance: Option<InstanceIndex>,
        sub: &AttributeDeclaration<Compiled>,
    ) -> Result<Option<SubAttribute>> {
        let Some(content) = resolve_content(ctx, name, sub)? else {
            return Ok(None);
        };
        let owner = DeclarationTrail::below(name, Nesting::SubAttribute, ctx.owners);
        let child = ctx.child(ctx.input.record());
        // Grow the path only when nested relationships exist, so a deeper one under this Property
        // sub-attribute can still be keyed; otherwise recurse with an empty path.
        let metadata = if ctx.relationships.nested().is_some() {
            let mut deeper = path.to_vec();
            deeper.push(Self::step(name, instance));
            Self::metadata_of(&child, &owner, &deeper, sub, &[])?
        } else {
            Self::metadata_of(&child, &owner, &[], sub, &[])?
        };
        // The declaration is shared by every record, and each sub-attribute owns its copy of the
        // datatype it names.
        Ok(Some(
            SubAttribute::new(sub.kind(), content, metadata).with_value_type(sub.value_type().cloned()),
        ))
    }

    /// Builds a nested Relationship/`ListRelationship` sub-attribute from its pre-minted object(s).
    ///
    /// The object URNs were minted by the expander and travel on the entity keyed by the same
    /// [`RelationshipPath`] rebuilt here (ETSI GS CIM 009 v1.9.1 clause 4.5.2.2 with 4.5.3). A path
    /// absent from the entity's nested relationships (an optional foreign key missing from this
    /// record) yields `None`, dropping the sub-attribute exactly as the expander minted no object for
    /// it. The relationship's own qualifiers and sub-attributes resolve under its full path.
    fn resolve_nested_relationship(
        ctx: &ResolutionContext,
        path: &[PathStep],
        name: &NameBuf,
        instance: Option<InstanceIndex>,
        sub: &AttributeDeclaration<Compiled>,
    ) -> Result<Option<SubAttribute>> {
        let Some(nested_map) = ctx.relationships.nested() else {
            return Ok(None);
        };

        let steps = Vec1::from_vec_push(path.to_vec(), Self::step(name, instance));
        // The map owns its key, which is only borrowed from the mapping's declaration.
        let rel_path = RelationshipPath::from_steps(steps.clone());

        let Some(objects) = nested_map.get(&rel_path).filter(|objects| !objects.is_empty()) else {
            return Ok(None);
        };

        let (value, object_type) = match sub {
            AttributeDeclaration::Relationship(relationship) => {
                let Some(value) = relationship_value(relationship.object(), objects) else {
                    return Ok(None);
                };
                (value, relationship.object_type())
            }
            AttributeDeclaration::ListRelationship(relationship) => (
                Value::Array(objects.iter().map(|object| Value::String(CompactString::from(object.to_string()))).collect()),
                relationship.object_type(),
            ),
            AttributeDeclaration::Property(_)
            | AttributeDeclaration::GeoProperty(_)
            | AttributeDeclaration::LanguageProperty(_)
            | AttributeDeclaration::VocabProperty(_)
            | AttributeDeclaration::ListProperty(_)
            | AttributeDeclaration::JsonProperty(_) => return Ok(None),
        };

        let owner = DeclarationTrail::below(name, Nesting::SubAttribute, ctx.owners);
        let metadata = Self::metadata_of(&ctx.child(ctx.input.record()), &owner, &steps, sub, &[])?;

        // The sub-attribute owns the target type its declaration names for every record.
        Ok(Some(SubAttribute::new_relationship(sub.kind(), value, object_type.clone(), metadata)))
    }
}
/// The value of a nested `Relationship` whose records gave `objects`, in order: the first object,
/// for a relationship declared with one, as a top-level one keeps the object of its first record, and
/// every object, for one declared with several (ETSI GS CIM 009 v1.9.1 Table 5.2.6-1); none when
/// the records gave none.
fn relationship_value(declared: &RelationshipObjects<Compiled>, objects: &[NgsiLdUri]) -> Option<Value> {
    let text = |object: &NgsiLdUri| Value::String(CompactString::from(object.as_str()));
    match (declared, objects) {
        (RelationshipObjects::One(_) | RelationshipObjects::List(_), []) => None,
        (RelationshipObjects::One(_), [first, ..]) | (RelationshipObjects::List(_), [first]) => Some(text(first)),
        (RelationshipObjects::List(_), several) => Some(Value::Array(several.iter().map(text).collect())),
    }
}

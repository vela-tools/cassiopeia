use crate::{
    instance_rules::check_instances,
    key_class::{Directive, KeyClass, classify, value_member},
    reader::{ItemScope, Reader},
    template_text::{TemplateRole, template},
    typed_reader::read_typed,
};
use cassiopeia_mapping::{
    document::{attribute_declaration::AttributeDeclaration, attribute_instances::AttributeInstances, template_form::Written},
    error::Result,
    refusal::{declaration_path::DeclarationPath, json_shape::JsonShape, refusal_reason::RefusalReason, specification_table::SpecificationTable},
    template::TemplateSource,
};
use cassiopeia_ngsi_ld::entity::{attribute::NgsiLdAttributeKind, name::NameBuf};
use indexmap::IndexMap;
use serde_json::{Map, Value as JsonValue};
use vec1::Vec1;

/// What a declaration is: an attribute of the entity, or a sub-attribute of another declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeclarationRole {
    /// An attribute of the entity.
    Attribute,
    /// A sub-attribute, which a key of another declaration that is no member and no directive
    /// declares.
    SubAttribute,
}

/// The keys of one attribute declaration, sorted into the class each belongs to by the
/// declaration's type.
pub(crate) struct Partition {
    /// The attribute type, `Property` unless `type` names another.
    pub(crate) kind: NgsiLdAttributeKind,
    /// The value member of the type.
    pub(crate) value: JsonValue,
    /// The other members of the type, by key.
    pub(crate) members: Map<String, JsonValue>,
    /// The `as` directive.
    pub(crate) reading: Option<JsonValue>,
    /// The `geometry` directive.
    pub(crate) geometry: Option<JsonValue>,
    /// The `each` directive, read.
    pub(crate) each: Option<TemplateSource>,
    /// The sub-attributes, read.
    pub(crate) sub_attributes: IndexMap<NameBuf, AttributeInstances<Written>>,
}

/// Reads the declaration at `path`, or the instances of a multi-attribute when it is an array of
/// declarations (ETSI GS CIM 009 v1.9.1 clause 4.5.5), at any level.
///
/// # Errors
/// Returns [`MappingError::Refused`](cassiopeia_mapping::error::MappingError::Refused) naming the
/// declaration that cannot load.
pub(crate) fn read_instances(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue, role: DeclarationRole) -> Result<AttributeInstances<Written>> {
    let JsonValue::Array(items) = value else {
        return Ok(AttributeInstances::Single(Box::new(read_declaration(reader, path, value, role)?)));
    };
    let declarations = items
        .into_iter()
        .enumerate()
        .map(|(index, item)| read_declaration(reader, &path.element(index), item, role))
        .collect::<Result<Vec<AttributeDeclaration<Written>>>>()?;
    let declarations = Vec1::try_from_vec(declarations).map_err(|_| reader.refuse(path, RefusalReason::EmptyInstances))?;
    check_instances(reader, path, declarations.as_slice())?;
    Ok(AttributeInstances::Multiple(declarations))
}

/// Reads one declaration at `path`: its type, then every key as the member, directive or
/// sub-attribute that type makes it. Every template of a declaration with `each` but the `each`
/// itself, its sub-attributes' included, reads the item of that `each`.
fn read_declaration(reader: &Reader<'_>, path: &DeclarationPath, value: JsonValue, role: DeclarationRole) -> Result<AttributeDeclaration<Written>> {
    let object = match (value, role) {
        (JsonValue::Object(object), _) => object,
        (other, DeclarationRole::SubAttribute) => {
            return Err(reader.refuse(
                path,
                RefusalReason::SubAttributeShape {
                    found: JsonShape::from(&other),
                },
            ));
        }
        (other, DeclarationRole::Attribute) => {
            return Err(reader.refuse(
                path,
                RefusalReason::NotAnObject {
                    found: JsonShape::from(&other),
                },
            ));
        }
    };
    let partition = partition(reader, path, object)?;
    read_typed(&item_reader(reader, partition.each.as_ref()), path, partition)
}

/// The reader of the templates of a declaration whose `each` is `each`: one that reads `item` as the
/// item of that `each` when there is one, and `reader` otherwise.
const fn item_reader<'a>(reader: &Reader<'a>, each: Option<&TemplateSource>) -> Reader<'a> {
    match each {
        Some(_) => reader.with_items(ItemScope::Bound),
        None => *reader,
    }
}

/// The `each` of the declaration at `path`: one template, which gives the declaration's items, so it
/// reads `item` only as the item of the entity, or of a declaration holding this one.
fn read_each(reader: &Reader<'_>, path: &DeclarationPath, each: JsonValue) -> Result<TemplateSource> {
    match each {
        JsonValue::String(text) => template(reader, &path.key("each"), text, TemplateRole::AttributeEach),
        other @ (JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) | JsonValue::Array(_) | JsonValue::Object(_)) => Err(reader.refuse(
            path,
            RefusalReason::EachShape {
                found: JsonShape::from(&other),
            },
        )),
    }
}

/// Sorts the keys of the declaration at `path` by the class its type makes each.
///
/// Every key of the declaration is judged before any sub-attribute is read, and so is the value
/// member it lacks, so a misspelled directive, such as `geomtry: { convert: "largest" }`, is refused
/// as the declaration without a value member it is, not for a key inside it.
fn partition(reader: &Reader<'_>, path: &DeclarationPath, mut object: Map<String, JsonValue>) -> Result<Partition> {
    let kind = match object.shift_remove("type") {
        None => NgsiLdAttributeKind::Property,
        Some(written) => attribute_kind(reader, &path.key("type"), written)?,
    };
    let mut value_member_value = None;
    let mut members = Map::new();
    let mut reading = None;
    let mut geometry = None;
    let mut each = None;
    let mut declared_sub_attributes = Vec::new();
    for (key, value) in object {
        let key_path = path.key(&key);
        match classify(kind, &key) {
            // `type` was taken out of the declaration before its keys were sorted.
            KeyClass::Type => {}
            KeyClass::ValueMember => value_member_value = Some(value),
            KeyClass::Member => {
                members.insert(key, value);
            }
            KeyClass::Directive(Directive::As) | KeyClass::UnadmittedDirective(Directive::As) => reading = Some(value),
            KeyClass::Directive(Directive::Geometry) => geometry = Some(value),
            KeyClass::Directive(Directive::Each) => each = Some(value),
            KeyClass::UnadmittedDirective(Directive::Geometry | Directive::Each) => return Err(reader.refuse(&key_path, RefusalReason::AttributeDirectiveName)),
            KeyClass::MemberOfAnotherType => {
                return Err(reader.refuse(
                    &key_path,
                    RefusalReason::NotAMember {
                        member: key.into_boxed_str(),
                        kind,
                        table: SpecificationTable::from(kind),
                    },
                ));
            }
            KeyClass::SystemGenerated => return Err(reader.refuse(&key_path, RefusalReason::SystemGenerated)),
            KeyClass::OutputOnly => return Err(reader.refuse(&key_path, RefusalReason::OutputOnly)),
            KeyClass::Proof => return Err(reader.refuse(&key_path, RefusalReason::Proof)),
            KeyClass::Reserved(reason) => return Err(reader.refuse(&key_path, RefusalReason::ReservedName { reason })),
            KeyClass::SubAttribute => {
                let name = NameBuf::new(key.as_str()).map_err(|source| reader.refuse(&key_path, RefusalReason::InvalidName(source)))?;
                declared_sub_attributes.push((name, key_path, value));
            }
        }
    }
    let value = value_member_value.ok_or_else(|| {
        reader.refuse(
            path,
            RefusalReason::MissingValueMember {
                kind,
                member: value_member(kind),
                table: SpecificationTable::from(kind),
            },
        )
    })?;
    let each = each.map(|each| read_each(reader, path, each)).transpose()?;
    let sub_reader = item_reader(reader, each.as_ref());
    let sub_attributes = declared_sub_attributes
        .into_iter()
        .map(|(name, key_path, value)| Ok((name, read_instances(&sub_reader, &key_path, value, DeclarationRole::SubAttribute)?)))
        .collect::<Result<IndexMap<NameBuf, AttributeInstances<Written>>>>()?;
    Ok(Partition {
        kind,
        value,
        members,
        reading,
        geometry,
        each,
        sub_attributes,
    })
}

/// The attribute type `type` names at `path` (ETSI GS CIM 009 v1.9.1 clause 4.5).
fn attribute_kind(reader: &Reader<'_>, path: &DeclarationPath, written: JsonValue) -> Result<NgsiLdAttributeKind> {
    let text = reader.text(path, written)?;
    serde_json::from_value(JsonValue::String(text.clone())).map_err(|_| {
        reader.refuse(
            path,
            RefusalReason::UnknownAttributeType {
                written: text.into_boxed_str(),
            },
        )
    })
}

impl Partition {
    /// Takes the member `key` out of the declaration.
    pub(crate) fn take(&mut self, key: &str) -> Option<JsonValue> {
        self.members.shift_remove(key)
    }
}

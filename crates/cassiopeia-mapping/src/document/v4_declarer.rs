use crate::document::{entity_label::EntityLabel, template_form::TemplateForm};
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use derive_where::derive_where;
use getset::Getters;

/// The entity template whose relationship declared this one as its mapping format v4
/// `syntheticEntity`, and what that relationship decides about it.
///
/// A v4 synthetic entity is produced beside the entity that declares it, and behaves as v4 makes
/// it: it is produced only when the gate renders, a failure of its own is attributed to the
/// declaring relationship while the declaring entity is produced and is a failure of its own
/// otherwise, its records are never ranked, and records that merge into it are never reported.
///
/// Exists for mapping format v4 only, and is removed with it.
#[derive_where(Debug, Clone, PartialEq)]
#[derive(Getters)]
#[getset(get = "pub")]
pub struct V4Declarer<F: TemplateForm> {
    /// The entity template holding the declaring relationship.
    entity: EntityLabel,
    /// The declaring relationship, a top-level attribute of that entity template.
    relationship: NameBuf,
    /// The relationship's own object, when it declares one: unless it renders for a record, the
    /// record produces no entity of this template.
    gate: Option<F::Uri>,
}

impl<F: TemplateForm> V4Declarer<F> {
    /// The relationship `relationship` of the entity template `entity`, gating on `gate`.
    #[must_use]
    pub const fn new(entity: EntityLabel, relationship: NameBuf, gate: Option<F::Uri>) -> V4Declarer<F> {
        V4Declarer { entity, relationship, gate }
    }
}

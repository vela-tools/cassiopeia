use crate::loss_tally::LossTally;
use cassiopeia_json_lines::line_number::LineNumber;
use cassiopeia_ngsi_v2::{attribute_name::AttributeName, entity::entity_id::EntityId, location_type::LocationType};
use derive_more::Display;

/// How many losses of each kind are kept to name: a report names the first and counts the rest.
const NAMED_FIRST: usize = 1;

/// What reading an NGSI-v2 snapshot lost, for the run report: of each kind of loss, the first named,
/// and every one counted.
#[derive(Debug, PartialEq, Eq)]
pub struct NgsiV2Losses {
    /// The entity lines and members the records could not hold.
    misshapen_entities: LossTally<MisshapenEntity>,
    /// The attributes of a location type whose value gives no geometry, so they have no `geometry`.
    unreadable_locations: LossTally<UnreadableLocation>,
}

/// An entity line, or a member of an entity, that a record cannot hold and the ingestor left out.
#[derive(Debug, Clone, PartialEq, Eq, Display)]
pub enum MisshapenEntity {
    /// An entity whose `id` or `type` is missing or no text, which gave no record.
    #[display("the entity on line {line} lacks an `id` or a `type` that is text, so it gives no record")]
    Unidentified {
        /// The entity's line.
        line: LineNumber,
    },
    /// A member of an entity that is no object or has no text `type`, which was left out of the
    /// record's `attributes`.
    #[display("the member `{member}` of the entity on line {line} is no object with a text `type`, so it is no attribute")]
    NoAttribute {
        /// The entity's line.
        line: LineNumber,
        /// The member's name, as served.
        member: AttributeName,
    },
}

/// An attribute of a location type whose value gives no geometry, which the record holds without
/// `geometry`.
#[derive(Debug, Clone, PartialEq, Eq, Display)]
#[display("the attribute `{attribute}` (`{kind}`) of the entity `{entity}` on line {line}")]
pub struct UnreadableLocation {
    /// The entity's line.
    pub line: LineNumber,
    /// The entity's id.
    pub entity: EntityId,
    /// The attribute's name, as served.
    pub attribute: AttributeName,
    /// The attribute's type.
    pub kind: LocationType,
}

// Not derivable: each tally is built with how many of its losses a report names.
impl Default for NgsiV2Losses {
    /// Nothing lost yet.
    fn default() -> NgsiV2Losses {
        NgsiV2Losses {
            misshapen_entities: LossTally::new(NAMED_FIRST),
            unreadable_locations: LossTally::new(NAMED_FIRST),
        }
    }
}

impl NgsiV2Losses {
    /// The entity lines and members the records could not hold.
    #[must_use]
    pub const fn misshapen_entities(&self) -> &LossTally<MisshapenEntity> {
        &self.misshapen_entities
    }

    /// The attributes of a location type whose value gives no geometry.
    #[must_use]
    pub const fn unreadable_locations(&self) -> &LossTally<UnreadableLocation> {
        &self.unreadable_locations
    }

    /// Counts one more entity line or member left out, naming it when it is the first.
    pub fn misshapen_entity(&mut self, loss: MisshapenEntity) {
        self.misshapen_entities.record(loss);
    }

    /// Counts one more attribute of a location type whose value gives no geometry, naming it when it
    /// is the first.
    pub fn unreadable_location(&mut self, loss: UnreadableLocation) {
        self.unreadable_locations.record(loss);
    }
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::ingest_losses::{MisshapenEntity, NgsiV2Losses, UnreadableLocation};
    use cassiopeia_json_lines::line_number::LineNumber;
    use cassiopeia_ngsi_v2::{attribute_name::AttributeName, entity::entity_id::EntityId, location_type::LocationType};
    use pretty_assertions::assert_eq;

    /// The attribute `location`, of `kind`, of the entity `entity` on `line`, that gave no geometry.
    fn unreadable(line: LineNumber, entity: &str, kind: LocationType) -> UnreadableLocation {
        UnreadableLocation {
            line,
            entity: EntityId::from(entity.to_owned()),
            attribute: AttributeName::from("location".to_owned()),
            kind,
        }
    }

    #[test]
    fn nothing_lost_names_and_counts_nothing() {
        let losses = NgsiV2Losses::default();

        assert_eq!(losses.misshapen_entities().total(), 0);
        assert_eq!(losses.unreadable_locations().named(), []);
        assert_eq!(losses.unreadable_locations().total(), 0);
    }

    #[test]
    fn a_loss_names_its_line_and_what_was_left_out() {
        let line = LineNumber::FIRST.next();

        assert_eq!(
            MisshapenEntity::Unidentified { line }.to_string(),
            "the entity on line 2 lacks an `id` or a `type` that is text, so it gives no record"
        );
        assert_eq!(
            MisshapenEntity::NoAttribute {
                line,
                member: AttributeName::from("x".to_owned())
            }
            .to_string(),
            "the member `x` of the entity on line 2 is no object with a text `type`, so it is no attribute"
        );
    }

    #[test]
    fn an_unreadable_location_names_its_attribute_its_type_its_entity_and_its_line() {
        let line = LineNumber::FIRST.next();

        assert_eq!(
            unreadable(line, "Zone-11", LocationType::GeoPoint).to_string(),
            "the attribute `location` (`geo:point`) of the entity `Zone-11` on line 2"
        );
    }

    #[test]
    fn the_first_loss_of_each_kind_is_named_and_every_one_counted() {
        let mut losses = NgsiV2Losses::default();
        let line = LineNumber::FIRST.next();

        losses.misshapen_entity(MisshapenEntity::Unidentified { line });
        losses.misshapen_entity(MisshapenEntity::Unidentified { line: line.next() });
        losses.unreadable_location(unreadable(line, "Zone-11", LocationType::GeoPoint));
        losses.unreadable_location(unreadable(line.next(), "Zone-12", LocationType::GeoJson));
        losses.unreadable_location(unreadable(line.next().next(), "Zone-13", LocationType::GeoBox));

        assert_eq!(losses.misshapen_entities().named(), [MisshapenEntity::Unidentified { line }]);
        assert_eq!(losses.misshapen_entities().total(), 2);
        assert_eq!(losses.misshapen_entities().unnamed(), 1);
        assert_eq!(losses.unreadable_locations().named(), [unreadable(line, "Zone-11", LocationType::GeoPoint)]);
        assert_eq!(losses.unreadable_locations().total(), 3);
        assert_eq!(losses.unreadable_locations().unnamed(), 2);
    }
}

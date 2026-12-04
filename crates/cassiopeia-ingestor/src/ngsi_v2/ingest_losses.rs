use crate::loss_tally::LossTally;
use cassiopeia_json_lines::line_number::LineNumber;
use cassiopeia_ngsi_v2::attribute_name::AttributeName;
use derive_more::{Deref, Display};

/// How many misshapen entities and members are kept to name: a report names the first and counts
/// the rest.
const NAMED_MISSHAPEN: usize = 1;

/// The entity lines and members of one snapshot that its records could not hold, for the run report:
/// the first named, and every one counted.
#[derive(Debug, PartialEq, Eq, Deref)]
pub struct MisshapenEntities(LossTally<MisshapenEntity>);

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

// Not derivable: the tally is built with how many of its losses a report names.
impl Default for MisshapenEntities {
    /// Nothing left out yet.
    fn default() -> MisshapenEntities {
        MisshapenEntities(LossTally::new(NAMED_MISSHAPEN))
    }
}

impl MisshapenEntities {
    /// Counts one more entity line or member left out, naming it when it is the first.
    pub fn record(&mut self, loss: MisshapenEntity) {
        self.0.record(loss);
    }
}

#[cfg(test)]
mod tests {
    use crate::ngsi_v2::ingest_losses::{MisshapenEntities, MisshapenEntity};
    use cassiopeia_json_lines::line_number::LineNumber;
    use cassiopeia_ngsi_v2::attribute_name::AttributeName;
    use pretty_assertions::assert_eq;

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
    fn the_first_loss_is_named_and_every_one_counted() {
        let mut misshapen = MisshapenEntities::default();
        let line = LineNumber::FIRST.next();

        misshapen.record(MisshapenEntity::Unidentified { line });
        misshapen.record(MisshapenEntity::Unidentified { line: line.next() });

        assert_eq!(misshapen.named(), [MisshapenEntity::Unidentified { line }]);
        assert_eq!(misshapen.total(), 2);
        assert_eq!(misshapen.unnamed(), 1);
    }
}

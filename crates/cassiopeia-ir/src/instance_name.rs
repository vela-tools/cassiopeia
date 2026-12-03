use cassiopeia_mapping::template::item_position::ItemPosition;
use cassiopeia_ngsi_ld::entity::name::NameBuf;
use getset::{CopyGetters, Getters};
use std::fmt::{Display, Formatter, Result as FmtResult};

/// What of a top-level attribute a template failure cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InstancePart {
    /// The whole attribute.
    Whole,
    /// The instance the item at this position of a declaration's `each` gave.
    Item(ItemPosition),
    /// Every instance a declaration's `each` would give, which failed to render.
    EachItems,
}

/// A top-level attribute, or what of it a template failure cost, as a diagnostic names it: `count`,
/// or `count[2]` for the instance the second item of an `each` gave, counted from 1 as the item of
/// an entity template's `each` is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Getters, CopyGetters)]
pub struct InstanceName {
    /// The top-level attribute.
    #[getset(get = "pub")]
    attribute: NameBuf,
    /// What of it was cost.
    #[getset(get_copy = "pub")]
    part: InstancePart,
}

impl InstanceName {
    /// The top-level attribute `attribute` as a whole.
    #[must_use]
    pub const fn whole(attribute: NameBuf) -> InstanceName {
        InstanceName {
            attribute,
            part: InstancePart::Whole,
        }
    }

    /// The instance of the top-level attribute `attribute` the item at `item` gave.
    #[must_use]
    pub const fn of_item(attribute: NameBuf, item: ItemPosition) -> InstanceName {
        InstanceName {
            attribute,
            part: InstancePart::Item(item),
        }
    }

    /// The instances the `each` of a declaration of the top-level attribute `attribute` gives.
    #[must_use]
    pub const fn of_each(attribute: NameBuf) -> InstanceName {
        InstanceName {
            attribute,
            part: InstancePart::EachItems,
        }
    }

    /// The top-level attribute, given up by the name.
    #[must_use]
    pub fn into_attribute(self) -> NameBuf {
        self.attribute
    }
}

// Manual because the item's position is written in brackets only for an item's instance, which no
// derive format string expresses.
impl Display for InstanceName {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        match self.part {
            InstancePart::Item(item) => write!(formatter, "{}[{item}]", self.attribute),
            InstancePart::Whole | InstancePart::EachItems => write!(formatter, "{}", self.attribute),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::instance_name::{InstanceName, InstancePart};
    use cassiopeia_mapping::template::item_position::ItemPosition;
    use cassiopeia_ngsi_ld::entity::name::NameBuf;
    use pretty_assertions::assert_eq;

    #[test]
    fn an_attribute_and_its_each_are_named_alone_and_an_item_s_instance_with_its_position() {
        let count = NameBuf::new("count").unwrap();

        assert_eq!(InstanceName::whole(count.clone()).to_string(), "count");
        assert_eq!(InstanceName::of_each(count.clone()).to_string(), "count");
        assert_eq!(InstanceName::of_item(count, ItemPosition::of_index(1)).to_string(), "count[2]");
    }

    #[test]
    fn a_name_keeps_what_was_cost_of_which_attribute() {
        let count = NameBuf::new("count").unwrap();
        let item = InstanceName::of_item(count.clone(), ItemPosition::of_index(0));

        assert_eq!(item.part(), InstancePart::Item(ItemPosition::of_index(0)));
        assert_eq!(item.attribute(), &count);
        assert_eq!(InstanceName::of_each(count.clone()).part(), InstancePart::EachItems);
        assert_ne!(InstanceName::of_each(count.clone()), InstanceName::whole(count.clone()));
        assert_eq!(item.into_attribute(), count);
    }
}

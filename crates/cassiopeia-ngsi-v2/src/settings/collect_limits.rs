use crate::settings::entity_limit::EntityLimit;
use cassiopeia_paged_read::page_limit::PageLimit;
use getset::CopyGetters;
use serde::{Deserialize, Serialize};

/// How far one cycle of a read of a broker goes: the most pages it reads and the most entities it
/// collects. The read stops at the first of the two it reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, CopyGetters)]
#[serde(deny_unknown_fields)]
#[getset(get_copy = "pub")]
pub struct CollectLimits {
    /// The most pages one read reads.
    #[serde(default)]
    pages: PageLimit,
    /// The most entities one cycle collects.
    #[serde(default)]
    entities: EntityLimit,
}

#[cfg(test)]
mod tests {
    use crate::settings::collect_limits::CollectLimits;
    use pretty_assertions::assert_eq;

    #[test]
    fn limits_default_to_a_thousand_pages_and_half_a_million_entities() {
        let limits = CollectLimits::default();

        assert_eq!(limits.pages().get(), 1000);
        assert_eq!(limits.entities().get(), 500_000);
    }

    #[test]
    fn a_stated_limit_keeps_the_other_at_its_default() {
        let pages: CollectLimits = serde_json::from_str(r#"{"pages": 10}"#).unwrap();
        let entities: CollectLimits = serde_json::from_str(r#"{"entities": 1000}"#).unwrap();

        assert_eq!((pages.pages().get(), pages.entities().get()), (10, 500_000));
        assert_eq!((entities.pages().get(), entities.entities().get()), (1000, 1000));
    }

    #[test]
    fn an_unknown_limit_is_refused() {
        for json in [r#"{"observations": 10}"#, r#"{"requests": 10}"#] {
            assert!(serde_json::from_str::<CollectLimits>(json).is_err(), "{json}");
        }
    }
}

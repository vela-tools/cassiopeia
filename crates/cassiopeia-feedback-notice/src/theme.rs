//! What a feedback message asks about.

use strum::EnumIter;

/// What a feedback message asks about.
///
/// The catalogue interleaves the themes, so two notices in a row never ask about the same kind of
/// thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, EnumIter)]
pub enum Theme {
    /// What people build with Cassiopeia, and where its output goes.
    UseCase,
    /// What Cassiopeia should do next.
    NextFeatures,
    /// Where Cassiopeia was confusing, slow, or in the way.
    RoughEdges,
    /// Running Cassiopeia inside an organisation.
    Production,
    /// The project speaking for itself: how replies are read and what they change.
    ShapingProject,
}

#[cfg(test)]
mod tests {
    use crate::theme::Theme;
    use pretty_assertions::assert_eq;
    use strum::IntoEnumIterator;

    #[test]
    fn there_are_five_themes() {
        assert_eq!(
            Theme::iter().collect::<Vec<_>>(),
            vec![Theme::UseCase, Theme::NextFeatures, Theme::RoughEdges, Theme::Production, Theme::ShapingProject]
        );
    }
}

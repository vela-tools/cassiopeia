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

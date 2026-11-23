use cassiopeia_mapping::template::failure_kind::FailureKind;

/// A declaration that lost what it names to a failing template, and how the template failed: the
/// key one record of an [`UnresolvedTemplates`](crate::unresolved_templates::UnresolvedTemplates)
/// sink is filed under.
///
/// A template can fail in more than one way across a batch, and each way is counted under its own
/// code, so each is a record of its own, with its own first failure as the example.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct UnresolvedDeclaration<K> {
    /// What names the declaration in the stage that met the loss.
    pub declaration: K,
    /// How its template failed.
    pub failure: FailureKind,
}

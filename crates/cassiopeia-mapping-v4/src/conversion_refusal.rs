use cassiopeia_mapping::transformation::Transformation;

/// Why a mapping format v4 declaration's type, shape, and transformation resolve to no conversion.
///
/// Exists for mapping format v4 only, and is removed with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversionRefusal {
    /// The declared transformation can never produce the value the declaration's type holds from
    /// what its shape reads.
    Transformation(Transformation),
    /// The declaration's type can never be built from what its shape reads, whatever the
    /// transformation: a `VocabProperty` or a relationship assembled from nested `mappings`, or any
    /// type but a `LanguageProperty` holding a `languageMap`.
    Shape,
}

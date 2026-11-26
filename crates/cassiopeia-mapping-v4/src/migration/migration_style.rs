/// How a v4 mapping is migrated to mapping format v5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MigrationStyle {
    /// Every construct converted to the v5 form that writes exactly what v4 writes, however wordy.
    Exact,
    /// Every idiomatic alternative the migration finds applied in place of the exact form, each
    /// listed with the difference in output it causes.
    Idiomatic,
}

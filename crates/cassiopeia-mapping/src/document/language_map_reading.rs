/// How a `LanguageProperty` reads the text of its `languageMap` (ETSI GS CIM 009 v1.9.1 Table
/// 5.2.32-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LanguageMapReading {
    /// Every entry is a string or an array of strings, keyed by a language tag or by `@none`; an
    /// entry of any other shape is left out.
    Localized,
    /// Every entry is one string, keyed by a language tag; a declared entry reads any value as its
    /// text, and an entry of a map read whole that is no string, or is keyed `@none`, is left out.
    ///
    /// Exists for mapping format v4 only, and is removed with it.
    V4,
}

pub(crate) mod attribute_conversion;
pub(crate) mod geo_property;
pub(crate) mod json_property;
pub(crate) mod json_text;
pub(crate) mod language_property;
pub(crate) mod list_property;
pub(crate) mod part_merge;
pub(crate) mod property;
pub(crate) mod source_parts;
pub(crate) mod value_conversion;
pub(crate) mod value_reading;
pub(crate) mod vocab_property;

#[cfg(test)]
pub(crate) mod fixtures;
#[cfg(test)]
mod reading_filter_agreement;

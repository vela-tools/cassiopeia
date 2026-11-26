//! The readings of a lowered v4 document in mapping format v5: `as`, a time `valueType`, or nothing.

use crate::migration::{entity_migration::EntityMigration, migration_style::MigrationStyle};
use cassiopeia_mapping::{
    conversion::{list_conversion::ListConversion, property_conversion::PropertyConversion, value_reading::ValueReading},
    refusal::declaration_path::DeclarationPath,
};
use cassiopeia_mapping_v5::time_value_type::time_value_type;
use cassiopeia_ngsi_ld::{entity::value_type::ValueType, value::types::TemporalValueType};

/// Why `as: "string"` is written for a `Property` declaring no transformation.
const TEXT_CAUSE: &str = "v4 reads a Property declaring no `transformation` as text, which `as: \"string\"` keeps";

/// What leaving out `as: "string"` changes.
const TEXT_DIFFERENCE: &str = "a value that is no text, such as a JSON number, is written as it is instead of as its text";

/// Why a time read under a `valueType` naming no time is read as text.
const UNTIMED_CAUSE: &str = "v5 reads a time only under a `valueType` naming it, and the declared `valueType` names none, so the value is read as text";

/// Why a `ListProperty` reading a time gains its `valueType`.
const LIST_TIME_CAUSE: &str = "v5 reads each item as a time only under a time `valueType`, which the list writes, where v4 wrote none";

/// Why a time `valueType` beside a reading of no time changes.
const UNREAD_TIME_CAUSE: &str =
    "the `valueType` names a time the declaration does not read, which v4 refuses when a run starts, while v5 reads the value as that time";

/// Why a time `valueType` on a type that holds no time is left out.
const UNHELD_TIME_CAUSE: &str = "the `valueType` names a time, which this attribute type holds no value of, so v5 refuses it and it is left out";

/// A reading of a value as text, which mapping format v5 writes as `as: "string"`.
const TEXT: ValueReading = ValueReading::Text;

impl EntityMigration<'_> {
    /// The reading and `valueType` a `Property` at `path` reading as `reading`, declaring
    /// `value_type`, converts to; `declared` says whether the v4 declaration names a
    /// `transformation`.
    ///
    /// Text a v4 declaration reads by default is written `as: "string"`, listed as rewritten, or
    /// left out when the migration is asked for idiomatic forms; a time is written as the time
    /// `valueType` it implies.
    pub(crate) fn property_reading(
        &mut self,
        path: &DeclarationPath,
        reading: PropertyConversion,
        declared: bool,
        value_type: Option<&ValueType>,
    ) -> (PropertyConversion, Option<ValueType>) {
        // The migrated document owns its value type, apart from the lowered one.
        let kept = value_type.cloned();
        match (reading, value_type.and_then(time_value_type)) {
            (PropertyConversion::One(ValueReading::Temporal(time)), _) => match self.timed(path, time, value_type) {
                Some(value_type) => (reading, Some(value_type)),
                None => (PropertyConversion::One(TEXT), kept),
            },
            (PropertyConversion::Array | PropertyConversion::One(_), Some(time)) => {
                self.log.changed(path, UNREAD_TIME_CAUSE.to_owned());
                (PropertyConversion::One(ValueReading::Temporal(time)), kept)
            }
            (PropertyConversion::One(ValueReading::Text), None) if !declared => match self.log.style() {
                MigrationStyle::Exact => {
                    self.log
                        .rewritten(path, TEXT_CAUSE.to_owned(), Some(format!("leave out `as`, where {TEXT_DIFFERENCE}")));
                    (reading, kept)
                }
                MigrationStyle::Idiomatic => {
                    self.log.applied(path, TEXT_DIFFERENCE.to_owned());
                    (PropertyConversion::One(ValueReading::AsRead), kept)
                }
            },
            (PropertyConversion::Array | PropertyConversion::One(_), None) => (reading, kept),
        }
    }

    /// The reading and `valueType` a `ListProperty` at `path` reading each item as `reading`,
    /// declaring `value_type`, converts to: a time is written as the time `valueType` it implies,
    /// which v4 wrote no member for unless it was declared.
    pub(crate) fn list_reading(
        &mut self,
        path: &DeclarationPath,
        reading: ListConversion,
        value_type: Option<&ValueType>,
    ) -> (ListConversion, Option<ValueType>) {
        // The migrated document owns its value type, apart from the lowered one.
        let kept = value_type.cloned();
        match (reading, value_type.and_then(time_value_type)) {
            (ListConversion::Each(ValueReading::Temporal(time)), _) => {
                if value_type.is_none() {
                    self.log.changed(path, LIST_TIME_CAUSE.to_owned());
                }
                match self.timed(path, time, value_type) {
                    Some(value_type) => (reading, Some(value_type)),
                    None => (ListConversion::Each(TEXT), kept),
                }
            }
            (ListConversion::AsRead | ListConversion::Each(_), Some(time)) => {
                self.log.changed(path, UNREAD_TIME_CAUSE.to_owned());
                (ListConversion::Each(ValueReading::Temporal(time)), kept)
            }
            (ListConversion::AsRead | ListConversion::Each(_), None) => (reading, kept),
        }
    }

    /// The `valueType` a declaration at `path` of a type that holds no time declares, which is left
    /// out, and listed as changed, when it names a time.
    pub(crate) fn held_value_type(&mut self, path: &DeclarationPath, value_type: Option<&ValueType>) -> Option<ValueType> {
        if value_type.and_then(time_value_type).is_some() {
            self.log.changed(path, UNHELD_TIME_CAUSE.to_owned());
            return None;
        }
        // The migrated document owns its value type, apart from the lowered one.
        value_type.cloned()
    }

    /// The `valueType` a declaration at `path` reading `time` writes: the declared one when it
    /// names that time, else `time`'s own, or `None` when the declared one names no time, which
    /// is listed as changed.
    fn timed(&mut self, path: &DeclarationPath, time: TemporalValueType, value_type: Option<&ValueType>) -> Option<ValueType> {
        match value_type {
            // The migrated document owns its value type, apart from the lowered one.
            Some(declared) if time_value_type(declared) == Some(time) => Some(declared.clone()),
            Some(_) => {
                self.log.changed(path, UNTIMED_CAUSE.to_owned());
                None
            }
            None => ValueType::new(time.to_string()).ok(),
        }
    }
}

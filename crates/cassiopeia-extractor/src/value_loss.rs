use cassiopeia_ngsi_ld::entity::attribute::language_key::LanguageKey;

/// What a value that is not what its declaration needs costs the declaration it is read for.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum ValueLoss {
    /// The attribute, sub-attribute or instance the value is read for, whole.
    Declaration,
    /// The one entry of a `languageMap` for this language, while the attribute is written with its
    /// other entries (ETSI GS CIM 009 v1.9.1 clause 4.5.18).
    LanguageEntry(LanguageKey),
    /// The instance whose `datasetId` the value is: its `datasetId` names no instance it can be
    /// written as, so the instance is dropped rather than made the default instance.
    DatasetId,
}

#[cfg(test)]
mod tests {
    use crate::value_loss::ValueLoss;
    use cassiopeia_ngsi_ld::entity::attribute::language_key::LanguageKey;

    #[test]
    fn the_losses_of_two_languages_are_told_apart() {
        let english = ValueLoss::LanguageEntry(LanguageKey::new("en").unwrap());

        assert_ne!(english, ValueLoss::LanguageEntry(LanguageKey::new("sl").unwrap()));
        assert_ne!(english, ValueLoss::Declaration);
        assert_ne!(ValueLoss::Declaration, ValueLoss::DatasetId);
    }
}

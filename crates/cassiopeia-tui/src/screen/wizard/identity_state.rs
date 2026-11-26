use cassiopeia_mapping::refusal::refusal_reason::RefusalReason;

/// The entity ID step's editing state: the `id` URI template the user is typing, and why the loader
/// refused the one last confirmed, until the user types again.
#[derive(Debug, Default)]
pub struct IdentityState {
    /// The `id` URI template being typed.
    pub entity_id_template: String,
    /// Why the loader refused the template last confirmed.
    pub refusal: Option<RefusalReason>,
}

impl IdentityState {
    /// The form prefilled with `template`, refusing nothing.
    #[must_use]
    pub const fn prefilled(template: String) -> IdentityState {
        IdentityState {
            entity_id_template: template,
            refusal: None,
        }
    }

    /// Types `character` at the end of the template, clearing any refusal.
    pub fn type_character(&mut self, character: char) {
        self.entity_id_template.push(character);
        self.refusal = None;
    }

    /// Removes the last character of the template, clearing any refusal.
    pub fn backspace(&mut self) {
        self.entity_id_template.pop();
        self.refusal = None;
    }
}

#[cfg(test)]
mod tests {
    use crate::screen::wizard::identity_state::IdentityState;
    use cassiopeia_mapping::refusal::refusal_reason::RefusalReason;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_new_identity_state_is_empty_and_refuses_nothing() {
        let state = IdentityState::default();

        assert_eq!(state.entity_id_template, "");
        assert!(state.refusal.is_none());
    }

    #[test]
    fn typing_or_deleting_a_character_clears_the_refusal() {
        let mut state = IdentityState::prefilled("urn:ngsi-ld:T:{{ id }}".to_owned());
        state.refusal = Some(RefusalReason::ItemOutsideEach);
        state.type_character('x');
        assert_eq!(state.entity_id_template, "urn:ngsi-ld:T:{{ id }}x");
        assert!(state.refusal.is_none());

        state.refusal = Some(RefusalReason::ItemOutsideEach);
        state.backspace();
        assert_eq!(state.entity_id_template, "urn:ngsi-ld:T:{{ id }}");
        assert!(state.refusal.is_none());
    }
}

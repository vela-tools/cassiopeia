use crate::screen::wizard::{
    attribute_editor::{AttributeEditorState, CycleDirection, SchemaLock},
    editor_field::EditorField,
    popup::{PopupAction, WizardPopup},
    state::WizardState,
    step::WizardStep,
};
use crossterm::event::{KeyCode, KeyEvent};
use inflections::case::{is_camel_case, to_camel_case};

/// Handles a keystroke in the attribute editor: field navigation, value cycling, and text entry.
pub fn on_attribute_editor_key(state: &mut WizardState, key: KeyEvent) {
    let editor = &mut state.attribute_editor;

    match key.code {
        KeyCode::Tab | KeyCode::Down => editor.focus = editor.next_field(CycleDirection::Next),
        KeyCode::BackTab | KeyCode::Up => editor.focus = editor.next_field(CycleDirection::Previous),
        KeyCode::Left => editor.cycle(CycleDirection::Previous),
        KeyCode::Right => editor.cycle(CycleDirection::Next),
        KeyCode::Char(character) => type_into_field(editor, character),
        KeyCode::Backspace => backspace_field(editor),
        KeyCode::Enter => confirm_editor(state),
        KeyCode::Esc => state.step = WizardStep::AttributeList,
        KeyCode::Home
        | KeyCode::End
        | KeyCode::PageUp
        | KeyCode::PageDown
        | KeyCode::Delete
        | KeyCode::Insert
        | KeyCode::F(_)
        | KeyCode::Null
        | KeyCode::CapsLock
        | KeyCode::ScrollLock
        | KeyCode::NumLock
        | KeyCode::PrintScreen
        | KeyCode::Pause
        | KeyCode::Menu
        | KeyCode::KeypadBegin
        | KeyCode::Media(_)
        | KeyCode::Modifier(_) => {}
    }
}

/// Appends a character to the focused text field, when that field accepts typing.
fn type_into_field(editor: &mut AttributeEditorState, character: char) {
    match editor.focus {
        EditorField::Name if editor.lock == SchemaLock::Unlocked => editor.name.push(character),
        EditorField::Value if !editor.shape.is_container() => editor.source_input.push(character),
        EditorField::Target => editor.target_entity.push(character),
        EditorField::Name | EditorField::Type | EditorField::Reading | EditorField::Geometry | EditorField::Value => {}
    }
}

/// Removes a character from the focused text field, popping a source tag when the input is empty.
fn backspace_field(editor: &mut AttributeEditorState) {
    match editor.focus {
        EditorField::Name if editor.lock == SchemaLock::Unlocked => {
            editor.name.pop();
        }
        EditorField::Value if !editor.shape.is_container() => {
            if editor.source_input.is_empty() {
                editor.source_parts.pop();
            } else {
                editor.source_input.pop();
            }
        }
        EditorField::Target => {
            editor.target_entity.pop();
        }
        EditorField::Name | EditorField::Type | EditorField::Reading | EditorField::Geometry | EditorField::Value => {}
    }
}

/// Confirms the attribute editor: commits a source tag, or saves the attribute after validating
/// its name is camelCase.
fn confirm_editor(state: &mut WizardState) {
    let editor = &mut state.attribute_editor;

    if editor.focus == EditorField::Value && !editor.source_input.trim().is_empty() {
        let tag = editor.source_input.trim().to_string();
        editor.source_parts.push(tag);
        editor.source_input.clear();
        return;
    }

    if editor.lock == SchemaLock::Locked {
        state.save_attribute();
        return;
    }

    let input = editor.name.trim().to_string();
    if input.is_empty() {
        return;
    }

    if is_camel_case(&input) {
        state.save_attribute();
    } else {
        state.popup = Some(WizardPopup {
            title: "Validation Warning".to_string(),
            message: format!("The input '{input}' is not camelCase."),
            suggestion: to_camel_case(&input),
            action: PopupAction::ForceAttributeName,
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        editor::{EditorAttribute, editor_reading::EditorReading, node_shape::NodeShape},
        screen::wizard::{editor_events::on_attribute_editor_key, editor_field::EditorField, editor_key::EditorKey, state::WizardState, step::WizardStep},
    };
    use cassiopeia_mapping::template::TemplateSource;
    use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use pretty_assertions::assert_eq;

    fn press(state: &mut WizardState, code: KeyCode) {
        on_attribute_editor_key(state, KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn typed(state: &mut WizardState, text: &str) {
        text.chars().for_each(|character| press(state, KeyCode::Char(character)));
    }

    #[test]
    fn a_new_attribute_is_named_typed_into_and_saved_with_its_tags() {
        let mut state = WizardState::new(Vec::new());
        state.start_add_attribute();
        typed(&mut state, "temperature");
        state.attribute_editor.focus = EditorField::Value;
        typed(&mut state, "{{ t }}");
        press(&mut state, KeyCode::Enter);
        press(&mut state, KeyCode::Enter);

        let saved = &state.root_attributes[&EditorKey::SchemaField("temperature".to_owned())];
        assert_eq!(state.step, WizardStep::AttributeList);
        assert_eq!(saved.source, [TemplateSource::new("{{ t }}")]);
    }

    #[test]
    fn backspace_on_an_empty_value_pops_the_last_tag() {
        let mut state = WizardState::new(Vec::new());
        state.start_add_attribute();
        state.attribute_editor.focus = EditorField::Value;
        state.attribute_editor.source_parts = vec!["{{ a }}".to_owned(), "{{ b }}".to_owned()];

        press(&mut state, KeyCode::Backspace);

        assert_eq!(state.attribute_editor.source_parts, ["{{ a }}"]);
    }

    #[test]
    fn a_schema_field_keeps_its_name_when_typed_into() {
        let mut state = WizardState::new(Vec::new());
        state.root_attributes.insert(
            EditorKey::SchemaField("temperature".to_owned()),
            EditorAttribute::new(NgsiLdAttributeKind::Property, NodeShape::Sourced, EditorReading::AsRead),
        );
        state.start_edit_attribute();

        typed(&mut state, "x");

        assert_eq!(state.attribute_editor.name, "temperature");
    }

    #[test]
    fn the_arrows_move_focus_through_the_shown_fields() {
        let mut state = WizardState::new(Vec::new());
        state.start_add_attribute();

        press(&mut state, KeyCode::Down);
        press(&mut state, KeyCode::Down);
        assert_eq!(state.attribute_editor.focus, EditorField::Reading);
        press(&mut state, KeyCode::Up);
        press(&mut state, KeyCode::Up);
        press(&mut state, KeyCode::Up);
        assert_eq!(state.attribute_editor.focus, EditorField::Value);
    }
}

pub mod attribute_editor;
pub mod attribute_list;
pub mod data_model_name;
pub mod field;
pub mod identity_form;
pub mod model_select;
pub mod save_preview;

use crate::{
    components::popup::Popup,
    layout::centered_rect,
    screen::wizard::{state::WizardState, step::WizardStep},
    theme::Theme,
};
use ratatui::{
    prelude::*,
    widgets::{Block, Borders, Paragraph},
};

/// Draws the whole wizard: header, the active screen, footer, and any popup or notification overlay.
pub fn ui(frame: &mut Frame, state: &mut WizardState, theme: &Theme) {
    frame.render_widget(Block::default().bg(theme.bg_main), frame.area());

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(1), Constraint::Length(3)])
        .split(frame.area());

    render_header(frame, state, chunks[0], theme);

    match state.step {
        WizardStep::ModelSelection => model_select::render(frame, state, chunks[1], theme),
        WizardStep::DataModelNameInput => data_model_name::render(frame, state, chunks[1], theme),
        WizardStep::IdentityForm => identity_form::render(frame, state, chunks[1], theme),
        WizardStep::AttributeList => attribute_list::render(frame, state, chunks[1], theme),
        WizardStep::AttributeEditor => attribute_editor::render(frame, state, chunks[1], theme),
        WizardStep::SavePreview => save_preview::render(frame, state, chunks[1], theme),
    }

    render_footer(frame, state, chunks[2], theme);

    if let Some(popup) = &state.popup {
        Popup::new(&popup.title, &popup.message)
            .with_suggestion(&popup.suggestion)
            .with_footer("[Enter] Force Use     [Esc] Edit")
            .render(frame, frame.area(), theme);
    }

    render_notification(frame, state, theme);
}

/// Draws the fading notification banner, counting down its remaining frames.
fn render_notification(frame: &mut Frame, state: &mut WizardState, theme: &Theme) {
    let Some(notification) = &mut state.notification else {
        return;
    };

    if notification.ttl_frames == 0 {
        state.notification = None;
        return;
    }

    notification.ttl_frames -= 1;
    let area = centered_rect(60, 10, frame.area());
    let block = Block::default()
        .borders(Borders::ALL)
        .style(Style::default().fg(notification.color))
        .bg(theme.bg_main);
    frame.render_widget(Paragraph::new(notification.message.clone()).block(block).alignment(Alignment::Center), area);
}

fn render_header(frame: &mut Frame, state: &WizardState, area: Rect, theme: &Theme) {
    let title = match state.step {
        WizardStep::ModelSelection => "Model Selection".to_string(),
        WizardStep::DataModelNameInput => "New Data Model".to_string(),
        WizardStep::IdentityForm => "Entity ID".to_string(),
        WizardStep::AttributeList => {
            if state.current_path.is_empty() {
                state.target_model.as_ref().map(ToString::to_string).unwrap_or_default()
            } else {
                state.current_path.segments().iter().map(ToString::to_string).collect::<Vec<_>>().join(" > ")
            }
        }
        WizardStep::AttributeEditor => "Attribute Editor".to_string(),
        WizardStep::SavePreview => "Save Mapping".to_string(),
    };

    let header_block = Block::default()
        .borders(Borders::ALL)
        .title(" Cassiopeia Wizard ")
        .border_style(Style::default().fg(theme.accent))
        .bg(theme.bg_header);

    frame.render_widget(
        Paragraph::new(title)
            .block(header_block)
            .alignment(Alignment::Center)
            .style(Style::default().fg(theme.text_header).add_modifier(Modifier::BOLD)),
        area,
    );
}

fn render_footer(frame: &mut Frame, state: &WizardState, area: Rect, theme: &Theme) {
    let help_spans = match state.step {
        WizardStep::ModelSelection => vec![
            Span::styled("[↑↓]", Style::default().fg(theme.border_secondary)),
            Span::raw(" Navigate  "),
            Span::styled("[Enter]", Style::default().fg(theme.border_secondary)),
            Span::raw(" Select  "),
            Span::styled("[Esc]", Style::default().fg(theme.error)),
            Span::raw(" Quit"),
        ],
        WizardStep::DataModelNameInput => vec![
            Span::styled("[Enter]", Style::default().fg(theme.success)),
            Span::raw(" Next  "),
            Span::styled("[Esc]", Style::default().fg(theme.border_secondary)),
            Span::raw(" Back  "),
        ],
        WizardStep::IdentityForm => vec![
            Span::styled("[Enter]", Style::default().fg(theme.border_secondary)),
            Span::raw(" Next Step  "),
            Span::styled("[Esc]", Style::default().fg(theme.border_secondary)),
            Span::raw(" Back  "),
        ],
        WizardStep::AttributeList => attribute_list_footer(state, theme),
        WizardStep::AttributeEditor => vec![
            Span::styled("[↑↓]", Style::default().fg(theme.border_secondary)),
            Span::raw(" Change Field  "),
            Span::styled("[←→]", Style::default().fg(theme.border_secondary)),
            Span::raw(" Change Choice  "),
            Span::styled("[Enter]", Style::default().fg(theme.border_secondary)),
            Span::raw(" Confirm  "),
            Span::styled("[Esc]", Style::default().fg(theme.border_secondary)),
            Span::raw(" Cancel  "),
        ],
        WizardStep::SavePreview => vec![
            Span::styled("[Enter]", Style::default().fg(theme.success)),
            Span::raw(" Save  "),
            Span::styled("[Esc]", Style::default().fg(theme.border_secondary)),
            Span::raw(" Cancel  "),
        ],
    };

    let footer_block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(theme.border_secondary))
        .bg(theme.bg_footer);

    frame.render_widget(Paragraph::new(Line::from(help_spans)).block(footer_block).alignment(Alignment::Center), area);
}

/// Builds the attribute-list footer, which gains a Back hint once the user has descended a level.
fn attribute_list_footer<'a>(state: &WizardState, theme: &Theme) -> Vec<Span<'a>> {
    let mut spans = vec![
        Span::styled("[A]", Style::default().fg(theme.border_secondary)),
        Span::raw("dd  "),
        Span::styled("[D]", Style::default().fg(theme.border_secondary)),
        Span::raw("elete  "),
        Span::styled("[E]", Style::default().fg(theme.border_secondary)),
        Span::raw("dit  "),
        Span::styled("[S]", Style::default().fg(theme.border_secondary)),
        Span::raw("ave"),
    ];

    if !state.current_path.is_empty() {
        spans.extend([
            Span::raw("  "),
            Span::styled("[Esc]", Style::default().fg(theme.border_secondary)),
            Span::raw(" Back"),
        ]);
    }

    spans.extend([
        Span::raw("  "),
        Span::styled("[Enter]", Style::default().fg(theme.border_secondary)),
        Span::raw(" Navigate  "),
        Span::styled("[Esc]", Style::default().fg(theme.error)),
        Span::raw(" Quit"),
    ]);

    spans
}

#[cfg(test)]
mod tests {
    use crate::{
        editor::{EditorAttribute, editor_reading::EditorReading, node_shape::NodeShape},
        screen::wizard::{editor_key::EditorKey, state::WizardState, step::WizardStep, ui::ui},
        theme::DARK,
    };
    use cassiopeia_mapping::template::TemplateSource;
    use cassiopeia_ngsi_ld::{data_model::DataModel, entity::attribute::NgsiLdAttributeKind};
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::json;
    use std::str::FromStr;

    const WEATHER: &str = "dataModel.Weather/WeatherObserved";

    /// The screen the wizard draws for `state` on a 100 by 30 terminal.
    fn drawn(state: &mut WizardState) -> Terminal<TestBackend> {
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| ui(frame, state, &DARK)).unwrap();
        terminal
    }

    fn weather() -> WizardState {
        let mut state = WizardState::new(vec![DataModel::from_str(WEATHER).unwrap()]);
        state.load_schema(&json!({
            "required": ["temperature"],
            "properties": {
                "temperature": {"type": "number", "description": "Property. Air temperature in degrees Celsius."},
                "location": {"type": "object", "properties": {"coordinates": {"type": "array"}}, "description": "GeoProperty. Where it was observed."},
            },
        }));
        state.choose_model(DataModel::from_str(WEATHER).unwrap());
        state
    }

    #[test]
    fn the_model_selection_lists_the_catalog_after_the_create_action() {
        let mut state = WizardState::new(vec![
            DataModel::from_str(WEATHER).unwrap(),
            DataModel::from_str("dataModel.Transportation/Road").unwrap(),
        ]);

        insta::assert_snapshot!("model_selection", drawn(&mut state).backend());
    }

    #[test]
    fn the_new_model_name_shows_the_typed_name() {
        let mut state = WizardState::new(Vec::new());
        state.step = WizardStep::DataModelNameInput;
        state.new_model_input = "ExoPlanet".to_owned();

        insta::assert_snapshot!("new_model_name", drawn(&mut state).backend());
    }

    #[test]
    fn the_entity_id_step_is_prefilled_with_the_id_of_an_entity_of_the_type() {
        let mut state = weather();

        insta::assert_snapshot!("entity_id_prefilled", drawn(&mut state).backend());
    }

    #[test]
    fn the_entity_id_step_shows_the_refusal_in_place() {
        let mut state = weather();
        state.identity_form.entity_id_template = "urn:ngsi-ld:Weather Observed:{{ id }}".to_owned();
        state.confirm_entity_id();

        insta::assert_snapshot!("entity_id_refused", drawn(&mut state).backend());
    }

    #[test]
    fn the_attribute_list_shows_the_reading_in_the_wizard_info() {
        let mut state = weather();
        state.confirm_entity_id();

        insta::assert_snapshot!("attribute_list", drawn(&mut state).backend());
    }

    #[test]
    fn the_attribute_editor_shows_a_geo_property_with_two_tags() {
        let mut state = weather();
        state.confirm_entity_id();
        let mut location = EditorAttribute::new(NgsiLdAttributeKind::GeoProperty, NodeShape::Sourced, EditorReading::AsRead);
        location.source = vec![TemplateSource::new("{{ lon }}"), TemplateSource::new("{{ lat }}")];
        state.root_attributes.insert(EditorKey::SchemaField("location".to_owned()), location);
        state.attr_list_state.select(Some(1));
        state.start_edit_attribute();

        insta::assert_snapshot!("attribute_editor_geo_property", drawn(&mut state).backend());
    }

    #[test]
    fn the_save_preview_shows_the_mapping_format_v5_text() {
        let mut state = weather();
        state.confirm_entity_id();
        if let Some(temperature) = state.root_attributes.get_mut(&EditorKey::SchemaField("temperature".to_owned())) {
            temperature.source = vec![TemplateSource::new("{{ t }}")];
        }
        state.open_save_preview();

        insta::assert_snapshot!("save_preview", drawn(&mut state).backend());
    }
}

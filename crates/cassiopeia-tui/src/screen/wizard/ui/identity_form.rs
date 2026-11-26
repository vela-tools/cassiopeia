use crate::{components::input::TextInput, error_chain::error_chain, layout::centered_rect, screen::wizard::state::WizardState, theme::Theme};
use ratatui::{
    prelude::*,
    widgets::{Block, Borders, Paragraph, Wrap},
};

/// Draws the entity ID step: the `id` URI template field, the rule its literal text follows, and the
/// loader's refusal of the template last confirmed.
pub fn render(frame: &mut Frame, state: &mut WizardState, area: Rect, theme: &Theme) {
    let form_area = centered_rect(70, 70, area);

    let form_block = Block::default()
        .borders(Borders::ALL)
        .title(format!(
            " Entity ID - {} ",
            state.target_model.as_ref().map(ToString::to_string).unwrap_or_default()
        ))
        .border_style(Style::default().fg(theme.border_secondary))
        .bg(theme.bg_surface);

    frame.render_widget(&form_block, form_area);

    let inner_area = form_block.inner(form_area);
    let chunks = Layout::default()
        .constraints([Constraint::Length(2), Constraint::Length(3), Constraint::Length(2), Constraint::Min(1)])
        .split(inner_area);

    frame.render_widget(
        Paragraph::new("The URI template every entity's id is rendered from")
            .style(Style::default().fg(theme.text_dim))
            .alignment(Alignment::Center),
        chunks[0],
    );

    TextInput::new("id (URI template)", &state.identity_form.entity_id_template, true).render(frame, chunks[1], theme);

    frame.render_widget(
        Paragraph::new("A value inserted into literal text is percent-encoded.").style(Style::default().fg(theme.text_dim)),
        chunks[2],
    );

    if let Some(refusal) = &state.identity_form.refusal {
        frame.render_widget(
            Paragraph::new(error_chain(refusal))
                .style(Style::default().fg(theme.error))
                .wrap(Wrap { trim: true }),
            chunks[3],
        );
    }
}

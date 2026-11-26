use crate::{error_chain::error_chain, screen::wizard::state::WizardState, theme::Theme};
use ratatui::{
    prelude::*,
    widgets::{Block, Borders, Paragraph, Wrap},
};

/// Draws the save preview: the file the mapping is written to and its mapping format v5 text, or
/// why the mapping cannot be built.
pub fn render(frame: &mut Frame, state: &mut WizardState, area: Rect, theme: &Theme) {
    let chunks = Layout::default().constraints([Constraint::Length(3), Constraint::Min(1)]).split(area);

    let (file_name, body) = match &state.preview {
        Some(Ok(printed)) => (
            printed.file_name().display().to_string(),
            Paragraph::new(printed.text().as_str()).style(Style::default().fg(theme.text_primary)),
        ),
        Some(Err(error)) => (
            "nothing is written".to_owned(),
            Paragraph::new(error_chain(error))
                .style(Style::default().fg(theme.error))
                .wrap(Wrap { trim: true }),
        ),
        None => (String::new(), Paragraph::new("")),
    };

    frame.render_widget(
        Paragraph::new(format!(" > {file_name}"))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Output File ")
                    .border_style(Style::default().fg(theme.input_active))
                    .bg(theme.bg_main),
            )
            .style(Style::default().fg(theme.text_primary)),
        chunks[0],
    );

    frame.render_widget(
        body.block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Mapping (format v5) ")
                .border_style(Style::default().fg(theme.accent))
                .bg(theme.bg_main),
        ),
        chunks[1],
    );
}

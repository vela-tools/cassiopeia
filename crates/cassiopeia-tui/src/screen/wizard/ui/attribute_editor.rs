use crate::{
    layout::centered_rect,
    screen::wizard::{attribute_editor::AttributeEditorState, editor_field::EditorField, state::WizardState, ui::field::Field},
    theme::Theme,
};
use ratatui::{
    prelude::*,
    widgets::{Block, Borders, Paragraph},
};
use std::borrow::Cow;

/// Draws the attribute editor: the fields its type and role show, in order.
pub fn render(frame: &mut Frame, state: &WizardState, area: Rect, theme: &Theme) {
    let form_area = centered_rect(60, 80, area);

    let form_block = Block::default()
        .borders(Borders::ALL)
        .title(" Attribute Editor ")
        .border_style(Style::default().fg(theme.border_secondary))
        .bg(theme.bg_surface);

    frame.render_widget(&form_block, form_area);

    let editor = &state.attribute_editor;
    let fields = editor.fields();
    let chunks = Layout::default()
        .constraints(fields.iter().map(|_| Constraint::Length(3)).chain([Constraint::Min(0)]))
        .split(form_block.inner(form_area));

    for (field, area) in fields.iter().zip(chunks.iter()) {
        render_field(frame, editor, *field, *area, theme);
    }
}

/// Draws one field of the editor into `area`.
fn render_field(frame: &mut Frame, editor: &AttributeEditorState, field: EditorField, area: Rect, theme: &Theme) {
    let is_focused = editor.focus == field;
    let (title, content, is_disabled): (&str, Cow<'_, str>, bool) = match field {
        EditorField::Name => ("Name", Cow::Borrowed(&editor.name), editor.is_schema_locked()),
        EditorField::Type => ("Type", Cow::Owned(editor.attribute_type.to_string()), editor.is_schema_locked()),
        EditorField::Reading => ("Reading", Cow::Owned(editor.reading.to_string()), editor.readings().len() < 2),
        EditorField::Geometry => ("Geometry", Cow::Owned(editor.geometry_label()), false),
        EditorField::Value => return render_value_field(frame, editor, area, theme),
        EditorField::Target => ("Target", Cow::Borrowed(&editor.target_entity), false),
    };
    Field {
        title,
        content: &content,
        is_focused,
        is_disabled,
    }
    .render(frame, area, theme);
}

/// Draws the value field, titled after the value member: the committed tags followed by the
/// in-progress input.
fn render_value_field(frame: &mut Frame, editor: &AttributeEditorState, area: Rect, theme: &Theme) {
    let is_focused = editor.focus == EditorField::Value;
    let title = if is_focused {
        format!("> {} ", editor.value_title())
    } else {
        format!("  {} ", editor.value_title())
    };
    let style = if editor.shape.is_container() {
        Style::default().fg(theme.locked).add_modifier(Modifier::DIM)
    } else if is_focused {
        Style::default().fg(theme.input_active).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.border_secondary)
    };

    let mut spans = Vec::new();
    for tag in &editor.source_parts {
        spans.push(Span::styled(format!(" {tag} "), Style::default().bg(theme.tag_bg).fg(theme.tag_text)));
        spans.push(Span::raw(" "));
    }
    spans.push(Span::styled(
        editor.source_input.as_str(),
        Style::default().fg(if is_focused { theme.text_primary } else { theme.text_dim }),
    ));

    frame.render_widget(
        Paragraph::new(Line::from(spans)).block(
            Block::default()
                .borders(Borders::ALL)
                .title(title)
                .title_style(style)
                .border_style(style)
                .bg(theme.bg_surface),
        ),
        area,
    );
}

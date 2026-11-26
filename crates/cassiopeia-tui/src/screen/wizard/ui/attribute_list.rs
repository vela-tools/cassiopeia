use crate::{
    editor::{EditorAttribute, editor_reading::EditorReading, node_shape::NodeShape},
    screen::wizard::{editor_key::EditorKey, state::WizardState},
    theme::Theme,
};
use cassiopeia_geometry::geometry::GeometryKind;
use cassiopeia_mapping::{conversion::reading_name::ReadingName, template::TemplateSource};
use cassiopeia_ngsi_ld::entity::attribute::NgsiLdAttributeKind;
use ratatui::{
    prelude::*,
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap},
};
use std::mem::take;

/// Whether an attribute row is a leaf, a plain container, or a `oneOf` container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowKind {
    /// A value-carrying attribute with no children.
    Leaf,
    /// A structured-object container.
    Folder,
    /// A container whose children are the synthetic `oneOf` choices.
    OneOfParent,
}

/// The display facts about one attribute row, gathered so the list and the detail pane read the
/// tree once.
struct AttrRow<'s> {
    key: EditorKey,
    is_required: bool,
    kind: RowKind,
    is_disabled: bool,
    attribute: &'s EditorAttribute,
}

/// Draws the attribute-list screen: the attribute list on the left, the detail pane on the right.
pub fn render(frame: &mut Frame, state: &mut WizardState, area: Rect, theme: &Theme) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(area);

    // The list widget updates its selection state while the rows borrow the tree, so the state is
    // taken out of the wizard for the frame and put back.
    let mut list_state = take(&mut state.attr_list_state);
    let rows = build_rows(state);
    render_list(frame, &mut list_state, &rows, chunks[0], theme);
    render_details(frame, state, &rows, list_state.selected(), chunks[1], theme);
    state.attr_list_state = list_state;
}

/// Gathers the display facts for every attribute at the current depth.
fn build_rows(state: &WizardState) -> Vec<AttrRow<'_>> {
    state
        .get_current_sorted_keys()
        .into_iter()
        .filter_map(|key| {
            let attribute = state.get_current_map().get(&key)?;
            let kind = match attribute.shape {
                NodeShape::Sourced => RowKind::Leaf,
                NodeShape::Object => RowKind::Folder,
                NodeShape::OneOf => RowKind::OneOfParent,
            };

            Some(AttrRow {
                is_required: state.current_path.is_empty() && state.required_fields.contains(key.to_string().as_str()),
                kind,
                is_disabled: state.is_attribute_disabled(&key),
                attribute,
                key,
            })
        })
        .collect()
}

/// Draws the left-hand attribute list.
fn render_list(frame: &mut Frame, list_state: &mut ListState, rows: &[AttrRow<'_>], area: Rect, theme: &Theme) {
    let items: Vec<ListItem> = rows.iter().map(|row| list_item(row, theme)).collect();

    frame.render_stateful_widget(
        List::new(items)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Attributes ")
                    .border_style(Style::default().fg(theme.accent)),
            )
            .highlight_style(Style::default().bg(theme.input_active).fg(Color::Black).add_modifier(Modifier::BOLD)),
        area,
        list_state,
    );
}

/// Builds one list row: a status dot, a type icon, the name, and required/disabled markers.
fn list_item<'a>(row: &AttrRow<'_>, theme: &Theme) -> ListItem<'a> {
    let attribute = row.attribute;
    let (icon, type_color) = match row.kind {
        RowKind::OneOfParent => ("+", theme.folder_color),
        RowKind::Folder => ("{}", theme.folder_color),
        RowKind::Leaf => attr_icon(attribute.attribute_type, attribute.reading, attribute.geometry),
    };

    let (status_char, status_color) = if attribute.source.is_empty() {
        ("○", theme.accent)
    } else {
        ("●", theme.success)
    };

    let name_style = if row.is_required {
        Style::default().fg(theme.key_required).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_primary)
    };
    let base_style = if row.is_disabled {
        Style::default().fg(theme.text_dim).add_modifier(Modifier::DIM)
    } else {
        name_style
    };

    let req_marker = if row.is_required { "*" } else { " " };
    let disabled_indicator = if row.is_disabled { " [x]" } else { "   " };

    ListItem::new(Line::from(vec![
        Span::styled(format!(" {status_char} "), Style::default().fg(status_color)),
        Span::styled(format!("{icon:^5}"), Style::default().fg(type_color)),
        Span::styled(format!("{:<20}", row.key), base_style),
        Span::styled(req_marker, Style::default().fg(theme.key_required)),
        Span::styled(disabled_indicator, Style::default().fg(theme.text_dim)),
    ]))
}

/// The icon glyph and color for a leaf attribute of a given type, reading and geometry type.
const fn attr_icon(attribute_type: NgsiLdAttributeKind, reading: EditorReading, geometry: Option<GeometryKind>) -> (&'static str, Color) {
    match attribute_type {
        NgsiLdAttributeKind::Relationship => ("->", Color::Cyan),
        NgsiLdAttributeKind::ListRelationship => ("[&]", Color::Cyan),
        NgsiLdAttributeKind::LanguageProperty => ("La", Color::Magenta),
        NgsiLdAttributeKind::VocabProperty => ("(V)", Color::Magenta),
        NgsiLdAttributeKind::ListProperty => ("[]", Color::Blue),
        NgsiLdAttributeKind::JsonProperty => ("{}", Color::Yellow),
        NgsiLdAttributeKind::Property => match reading {
            EditorReading::Named(ReadingName::Number | ReadingName::Integer) => ("#", Color::Yellow),
            EditorReading::Named(ReadingName::Boolean) => ("?", Color::Yellow),
            EditorReading::Named(ReadingName::Array) => ("[]", Color::Blue),
            EditorReading::Time(_) => ("::", Color::Green),
            EditorReading::Named(ReadingName::Json) => ("{}", Color::Yellow),
            EditorReading::Named(ReadingName::Iri | ReadingName::Urn) => ("@", Color::Cyan),
            EditorReading::Named(ReadingName::Geometry) => ("(+)", Color::Magenta),
            EditorReading::Named(ReadingName::String | ReadingName::Object) | EditorReading::AsRead => ("Ab", Color::Green),
        },
        NgsiLdAttributeKind::GeoProperty => match geometry {
            Some(GeometryKind::LineString | GeometryKind::MultiLineString) => ("(~)", Color::Magenta),
            Some(GeometryKind::Polygon | GeometryKind::MultiPolygon) => ("(<>)", Color::Magenta),
            Some(GeometryKind::Point | GeometryKind::MultiPoint) | None => ("(+)", Color::Magenta),
        },
    }
}

/// How the detail pane names a reading: the `as` it writes, the time `valueType` it writes, or the
/// value as read.
fn reading_summary(reading: EditorReading) -> String {
    match reading {
        EditorReading::AsRead => "as read".to_owned(),
        EditorReading::Named(named) => format!("as {named}"),
        EditorReading::Time(time) => format!("valueType {time}"),
    }
}

/// Draws the right-hand detail pane for the selected attribute.
fn render_details(frame: &mut Frame, state: &WizardState, rows: &[AttrRow<'_>], selected: Option<usize>, area: Rect, theme: &Theme) {
    let info_block = Block::default()
        .borders(Borders::ALL)
        .title(" Details ")
        .border_style(Style::default().fg(theme.border_secondary));

    let selected = selected.and_then(|index| rows.get(index));
    let Some(row) = selected else {
        let help_text = vec![
            Line::from("No attributes."),
            Line::from(""),
            Line::from("[A]dd  [S]ave"),
            Line::from("[Esc/Backspace] go back"),
        ];
        frame.render_widget(Paragraph::new(help_text).block(info_block), area);
        return;
    };

    let schema_path = state.current_path.child(row.key.clone());

    let mut details = vec![
        Line::from(vec![
            Span::raw("Field: "),
            Span::styled(row.key.to_string(), Style::default().add_modifier(Modifier::BOLD)),
        ]),
        Line::from(""),
    ];

    if let Some(schema_details) = state.schema_details.get(&schema_path) {
        details.push(Line::from(vec![
            Span::raw("Schema Type: "),
            Span::styled(schema_details.data_type.clone(), Style::default().fg(theme.type_color)),
        ]));

        if schema_details.required {
            details.push(Line::from(vec![
                Span::raw("Status: "),
                Span::styled("[REQUIRED]", Style::default().fg(theme.key_required).add_modifier(Modifier::BOLD)),
            ]));
        }

        details.push(Line::from(""));
        details.push(Line::from(vec![Span::styled("Description", Style::default().add_modifier(Modifier::BOLD))]));
        details.push(Line::from(""));
        details.push(Line::from(schema_details.description.clone()));

        if !schema_details.constraints.is_empty() {
            details.push(Line::from(""));
            details.push(Line::from(vec![Span::styled("Constraints", Style::default().add_modifier(Modifier::BOLD))]));
            details.push(Line::from(""));
            for constraint in &schema_details.constraints {
                details.push(Line::from(vec![
                    Span::styled(format!("{}: ", constraint.kind), Style::default().fg(theme.text_dim)),
                    Span::styled(constraint.value.clone(), Style::default().fg(theme.key_optional)),
                ]));
            }
        }
    }

    details.push(Line::from(""));
    details.push(Line::from(vec![Span::styled("Wizard Info", Style::default().add_modifier(Modifier::BOLD))]));
    details.push(Line::from(""));
    let attribute = row.attribute;
    details.push(Line::from(vec![
        Span::raw("Type:    "),
        Span::styled(attribute.attribute_type.to_string(), Style::default().fg(theme.accent)),
    ]));
    details.push(Line::from(vec![
        Span::raw("Reading: "),
        Span::styled(reading_summary(attribute.reading), Style::default().fg(theme.text_dim)),
    ]));
    if let Some(geometry) = attribute.geometry {
        details.push(Line::from(vec![
            Span::raw("Geometry: "),
            Span::styled(geometry.to_string(), Style::default().fg(theme.text_dim)),
        ]));
    }
    if let Some(target) = attribute.target_entity.as_deref().filter(|target| !target.trim().is_empty()) {
        details.push(Line::from(vec![
            Span::raw("Target:  "),
            Span::styled(target.to_owned(), Style::default().fg(theme.text_dim)),
        ]));
    }
    if !attribute.source.is_empty() {
        let parts: Vec<&str> = attribute.source.iter().map(TemplateSource::as_str).collect();
        details.push(Line::from(vec![
            Span::raw("Source:  "),
            Span::styled(parts.join(", "), Style::default().fg(theme.success)),
        ]));
    }

    details.push(Line::from(""));
    if row.kind != RowKind::Leaf {
        details.push(Line::from("Container with nested attributes. Press [Enter] to navigate."));
    } else if row.is_disabled {
        details.push(Line::from("Disabled - sibling option already mapped."));
    } else {
        details.push(Line::from("Press [Enter] or [E] to edit."));
    }

    frame.render_widget(Paragraph::new(details).block(info_block).wrap(Wrap { trim: true }), area);
}

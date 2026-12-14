//! The text of a feedback notice as it appears on standard error.

use cassiopeia_feedback_notice::notice::Notice;
use cassiopeia_terminal_style::{
    paint::paint,
    palette::{ACCENT, FRAME, MUTED},
    rendering::Rendering,
};

/// The line under every notice that says how to turn notices off. It never varies, so the command
/// always reads the same.
const HIDE_LINE: &str = "Hide these messages: cassiopeia feedback off";

/// Renders a notice as three lines: the message, the trailer naming where to reply, and the hide
/// line.
///
/// Parameterized over [`Rendering`] so both the colored and plain forms are testable without a
/// terminal.
#[must_use]
pub fn render_notice(notice: &Notice, rendering: Rendering) -> String {
    [
        paint(ACCENT, &notice.message().to_string(), rendering),
        paint(MUTED, &notice.trailer().to_string(), rendering),
        paint(FRAME, HIDE_LINE, rendering),
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {
    use crate::feedback_notice_report::render_notice;
    use cassiopeia_contact::contact_points::{DISCUSSIONS, mailbox_address};
    use cassiopeia_feedback_notice::{catalogue::CATALOGUE, notice::Notice, notice_count::NoticeCount};
    use cassiopeia_terminal_style::rendering::Rendering;
    use pretty_assertions::assert_eq;

    const ESCAPE: char = '\u{1b}';

    #[test]
    fn a_notice_is_the_message_then_the_trailer_then_the_hide_line() {
        let rendered = render_notice(&Notice::at(NoticeCount::new(0)), Rendering::Plain);
        let lines: Vec<&str> = rendered.lines().collect();

        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], CATALOGUE[0].to_string());
        assert_eq!(lines[2], "Hide these messages: cassiopeia feedback off");
    }

    #[test]
    fn the_trailer_line_names_the_discussions_and_the_mailbox_without_its_scheme() {
        let rendered = render_notice(&Notice::at(NoticeCount::new(0)), Rendering::Plain);
        let trailer = rendered.lines().nth(1).expect("a trailer line");

        assert_eq!(
            trailer,
            format!(
                "Find us on GitHub Discussions at {DISCUSSIONS} or write to us privately at {}",
                mailbox_address()
            )
        );
        assert!(!trailer.contains("mailto:"));
    }

    #[test]
    fn a_plain_notice_carries_no_escape_codes() {
        assert!(!render_notice(&Notice::at(NoticeCount::new(0)), Rendering::Plain).contains(ESCAPE));
    }

    #[test]
    fn a_colored_notice_carries_escape_codes() {
        assert!(render_notice(&Notice::at(NoticeCount::new(0)), Rendering::Colored).contains(ESCAPE));
    }
}

//! One feedback message: a single ask, with the theme it belongs to.

use crate::theme::Theme;
use derive_more::Display;

/// One feedback message: a single ask, with the theme it belongs to.
///
/// The text is only the ask. It names no route, link, or address; the trailer appended under it
/// carries those.
#[derive(Debug, PartialEq, Eq, Display)]
#[display("{text}")]
pub struct Message {
    /// What the message asks about.
    theme: Theme,
    /// The ask itself: free human-readable text.
    text: &'static str,
}

impl Message {
    /// A message of the given theme with the given text.
    #[must_use]
    pub const fn new(theme: Theme, text: &'static str) -> Message {
        Message { theme, text }
    }

    /// What the message asks about.
    #[must_use]
    pub const fn theme(&self) -> Theme {
        self.theme
    }
}

#[cfg(test)]
mod tests {
    use crate::{message::Message, theme::Theme};
    use pretty_assertions::assert_eq;

    #[test]
    fn a_message_displays_as_its_text() {
        let message = Message::new(Theme::UseCase, "What are you building?");

        assert_eq!(message.to_string(), "What are you building?");
        assert_eq!(message.theme(), Theme::UseCase);
    }
}

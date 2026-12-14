//! Every feedback message, in the order notices show them.

use crate::{message::Message, notice_count::NoticeCount, theme::Theme};

/// Every feedback message, in the order notices show them.
///
/// The order is the walk order: notice `n` shows entry `n` modulo the length, so every message is
/// shown once before any repeats. Adjacent entries, the last and the first included, differ in
/// theme. The length shares no factor with the trailer pool, so the pairing of messages and
/// trailers shifts on every pass.
pub static CATALOGUE: [Message; 25] = [
    Message::new(
        Theme::Production,
        "Running Cassiopeia in production, or planning to? A short note on your setup helps us decide what to harden.",
    ),
    Message::new(
        Theme::NextFeatures,
        "What source format should Cassiopeia read next? Name the one you keep converting by hand.",
    ),
    Message::new(
        Theme::RoughEdges,
        "Something confusing in the docs? Tell us where you got stuck. That is the fastest way for us to fix it.",
    ),
    Message::new(
        Theme::ShapingProject,
        "Cassiopeia is shaped by what people run into. Even a small annoyance is worth telling us about.",
    ),
    Message::new(
        Theme::UseCase,
        "Building something with Cassiopeia? Tell us what the data is and where it ends up.",
    ),
    Message::new(
        Theme::Production,
        "Is something at your organization standing in the way of using Cassiopeia? Even a rough idea helps us plan.",
    ),
    Message::new(Theme::NextFeatures, "What would you like Cassiopeia to do that it does not do today?"),
    Message::new(
        Theme::RoughEdges,
        "Did an error message leave you guessing? Tell us which one and what you expected it to say.",
    ),
    Message::new(Theme::ShapingProject, "A real person reads every reply. No form, no mailing list."),
    Message::new(
        Theme::UseCase,
        "What city, fleet or sensor problem is Cassiopeia solving for you? One sentence is enough.",
    ),
    Message::new(
        Theme::Production,
        "Trying Cassiopeia out at work? If something is missing for your use, tell us what it is.",
    ),
    Message::new(Theme::NextFeatures, "Is there a part of your data that Cassiopeia maps badly, or not at all?"),
    Message::new(
        Theme::RoughEdges,
        "Was the first hour with Cassiopeia harder than it should have been? Tell us where it went wrong.",
    ),
    Message::new(
        Theme::ShapingProject,
        "Used Cassiopeia for a while now? Tell us what you would keep exactly as it is.",
    ),
    Message::new(
        Theme::UseCase,
        "Which platform do your NGSI-LD entities end up in? Knowing the broker helps us test the right ones.",
    ),
    Message::new(
        Theme::Production,
        "Need a feature by a certain date? Tell us what and when, and we will say honestly whether that is realistic.",
    ),
    Message::new(
        Theme::NextFeatures,
        "Is there a broker, API or file layout you need that we do not support? Send us an example of its structure, with made-up values.",
    ),
    Message::new(
        Theme::RoughEdges,
        "Did a run take longer than you expected? Tell us roughly how big the input was and which command you ran.",
    ),
    Message::new(
        Theme::ShapingProject,
        "Found something that works well? Hearing that helps as much as hearing what is broken.",
    ),
    Message::new(
        Theme::UseCase,
        "Is Cassiopeia part of a larger pipeline? Tell us what sits before and after it.",
    ),
    Message::new(Theme::Production, "Rather talk than write? Suggest a time and we will set up a short call."),
    Message::new(
        Theme::NextFeatures,
        "If you could change one thing about how you write mappings, what would it be?",
    ),
    Message::new(
        Theme::RoughEdges,
        "Did you work around something in Cassiopeia? The workaround tells us what to fix.",
    ),
    Message::new(
        Theme::NextFeatures,
        "Is your data growing? Tell us roughly how big your inputs are now and where they are heading.",
    ),
    Message::new(Theme::UseCase, "Moving from NGSI-v2 to NGSI-LD? Tell us how that is going and where it hurts."),
];

/// The message the notice after `notices_shown` earlier ones shows.
#[must_use]
pub fn message_at(notices_shown: NoticeCount) -> &'static Message {
    // The modulo keeps the index inside the fixed, non-empty array, so the lookup cannot fail.
    &CATALOGUE[notices_shown.get() % CATALOGUE.len()]
}

#[cfg(test)]
mod tests {
    use crate::{
        catalogue::{CATALOGUE, message_at},
        message::Message,
        notice_count::NoticeCount,
        theme::Theme,
    };
    use pretty_assertions::assert_eq;
    use std::collections::HashSet;
    use strum::IntoEnumIterator;

    fn texts() -> impl Iterator<Item = String> {
        CATALOGUE.iter().map(ToString::to_string)
    }

    #[test]
    fn the_catalogue_holds_twenty_five_messages() {
        assert_eq!(CATALOGUE.len(), 25);
    }

    #[test]
    fn adjacent_messages_never_share_a_theme_including_the_wrap_from_last_to_first() {
        let themes = CATALOGUE.iter().map(Message::theme);
        let next_themes = CATALOGUE.iter().cycle().skip(1).map(Message::theme);

        for (index, (theme, next)) in themes.zip(next_themes).enumerate() {
            assert_ne!(theme, next, "entry {} and the entry after it share the theme {theme:?}", index + 1);
        }
    }

    #[test]
    fn every_theme_appears_at_least_once() {
        for theme in Theme::iter() {
            assert!(CATALOGUE.iter().any(|message| message.theme() == theme), "no message has the theme {theme:?}");
        }
    }

    #[test]
    fn no_message_carries_an_exclamation_mark_a_line_break_or_a_non_ascii_character() {
        for text in texts() {
            assert!(!text.contains('!'), "{text}");
            assert!(!text.contains('\n'), "{text}");
            assert!(text.is_ascii(), "{text}");
        }
    }

    #[test]
    fn no_two_messages_are_equal() {
        assert_eq!(texts().collect::<HashSet<_>>().len(), CATALOGUE.len());
    }

    #[test]
    fn no_message_carries_contact_details() {
        for text in texts() {
            assert!(!text.contains('@'), "{text}");
            assert!(!text.contains("http"), "{text}");
        }
    }

    #[test]
    fn no_message_names_a_route_to_reply_by() {
        for text in texts() {
            let lowered = text.to_lowercase();
            for route in ["public", "private", "discussion", "email"] {
                assert!(!lowered.contains(route), "{text} names the route {route}");
            }
        }
    }

    #[test]
    fn the_first_notice_shows_the_first_message() {
        assert_eq!(message_at(NoticeCount::new(0)), &CATALOGUE[0]);
    }

    #[test]
    fn the_walk_starts_over_after_the_last_message() {
        assert_eq!(message_at(NoticeCount::new(25)), &CATALOGUE[0]);
        assert_eq!(message_at(NoticeCount::new(26)), &CATALOGUE[1]);
    }
}

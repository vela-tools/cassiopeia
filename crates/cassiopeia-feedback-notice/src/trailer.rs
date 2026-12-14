//! The line under every feedback message that names where to reply.

use crate::notice_count::NoticeCount;
use cassiopeia_contact::contact_points::{DISCUSSIONS, mailbox_address};
use derive_more::Display;
use strum::VariantArray;

/// The line under every feedback message that names where to reply: the public discussions and the
/// private mailbox.
///
/// Each shape reads naturally after any message, a question or a statement alike, so the trailer is
/// chosen independently of the message. A link is never followed directly by punctuation, so
/// terminal link detection and copy-paste never take in a stray full stop or comma; the trailers
/// therefore end without one, like the hide line under them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display, VariantArray)]
pub enum Trailer {
    /// Names the discussions first and offers private mail second.
    #[display("Find us on GitHub Discussions at {DISCUSSIONS} or write to us privately at {}", mailbox_address())]
    FindUs,
    /// Offers a public and a private reply side by side.
    #[display("Reply in public at {DISCUSSIONS} or in private at {}", mailbox_address())]
    ReplyEitherWay,
    /// Offers private mail to people whose work is confidential.
    #[display("Post at {DISCUSSIONS} or, if your work is confidential, email {}", mailbox_address())]
    ConfidentialWork,
    /// Names the private mailbox first.
    #[display("Private notes go to {} and public ones to {DISCUSSIONS}", mailbox_address())]
    PrivateFirst,
    /// Contrasts talking in the open with talking in confidence.
    #[display("Talk to us in the open at {DISCUSSIONS} or in confidence at {}", mailbox_address())]
    InConfidence,
    /// Offers the mailbox for whatever someone would rather not post.
    #[display("Anything you would rather not post at {DISCUSSIONS} can go to {}", mailbox_address())]
    RatherNotPost,
}

/// The trailer the notice after `notices_shown` earlier ones shows.
#[must_use]
pub const fn trailer_at(notices_shown: NoticeCount) -> Trailer {
    // The modulo keeps the index inside the fixed, non-empty pool, so the lookup cannot fail.
    Trailer::VARIANTS[notices_shown.get() % Trailer::VARIANTS.len()]
}

#[cfg(test)]
mod tests {
    use crate::{
        catalogue::CATALOGUE,
        notice_count::NoticeCount,
        trailer::{Trailer, trailer_at},
    };
    use cassiopeia_contact::contact_points::{DISCUSSIONS, mailbox_address};
    use pretty_assertions::assert_eq;
    use std::collections::HashSet;
    use strum::VariantArray;

    /// The greatest common divisor of two counts, by Euclid's algorithm.
    const fn greatest_common_divisor(left: usize, right: usize) -> usize {
        if right == 0 { left } else { greatest_common_divisor(right, left % right) }
    }

    fn rendered() -> impl Iterator<Item = String> {
        Trailer::VARIANTS.iter().map(ToString::to_string)
    }

    /// What follows each occurrence of `link` in `text`: the next character, or `None` at the end.
    fn characters_after(text: &str, link: &str) -> Vec<Option<char>> {
        text.match_indices(link).map(|(start, _)| text[start + link.len()..].chars().next()).collect()
    }

    #[test]
    fn the_pool_holds_six_trailers() {
        assert_eq!(Trailer::VARIANTS.len(), 6);
    }

    #[test]
    fn the_pool_size_shares_no_factor_with_the_catalogue_length() {
        assert_eq!(greatest_common_divisor(Trailer::VARIANTS.len(), CATALOGUE.len()), 1);
    }

    #[test]
    fn every_trailer_names_the_discussions_and_the_mailbox_exactly_once() {
        let discussions = DISCUSSIONS.to_string();
        for text in rendered() {
            assert_eq!(text.matches(discussions.as_str()).count(), 1, "{text}");
            assert_eq!(text.matches(mailbox_address().as_str()).count(), 1, "{text}");
        }
    }

    #[test]
    fn no_link_in_a_trailer_is_followed_by_punctuation() {
        let discussions = DISCUSSIONS.to_string();
        for text in rendered() {
            for link in [discussions.as_str(), mailbox_address().as_str()] {
                for next in characters_after(&text, link) {
                    assert!(matches!(next, None | Some(' ')), "{text} has {next:?} after {link}");
                }
            }
        }
    }

    #[test]
    fn no_trailer_shows_the_mailto_scheme() {
        for text in rendered() {
            assert!(!text.contains("mailto:"), "{text}");
        }
    }

    #[test]
    fn no_trailer_carries_an_exclamation_mark_a_line_break_or_a_non_ascii_character() {
        for text in rendered() {
            assert!(!text.contains('!'), "{text}");
            assert!(!text.contains('\n'), "{text}");
            assert!(text.is_ascii(), "{text}");
        }
    }

    #[test]
    fn no_two_trailers_are_equal() {
        assert_eq!(rendered().collect::<HashSet<_>>().len(), Trailer::VARIANTS.len());
    }

    #[test]
    fn no_trailer_carries_the_hide_command() {
        for text in rendered() {
            assert!(!text.contains("feedback off"), "{text}");
        }
    }

    #[test]
    fn the_find_us_trailer_reads_as_written() {
        assert_eq!(
            Trailer::FindUs.to_string(),
            format!(
                "Find us on GitHub Discussions at {DISCUSSIONS} or write to us privately at {}",
                mailbox_address()
            )
        );
    }

    #[test]
    fn the_trailers_are_walked_in_order_and_start_over() {
        assert_eq!(trailer_at(NoticeCount::new(0)), Trailer::FindUs);
        assert_eq!(trailer_at(NoticeCount::new(5)), Trailer::RatherNotPost);
        assert_eq!(trailer_at(NoticeCount::new(6)), Trailer::FindUs);
    }
}

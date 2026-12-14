//! The message and trailer one showing of a feedback notice pairs.

use crate::{
    catalogue::message_at,
    message::Message,
    notice_count::NoticeCount,
    trailer::{Trailer, trailer_at},
};

/// The message and trailer one showing of a feedback notice pairs.
///
/// Both are picked from how many notices were shown before, each walking its own list, so the pairing
/// shifts from one pass through the catalogue to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Notice {
    /// The message: the single ask.
    message: &'static Message,
    /// The line naming where to reply.
    trailer: Trailer,
}

impl Notice {
    /// The notice shown after `notices_shown` earlier ones.
    #[must_use]
    pub fn at(notices_shown: NoticeCount) -> Notice {
        Notice {
            message: message_at(notices_shown),
            trailer: trailer_at(notices_shown),
        }
    }

    /// The message: the single ask.
    #[must_use]
    pub const fn message(&self) -> &'static Message {
        self.message
    }

    /// The line naming where to reply.
    #[must_use]
    pub const fn trailer(&self) -> Trailer {
        self.trailer
    }
}

#[cfg(test)]
mod tests {
    use crate::{catalogue::CATALOGUE, notice::Notice, notice_count::NoticeCount, trailer::Trailer};
    use pretty_assertions::assert_eq;

    #[test]
    fn the_first_notice_pairs_the_first_message_with_the_first_trailer() {
        let notice = Notice::at(NoticeCount::new(0));

        assert_eq!(notice.message(), &CATALOGUE[0]);
        assert_eq!(notice.trailer(), Trailer::FindUs);
    }

    #[test]
    fn the_pairing_shifts_once_the_catalogue_starts_over() {
        let notice = Notice::at(NoticeCount::new(25));

        assert_eq!(notice.message(), &CATALOGUE[0]);
        assert_eq!(notice.trailer(), Trailer::ReplyEitherWay);
    }
}

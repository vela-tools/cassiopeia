//! The public discussions, the issue tracker, and the private mailbox.

use derive_more::Display;
use iri_rs::{Iri, iri};

/// The public discussions: questions, ideas, and accounts of what people build with Cassiopeia.
pub const DISCUSSIONS: Iri<&'static str> = iri!("https://github.com/vela-tools/cassiopeia/discussions");

/// The issue tracker, where bug reports go.
pub const ISSUES: Iri<&'static str> = iri!("https://github.com/vela-tools/cassiopeia/issues");

/// The private mailbox: a shared role address the maintainers read, for anything that cannot be
/// posted in public.
///
/// A static rather than a const, so the address [`mailbox_address`] borrows from it lives for the
/// whole program.
pub static MAILBOX: Iri<&'static str> = iri!("mailto:info@senlab.io");

/// An email address as people write it, without a `mailto:` scheme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Display)]
pub struct MailboxAddress(&'static str);

impl MailboxAddress {
    /// The address as text, such as to find it in a rendered line.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

/// The mailbox as people write it: the [`MAILBOX`] IRI without its `mailto:` scheme.
#[must_use]
pub fn mailbox_address() -> MailboxAddress {
    MailboxAddress(MAILBOX.path())
}

#[cfg(test)]
mod tests {
    use crate::contact_points::{DISCUSSIONS, ISSUES, MAILBOX, mailbox_address};
    use pretty_assertions::assert_eq;

    #[test]
    fn the_mailbox_address_is_the_mailto_iri_without_its_scheme() {
        assert_eq!(MAILBOX.scheme(), "mailto");
        assert_eq!(format!("mailto:{}", mailbox_address()), MAILBOX.as_str());
    }

    #[test]
    fn the_mailbox_address_carries_no_scheme() {
        assert!(!mailbox_address().as_str().contains(':'));
        assert!(mailbox_address().as_str().contains('@'));
    }

    #[test]
    fn the_web_contact_points_are_served_over_https() {
        assert_eq!(DISCUSSIONS.scheme(), "https");
        assert_eq!(ISSUES.scheme(), "https");
    }

    #[test]
    fn the_discussions_and_the_issue_tracker_are_different_pages() {
        assert!(DISCUSSIONS.as_str().ends_with("/discussions"));
        assert!(ISSUES.as_str().ends_with("/issues"));
    }
}

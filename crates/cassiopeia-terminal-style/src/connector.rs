//! The box-drawing connectors that hang detail lines under a headline.

/// The connector for a detail line that is followed by another.
pub const BRANCH: &str = "├─";

/// The connector for the last detail line under a headline.
pub const LAST_BRANCH: &str = "╰─";

/// What continues a detail line's connector down the further lines its text spans, while another
/// detail line follows.
pub const CONTINUATION: &str = "│ ";

/// What continues the last detail line's connector down the further lines its text spans: nothing,
/// since no branch follows.
pub const LAST_CONTINUATION: &str = "  ";

/// The indent every detail line sits at, so the connectors align under the headline's glyph.
pub const DETAIL_INDENT: &str = "  ";

/// The connector for the line at `index` of a run of `total` detail lines.
#[must_use]
pub const fn connector(index: usize, total: usize) -> &'static str {
    if index + 1 == total { LAST_BRANCH } else { BRANCH }
}

/// The continuation under the line at `index` of a run of `total` detail lines, for the further
/// lines its text spans.
#[must_use]
pub const fn continuation(index: usize, total: usize) -> &'static str {
    if index + 1 == total { LAST_CONTINUATION } else { CONTINUATION }
}

#[cfg(test)]
mod tests {
    use crate::connector::{BRANCH, CONTINUATION, LAST_BRANCH, LAST_CONTINUATION, connector, continuation};
    use pretty_assertions::assert_eq;

    #[test]
    fn the_last_line_of_a_run_closes_the_branch() {
        assert_eq!(connector(0, 3), BRANCH);
        assert_eq!(connector(1, 3), BRANCH);
        assert_eq!(connector(2, 3), LAST_BRANCH);
    }

    #[test]
    fn a_single_detail_line_closes_immediately() {
        assert_eq!(connector(0, 1), LAST_BRANCH);
    }

    #[test]
    fn the_branch_continues_down_every_line_but_the_last() {
        assert_eq!(continuation(0, 2), CONTINUATION);
        assert_eq!(continuation(1, 2), LAST_CONTINUATION);
        assert_eq!(continuation(0, 1), LAST_CONTINUATION);
    }

    #[test]
    fn a_continuation_is_as_wide_as_the_connector_it_continues() {
        assert_eq!(CONTINUATION.chars().count(), BRANCH.chars().count());
        assert_eq!(LAST_CONTINUATION.chars().count(), LAST_BRANCH.chars().count());
    }
}

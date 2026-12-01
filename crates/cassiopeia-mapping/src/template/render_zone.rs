//! The zone the input of the record Tera is rendering writes a time without one in.
//!
//! A time filter reads a time written without a zone in the zone the record's input states, unless
//! the call states its own. Tera hands a filter no state of the render it runs in, so the resolver
//! sets the zone on the rendering thread for exactly one render, as it opens the reading log (see
//! [`reading_log`](crate::template::reading_log)), and the filter reads it back. No zone is left set
//! between renders, so one input's zone never reaches another input's records.

use jiff::tz::TimeZone;
use std::cell::RefCell;

thread_local! {
    /// The zone of the input whose record is rendering on this thread, when it states one.
    static ZONE: RefCell<Option<TimeZone>> = const { RefCell::new(None) };
}

/// Runs `render` with `zone` set on this thread as the zone of the input whose record it renders.
///
/// The zone set before is restored afterwards, even when `render` panics, so a caught panic leaves no
/// zone set for a later render to read.
pub(crate) fn rendering_in<T>(zone: Option<&TimeZone>, render: impl FnOnce() -> T) -> T {
    let _outer = OuterZone(ZONE.replace(zone.cloned()));
    render()
}

/// The zone of the input whose record is rendering on this thread, when it states one.
pub(crate) fn input_zone() -> Option<TimeZone> {
    ZONE.with_borrow(Clone::clone)
}

/// The zone that was set on this thread before [`rendering_in`] set its own, put back when this is
/// dropped, whether the render returned or unwound.
struct OuterZone(Option<TimeZone>);

// Restoring the outer zone is cleanup that must run on unwinding too, which only `Drop` does.
impl Drop for OuterZone {
    fn drop(&mut self) {
        ZONE.set(self.0.take());
    }
}

#[cfg(test)]
mod tests {
    use crate::template::render_zone::{input_zone, rendering_in};
    use jiff::tz::{self, TimeZone};
    use pretty_assertions::assert_eq;
    use std::panic;

    fn vienna() -> TimeZone {
        tz::db().get("Europe/Vienna").unwrap()
    }

    #[test]
    fn the_zone_is_set_for_the_render_alone() {
        assert_eq!(rendering_in(Some(&vienna()), input_zone), Some(vienna()));
        assert_eq!(input_zone(), None);
    }

    #[test]
    fn a_nested_render_keeps_its_own_zone_and_restores_the_outer_one() {
        let (inner, outer) = rendering_in(Some(&vienna()), || (rendering_in(None, input_zone), input_zone()));

        assert_eq!((inner, outer), (None, Some(vienna())));
    }

    #[test]
    fn a_render_that_panics_leaves_no_zone_set() {
        let unwound = panic::catch_unwind(|| rendering_in::<()>(Some(&vienna()), || panic!("the render unwinds")));

        assert!(unwound.is_err());
        assert_eq!(input_zone(), None);
    }
}

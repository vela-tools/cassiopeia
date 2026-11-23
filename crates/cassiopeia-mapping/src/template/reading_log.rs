//! What the reading filters left behind while Tera rendered one template.
//!
//! A reading filter refuses a value the way its transformation does, and leaves out the nulls its
//! transformation leaves out, so the run reports both under the reader's own codes. Tera gives a
//! filter no way to say either: it re-raises a filter's error as the error's text, dropping the
//! error itself, and hands a filter no state of the render it runs in. So a reading filter writes
//! both into a log the resolver opens on the rendering thread for exactly one render, and the
//! resolver reads the log back as soon as Tera returns. Nothing else reads or writes the log, and
//! no log is left open between renders, so one template's readings never reach another's.

use crate::reading::value_refusal::ValueRefusal;
use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
use std::cell::RefCell;

/// What the reading filters of one render left behind.
#[derive(Debug, Default)]
pub(crate) struct ReadingLog {
    /// The nulls the reading filters left out of the values they read.
    pub(crate) omitted: OmittedNulls,
    /// The value a reading filter refused, which failed the render.
    pub(crate) refusal: Option<ValueRefusal>,
}

thread_local! {
    /// The log of the render running on this thread, when the resolver is running one.
    static OPEN: RefCell<Option<ReadingLog>> = const { RefCell::new(None) };
}

/// Runs `render` with a fresh log open on this thread, and returns what it returned with what the
/// reading filters it ran left in the log.
///
/// The log open before is restored afterwards, so the call nests, although no filter renders a
/// template of its own. It is restored even when `render` panics, so a caught panic leaves no log
/// open for a later reading outside a render to write into.
pub(crate) fn during<T>(render: impl FnOnce() -> T) -> (T, ReadingLog) {
    let outer = OuterLog(OPEN.replace(Some(ReadingLog::default())));
    let rendered = render();
    let log = OPEN.take().unwrap_or_default();
    drop(outer);

    (rendered, log)
}

/// The log that was open on this thread before [`during`] opened its own, put back when this is
/// dropped, whether the render returned or unwound.
struct OuterLog(Option<ReadingLog>);

// Restoring the outer log is cleanup that must run on unwinding too, which only `Drop` does.
impl Drop for OuterLog {
    fn drop(&mut self) {
        OPEN.set(self.0.take());
    }
}

/// Counts the nulls a reading filter left out in the log open on this thread.
///
/// With no log open, Tera is rendering outside the resolver, which reports nothing, so there is
/// nowhere to count them.
pub(crate) fn count(omitted: OmittedNulls) {
    OPEN.with_borrow_mut(|log| {
        if let Some(log) = log {
            log.omitted += omitted;
        }
    });
}

/// Records the value a reading filter refused in the log open on this thread.
///
/// The filter's error stops the render at once, so the first refusal is the one that failed it.
pub(crate) fn refuse(refusal: ValueRefusal) {
    OPEN.with_borrow_mut(|log| {
        if let Some(log) = log
            && log.refusal.is_none()
        {
            log.refusal = Some(refusal);
        }
    });
}

#[cfg(test)]
mod tests {
    use crate::{
        reading::{required_value::RequiredValue, value_refusal::ValueRefusal},
        template::reading_log::{OPEN, count, during, refuse},
    };
    use cassiopeia_ngsi_ld::value::omitted_nulls::OmittedNulls;
    use pretty_assertions::assert_eq;
    use std::panic;

    /// One null array item.
    const ONE_ITEM: OmittedNulls = OmittedNulls {
        array_items: 1,
        object_members: 0,
    };

    #[test]
    fn the_log_holds_what_the_filters_left_during_the_render() {
        let (rendered, log) = during(|| {
            count(ONE_ITEM);
            count(ONE_ITEM);
            refuse(ValueRefusal::unusable(RequiredValue::Integer, "x"));
            refuse(ValueRefusal::unusable(RequiredValue::Integer, "y"));
            "rendered"
        });

        assert_eq!(rendered, "rendered");
        assert_eq!(log.omitted.array_items, 2);
        assert_eq!(log.refusal, Some(ValueRefusal::unusable(RequiredValue::Integer, "x")));
    }

    #[test]
    fn a_fresh_log_is_opened_for_each_render() {
        let _ = during(|| count(ONE_ITEM));
        let ((), log) = during(|| {});

        assert!(log.omitted.is_empty());
        assert_eq!(log.refusal, None);
    }

    #[test]
    fn a_nested_render_keeps_its_own_log_and_restores_the_outer_one() {
        let (inner, outer) = during(|| {
            count(ONE_ITEM);
            let ((), inner) = during(|| refuse(ValueRefusal::unusable(RequiredValue::Boolean, "maybe")));
            count(ONE_ITEM);
            inner
        });

        assert!(inner.omitted.is_empty());
        assert!(inner.refusal.is_some());
        assert_eq!(outer.omitted.array_items, 2);
        assert_eq!(outer.refusal, None);
    }

    #[test]
    fn a_render_that_panics_leaves_no_log_open() {
        let unwound = panic::catch_unwind(|| during::<()>(|| panic!("the render unwinds")));

        assert!(unwound.is_err());
        assert!(OPEN.with_borrow(Option::is_none));
    }

    #[test]
    fn nothing_is_logged_outside_a_render() {
        count(ONE_ITEM);
        refuse(ValueRefusal::unusable(RequiredValue::Integer, "x"));
        let ((), log) = during(|| {});

        assert!(log.omitted.is_empty());
        assert_eq!(log.refusal, None);
    }
}

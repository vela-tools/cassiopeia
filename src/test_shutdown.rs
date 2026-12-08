//! The shutdown flag the command tests run under.

use std::sync::atomic::AtomicBool;

/// A shutdown flag that is never raised, so every command a test runs runs to its end.
pub(crate) static RUNNING: AtomicBool = AtomicBool::new(false);

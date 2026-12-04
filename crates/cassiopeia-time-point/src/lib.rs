//! The window of a read that resumes, whatever its input.
//!
//! A read that resumes starts each stream it has a position for a lookback behind that stream's
//! high-water mark, and each other stream at a point in time its settings state: an instant, or a
//! span before the start of the cycle. A cursor reset names its target the same way. This crate
//! holds those points in time, the lookback and its limit of seven days, the rule that reaches back
//! from an instant by a span, and the text an instant is written in wherever a read writes one.
//!
//! This crate knows no input. Each input states its own default lookback, and its own default initial
//! point or none.

pub mod initial_point;
pub mod instant_text;
pub mod lookback;
pub mod reach_back;
pub mod time_point;

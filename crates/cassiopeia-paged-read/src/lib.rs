//! The settings of a read made page by page, whatever its input.
//!
//! A read that a server answers page by page follows each next page the server links, up to a limit,
//! and may wait between two consecutive requests to spare the server a burst. This crate holds that
//! limit and that wait, each with its range.
//!
//! This crate knows no input. How many entries one page holds belongs to each input's API, so the page
//! size is not here.

pub mod page_limit;
pub mod request_delay;

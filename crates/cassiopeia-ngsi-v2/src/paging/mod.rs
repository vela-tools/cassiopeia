//! How a read of a broker pages: where a request starts, the page a broker answers with, and the
//! rule for what follows a page, a pure function of the page, its size and where it started.

pub mod entity_page;
pub mod json_kind;
pub mod page_end;
pub mod page_position;

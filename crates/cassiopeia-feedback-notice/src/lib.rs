//! The occasional notice that invites people to tell the maintainers how they use Cassiopeia.
//!
//! Nothing here sends anything anywhere. A notice is local text, and the only state is one small
//! file on the user's machine that records how many runs have completed, when a notice was last
//! shown, and whether notices are turned off.
//!
//! This crate owns the decision and nothing around it: it neither prints nor reads the process
//! environment. The command line gathers the environment into a [`NoticeEnvironment`], asks
//! [`decide`] whether a notice is due, and renders the [`Notice`] it gets back.
//!
//! One concept per module: [`catalogue`] the messages in the order they are shown, [`trailer`] the
//! lines that name where to reply, [`notice`] the pair chosen for one showing, [`schedule`] how
//! often notices may appear, [`run_count`] and [`notice_count`] what it counts, [`state`] and
//! [`state_file`] the local bookkeeping,
//! [`locked_state_file`] the lock every write of it goes through, [`environment`] the facts about
//! the process the decision depends on, and [`decision`] the decision itself.
//!
//! [`NoticeEnvironment`]: environment::NoticeEnvironment
//! [`decide`]: decision::decide
//! [`Notice`]: notice::Notice

pub mod catalogue;
pub mod decision;
pub mod environment;
pub mod error;
pub mod locked_state_file;
pub mod message;
pub mod notice;
pub mod notice_count;
pub mod preference;
pub mod run_count;
pub mod schedule;
pub mod state;
pub mod state_file;
pub mod suppression;
pub mod theme;
pub mod trailer;

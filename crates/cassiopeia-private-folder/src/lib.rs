//! Temporary folders that only the user running Cassiopeia can open.
//!
//! A run keeps source data and what it makes of it on disk for a while: its downloads, the members of
//! a zipped Shapefile, downloaded validation schemas and the disk-backed resolver stores. The system
//! temporary folder they go in is often shared between users, as `/tmp` is on most Linux systems, so
//! every folder for them is created here, closed to every other user.

pub mod private_folder;

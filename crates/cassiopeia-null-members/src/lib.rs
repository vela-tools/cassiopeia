//! Served JSON values as a record holds them.
//!
//! A server may send `null` for a value or for a member of one. NGSI-LD admits no `null` (ETSI GS
//! CIM 009 v1.9.1 clause 4.5.0), and a template that reads an absent member resolves to nothing, so
//! a record leaves each such `null` out. Every reading of a served value into a record, of whatever
//! format, applies the one rule here.

pub mod null_members;

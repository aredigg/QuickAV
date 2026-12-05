//! Domain model shared by every QuickShow server crate.
//!
//! This crate holds the value types the rest of the server speaks in — media items, tracks,
//! codec strings, client capabilities and playability — plus [`build_info`], the single source
//! of the product name and version. It performs no I/O, so everything in it is deterministic
//! and unit-testable.

pub mod build_info;

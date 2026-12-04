//! Penpot's file format: reading `.penpot` archives as a [`Document`], and
//! writing compiled `.kaku` drawings as `.penpot` archives that import into
//! Penpot (`kaku build`).
//!
//! [`Document`]: crate::document::Document

mod read;
mod write;

pub use read::{from_bytes, open};
pub use write::to_zip;

//! Penpot's file format: reading `.penpot` archives, and writing compiled
//! `.kaku` drawings as `.penpot` archives that import into Penpot.
//!
//! The shapes inside an archive are read into [`crate::model`], the shape
//! model the renderer, `lint`, `describe` and the Figma export work on.

mod read;
mod write;

pub use read::{Archive, FileInfo, PageInfo};
pub use write::to_zip;

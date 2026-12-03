//! kaku: render `.penpot` files, and write, check and render `.kaku`
//! drawings.
//!
//! The `kaku` command line (`src/main.rs`, `src/cli/`) is a thin layer over
//! these modules:
//!
//! - [`kaku`]: the `.kaku` format: parsing, compiling to Penpot shapes,
//!   design tokens, writing `.penpot` archives.
//! - [`archive`] and [`model`]: reading `.penpot` archives and their shapes.
//! - [`render`] and [`export`]: shapes to SVG, then to PNG, JPEG, WebP or PDF,
//!   with [`fonts`] for finding and measuring fonts.
//! - [`lint`], [`describe`] and [`view`]: checking a drawing, describing it
//!   as text, and mapping images back to layers.
//! - [`figma`]: the JSON the Figma plugin (`figma/`) imports.

pub mod archive;
pub mod describe;
pub mod diag;
pub mod export;
pub mod figma;
pub mod fonts;
pub mod geom;
pub mod kaku;
pub mod lint;
pub mod model;
pub mod render;
pub mod view;
pub mod xml;

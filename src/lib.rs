//! kaku: write, check and render `.kaku` drawings, and take them to Penpot
//! and Figma.
//!
//! The `kaku` command line (`src/main.rs`, `src/cli/`) is a thin layer over
//! these modules:
//!
//! - [`kaku`]: the `.kaku` format: parsing, design tokens, and compiling a
//!   drawing to shapes.
//! - [`model`]: the shapes everything below works on. They follow Penpot's
//!   shape model field for field, so compiled drawings and `.penpot` files
//!   go through the same code.
//! - [`render`] and [`export`]: shapes to SVG, then to PNG, JPEG, WebP or PDF,
//!   with [`fonts`] for finding and measuring fonts.
//! - [`lint`], [`describe`] and [`view`]: checking a drawing, describing it
//!   as text, and mapping images back to layers.
//! - Other design tools: [`penpot`] reads and writes `.penpot` files, and
//!   [`figma`] writes the JSON the Figma plugin (`figma/`) imports.

pub mod describe;
pub mod diag;
pub mod export;
pub mod figma;
pub mod fonts;
pub mod geom;
pub mod kaku;
pub mod lint;
pub mod model;
pub mod penpot;
pub mod render;
pub mod view;
pub mod xml;

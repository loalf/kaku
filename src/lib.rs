//! kaku: write, check and render `.kaku` drawings.
//!
//! The `kaku` command line (`src/main.rs`, `src/cli/`) is a thin layer over
//! these modules:
//!
//! - [`kaku`]: the `.kaku` format: parsing, design tokens, and compiling a
//!   drawing to shapes.
//! - [`document`] and [`model`]: a drawing's pages and the shapes on them,
//!   which everything below works on. A compiled drawing becomes a
//!   [`document::Document`] in memory. The shapes follow Penpot's shape
//!   model, the parts of it kaku needs.
//! - [`open`]: a `.kaku` drawing to work on, compiled, with the fonts its
//!   text needs.
//! - [`picture`]: a page or board of it as an image, with the map of its
//!   layers, and the pages and boards there are to pick from.
//! - [`serve`]: a drawing's preview on 127.0.0.1, redrawn when its file
//!   changes, for `kaku serve` and kaku-viewer.
//! - [`render`] and [`export`]: shapes to SVG, then to PNG, JPEG, WebP or PDF,
//!   with [`fonts`] for finding and measuring fonts.
//! - [`lint`], [`describe`] and [`view`]: checking a drawing, describing it
//!   as text, and mapping images back to layers; [`stats`]: how a drawing
//!   is built (tokens, components, layouts, styles), in counts;
//!   [`handoff`]: what its `note`, `on` and `when` lines say, screen by
//!   screen, for whoever builds it.
//! - [`help`]: the format docs, built in, found by topic for `kaku help`.

pub mod describe;
pub mod diag;
pub mod document;
pub mod export;
pub mod fonts;
pub mod geom;
pub mod handoff;
pub mod help;
pub mod kaku;
pub mod lint;
pub mod model;
pub mod open;
pub mod picture;
pub mod render;
pub mod serve;
pub mod stats;
pub mod token_list;
pub mod view;
pub mod xml;

//! `.kaku`: a compact text format for drawings.
//!
//! The format is meant to be written by people and language models: one line
//! per shape, indentation for nesting, palette names for colours. The
//! compiler turns a drawing into shapes of the [`crate::model`] shape model,
//! deriving every value the format leaves out (ids, bounding boxes,
//! transforms, text box sizes). See `docs/spec.md`.

mod compile;
mod document;
mod lex;
mod parse;
pub mod pathd;
pub mod tokens;

pub(crate) use compile::make_id;
pub use compile::{Built, BuiltMedia, BuiltPage, Ctx, Origin, compile, text_fonts};
pub use parse::parse;

#[cfg(test)]
pub(crate) use compile::tests as tests_support;

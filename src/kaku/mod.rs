//! `.kaku`: a compact text format for drawings, compiled to `.penpot`.
//!
//! The format is meant to be written by people and language models: one line
//! per shape, indentation for nesting, palette names for colours. The
//! compiler derives everything Penpot stores redundantly. See `docs/kaku.md`.

mod compile;
mod lex;
mod parse;
pub mod pathd;
pub mod tokens;
mod write;

pub use compile::{Ctx, Origin, compile, text_fonts};
pub use parse::parse;
pub use write::to_zip;

#[cfg(test)]
pub(crate) use compile::tests as tests_support;

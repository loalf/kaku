//! A document: the pages of a drawing, with the media, components and
//! design tokens they use, whatever it was read from.
//!
//! Rendering, `lint`, `describe` and the Figma export all take a
//! [`Document`]. A compiled `.kaku` drawing gives one directly
//! ([`crate::kaku::Built::into_document`]), and a `.penpot` file gives one
//! through [`crate::penpot::open`]. Each kind of source implements
//! [`Source`].

use std::collections::HashSet;

use anyhow::{Result, bail};
use serde_json::Value;

use crate::model::Page;

/// A page, before its shapes are loaded.
#[derive(Debug, Clone)]
pub struct PageInfo {
    pub id: String,
    pub name: String,
    pub index: i64,
    pub background: Option<String>,
    pub file_id: String,
}

/// A file in the document, with its pages in order. A compiled drawing is
/// one file; a `.penpot` archive can hold several.
#[derive(Debug, Clone)]
pub struct FileInfo {
    pub id: String,
    pub name: String,
    pub pages: Vec<PageInfo>,
}

/// Where a document's contents come from.
pub trait Source {
    /// The shapes of a page listed in the document.
    fn load_page(&self, info: &PageInfo) -> Result<Page>;
    /// The ids of the components that are variants.
    fn variant_components(&self) -> HashSet<String>;
    /// The design tokens of the first file, if it has any.
    fn tokens(&self) -> Option<Value>;
    /// A media id, as shapes refer to it, resolved to its bytes and mime
    /// type.
    fn media_bytes(&self, media_id: &str) -> Option<(Vec<u8>, String)>;
}

pub struct Document {
    pub files: Vec<FileInfo>,
    source: Box<dyn Source>,
}

impl Document {
    pub fn new(files: Vec<FileInfo>, source: Box<dyn Source>) -> Document {
        Document { files, source }
    }

    /// The name of the first file, if it has one.
    pub fn name(&self) -> Option<&str> {
        self.files
            .first()
            .map(|f| f.name.as_str())
            .filter(|n| !n.is_empty())
    }

    pub fn pages(&self) -> impl Iterator<Item = &PageInfo> {
        self.files.iter().flat_map(|f| f.pages.iter())
    }

    /// The page with this id (any case) or exact name, which must be the
    /// only one with it.
    pub fn find_page(&self, sel: &str) -> Result<&PageInfo> {
        let found: Vec<&PageInfo> = self
            .pages()
            .filter(|p| p.id.eq_ignore_ascii_case(sel) || p.name == sel)
            .collect();
        match found.len() {
            0 => bail!("no page with id or name '{sel}' (use --list to see them)"),
            1 => Ok(found[0]),
            _ => bail!(
                "several pages are named '{sel}'; use the page id instead:\n{}",
                found
                    .iter()
                    .map(|p| format!("  {}  {}", p.id, p.name))
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        }
    }

    pub fn load_page(&self, info: &PageInfo) -> Result<Page> {
        self.source.load_page(info)
    }

    /// Every page, loaded.
    pub fn load_pages(&self) -> Result<Vec<Page>> {
        self.pages().map(|info| self.load_page(info)).collect()
    }

    /// The ids of the components that are variants, in every file.
    pub fn variant_components(&self) -> HashSet<String> {
        self.source.variant_components()
    }

    /// The design tokens of the first file, if it has any.
    pub fn tokens(&self) -> Option<Value> {
        self.source.tokens()
    }

    /// Resolve a media id (as referenced by shapes) to its bytes and mime
    /// type.
    pub fn media_bytes(&self, media_id: &str) -> Option<(Vec<u8>, String)> {
        self.source.media_bytes(media_id)
    }
}

//! A compiled drawing as a [`Document`], read straight from memory.

use std::collections::{HashMap, HashSet};

use anyhow::{Result, anyhow};
use serde_json::Value;

use super::compile::{Built, BuiltPage};
use crate::document::{Document, FileInfo, PageInfo, Source};
use crate::model::{MediaRef, Page, Shape};

struct Compiled {
    /// Kept as the compiler's JSON and read into shapes when loaded: a
    /// render loads one page of many.
    pages: Vec<BuiltPage>,
    variants: HashSet<String>,
    tokens: Option<Value>,
    /// media id -> storage id
    media: HashMap<String, String>,
    /// storage id -> (bytes, mime type)
    objects: HashMap<String, (Vec<u8>, String)>,
}

impl Built {
    /// The drawing as a document, to render, lint, describe or export. Its
    /// `origins` and `notes` are left out: take them first if they are
    /// needed.
    pub fn into_document(self) -> Document {
        let infos = self
            .pages
            .iter()
            .enumerate()
            .map(|(index, built)| PageInfo {
                id: built.id.clone(),
                name: built.name.clone(),
                index: index as i64,
                background: built.background.clone(),
                file_id: self.file_id.clone(),
            })
            .collect();

        let variants = self
            .components
            .iter()
            .filter(|c| c.get("variantId").is_some_and(|v| !v.is_null()))
            .filter_map(|c| c.get("id").and_then(Value::as_str).map(str::to_string))
            .collect();

        let mut media = HashMap::new();
        let mut objects = HashMap::new();
        for m in self.media {
            let Ok(r) = serde_json::from_value::<MediaRef>(m.media) else {
                continue;
            };
            let mime = r
                .mtype
                .unwrap_or_else(|| "application/octet-stream".to_string());
            media.insert(r.id, m.storage_id.clone());
            objects.insert(m.storage_id, (m.bytes, mime));
        }

        let files = vec![FileInfo {
            id: self.file_id,
            name: self.file_name,
            pages: infos,
        }];
        let source = Compiled {
            pages: self.pages,
            variants,
            tokens: self.tokens,
            media,
            objects,
        };
        Document::new(files, Box::new(source))
    }
}

impl Source for Compiled {
    fn load_page(&self, info: &PageInfo) -> Result<Page> {
        let built = self
            .pages
            .iter()
            .find(|p| p.id == info.id)
            .ok_or_else(|| anyhow!("no page '{}'", info.name))?;
        let mut objects = HashMap::new();
        for value in &built.shapes {
            match Shape::from_json_ref(value) {
                Ok(shape) => {
                    objects.insert(shape.id.clone(), shape);
                }
                Err(e) => eprintln!("warning: skipping unreadable shape: {e}"),
            }
        }
        if objects.is_empty() {
            return Err(anyhow!("page '{}' has no shapes", info.name));
        }
        Ok(Page {
            id: built.id.clone(),
            name: built.name.clone(),
            background: built.background.clone(),
            objects,
        })
    }

    fn variant_components(&self) -> HashSet<String> {
        self.variants.clone()
    }

    fn tokens(&self) -> Option<Value> {
        self.tokens.clone()
    }

    fn media_bytes(&self, media_id: &str) -> Option<(Vec<u8>, String)> {
        // Shapes refer to the media id; a storage id works too, as it does
        // in `.penpot` files.
        let storage_id = self.media.get(media_id).map_or(media_id, String::as_str);
        self.objects.get(storage_id).cloned()
    }
}

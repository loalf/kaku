//! Reading `.penpot` archives (binfile v3: a ZIP of JSON documents plus media).
//!
//! Layout:
//! ```text
//! manifest.json
//! files/<file-id>.json
//! files/<file-id>/pages/<page-id>.json
//! files/<file-id>/pages/<page-id>/<shape-id>.json
//! files/<file-id>/media/<media-id>.json
//! objects/<storage-id>.<ext>   (+ objects/<storage-id>.json metadata)
//! ```

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use serde_json::Value;
use zip::ZipArchive;

use crate::model::{MediaRef, Page, Shape, de};

#[derive(Debug, Deserialize)]
struct Manifest {
    #[serde(default)]
    files: Vec<ManifestFile>,
}

#[derive(Debug, Deserialize)]
struct ManifestFile {
    id: String,
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PageHeader {
    #[serde(deserialize_with = "de::string")]
    id: String,
    #[serde(deserialize_with = "de::string")]
    name: String,
    #[serde(deserialize_with = "de::f64")]
    index: f64,
    #[serde(deserialize_with = "de::opt_string")]
    background: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PageInfo {
    pub id: String,
    pub name: String,
    pub index: i64,
    pub background: Option<String>,
    pub file_id: String,
}

#[derive(Debug, Clone)]
pub struct FileInfo {
    pub id: String,
    pub name: String,
    pub pages: Vec<PageInfo>,
}

trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

pub struct Archive {
    zip: RefCell<ZipArchive<Box<dyn ReadSeek>>>,
    names: Vec<String>,
    pub files: Vec<FileInfo>,
    media: HashMap<String, MediaRef>,
    /// storage object id -> zip entry name of the binary blob
    objects: HashMap<String, String>,
}

impl Archive {
    pub fn open(path: &Path) -> Result<Archive> {
        let mut magic = [0u8; 4];
        File::open(path)
            .with_context(|| format!("cannot open {}", path.display()))?
            .read_exact(&mut magic)
            .with_context(|| format!("cannot read {}", path.display()))?;
        if magic != *b"PK\x03\x04" {
            if magic[0] == 0x01 && magic[1] == 0x0b {
                bail!(
                    "{} uses the legacy binary .penpot format (v1), which is not supported; \
                     import it into a recent Penpot and export it again",
                    path.display()
                );
            }
            bail!(
                "{} is not a .penpot file (expected a ZIP archive)",
                path.display()
            );
        }

        let file = File::open(path)?;
        Self::from_reader(Box::new(BufReader::new(file)))
            .with_context(|| format!("cannot read {}", path.display()))
    }

    /// Open an archive held in memory (e.g. one just built from a .kaku file).
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Archive> {
        Self::from_reader(Box::new(Cursor::new(bytes)))
    }

    fn from_reader(reader: Box<dyn ReadSeek>) -> Result<Archive> {
        let zip = ZipArchive::new(reader).context("not a valid ZIP archive")?;
        let names: Vec<String> = zip
            .file_names()
            .filter_map(|n| n.ok().map(|n| n.to_string()))
            .collect();
        let mut archive = Archive {
            zip: RefCell::new(zip),
            names,
            files: Vec::new(),
            media: HashMap::new(),
            objects: HashMap::new(),
        };
        archive.index()?;
        Ok(archive)
    }

    fn read_bytes(&self, name: &str) -> Result<Vec<u8>> {
        let mut zip = self.zip.borrow_mut();
        let mut entry = zip
            .by_name(name)
            .with_context(|| format!("missing entry {name}"))?;
        let mut buf = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut buf)?;
        Ok(buf)
    }

    fn read_json(&self, name: &str) -> Result<Value> {
        let bytes = self.read_bytes(name)?;
        serde_json::from_slice(&bytes).with_context(|| format!("invalid JSON in {name}"))
    }

    fn index(&mut self) -> Result<()> {
        let manifest: Manifest = serde_json::from_value(
            self.read_json("manifest.json")
                .context("not a v3 .penpot archive (manifest.json missing)")?,
        )
        .context("invalid manifest.json")?;
        if manifest.files.is_empty() {
            bail!("the archive does not contain any file");
        }

        for mf in &manifest.files {
            let prefix = format!("files/{}/pages/", mf.id);
            let mut pages = Vec::new();
            for name in &self.names {
                let Some(rest) = name.strip_prefix(&prefix) else {
                    continue;
                };
                if rest.contains('/') || !rest.ends_with(".json") {
                    continue;
                }
                let header: PageHeader = serde_json::from_value(self.read_json(name)?)
                    .with_context(|| format!("invalid page header {name}"))?;
                pages.push(PageInfo {
                    id: header.id,
                    name: header.name,
                    index: header.index as i64,
                    background: header.background,
                    file_id: mf.id.clone(),
                });
            }
            pages.sort_by_key(|p| p.index);

            let name = if mf.name.is_empty() {
                self.read_json(&format!("files/{}.json", mf.id))
                    .ok()
                    .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(str::to_string))
                    .unwrap_or_default()
            } else {
                mf.name.clone()
            };
            self.files.push(FileInfo {
                id: mf.id.clone(),
                name,
                pages,
            });
        }

        let mut media = HashMap::new();
        let mut objects = HashMap::new();
        for name in &self.names {
            if let Some(rest) = name.strip_prefix("objects/") {
                if let Some((id, ext)) = rest.rsplit_once('.')
                    && ext != "json"
                    && !id.contains('/')
                {
                    objects.insert(id.to_string(), name.clone());
                }
            } else if name.starts_with("files/")
                && name.contains("/media/")
                && name.ends_with(".json")
                && let Ok(m) = serde_json::from_value::<MediaRef>(self.read_json(name)?)
            {
                media.insert(m.id.clone(), m);
            }
        }
        self.media = media;
        self.objects = objects;
        Ok(())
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
        let prefix = format!("files/{}/pages/{}/", info.file_id, info.id);
        let mut objects = HashMap::new();
        for name in &self.names {
            let Some(rest) = name.strip_prefix(&prefix) else {
                continue;
            };
            if rest.contains('/') || !rest.ends_with(".json") {
                continue;
            }
            let value = self.read_json(name)?;
            match Shape::from_json(value) {
                Ok(shape) => {
                    objects.insert(shape.id.clone(), shape);
                }
                Err(e) => eprintln!("warning: skipping unreadable shape {name}: {e}"),
            }
        }
        if objects.is_empty() {
            return Err(anyhow!("page '{}' has no shapes", info.name));
        }
        Ok(Page {
            id: info.id.clone(),
            name: info.name.clone(),
            background: info.background.clone(),
            objects,
        })
    }

    /// The ids of the components that are variants (their record has a
    /// `variantId`), in every file.
    pub fn variant_components(&self) -> std::collections::HashSet<String> {
        let mut out = std::collections::HashSet::new();
        for f in &self.files {
            let prefix = format!("files/{}/components/", f.id);
            for name in &self.names {
                let Some(rest) = name.strip_prefix(&prefix) else {
                    continue;
                };
                if rest.contains('/') || !rest.ends_with(".json") {
                    continue;
                }
                if let Ok(v) = self.read_json(name)
                    && v.get("variantId").is_some_and(|v| !v.is_null())
                    && let Some(id) = v.get("id").and_then(|i| i.as_str())
                {
                    out.insert(id.to_string());
                }
            }
        }
        out
    }

    /// The design tokens of the first file (`tokens.json`), if it has any.
    pub fn tokens(&self) -> Option<Value> {
        let file = self.files.first()?;
        let name = format!("files/{}/tokens.json", file.id);
        if !self.names.contains(&name) {
            return None;
        }
        self.read_json(&name).ok()
    }

    /// Resolve a file media id (as referenced by shapes) to its bytes and mime type.
    pub fn media_bytes(&self, media_id: &str) -> Option<(Vec<u8>, String)> {
        let (storage_id, mtype) = match self.media.get(media_id) {
            Some(m) => (m.media_id.clone()?, m.mtype.clone()),
            // Some exports reference the storage object directly.
            None => (media_id.to_string(), None),
        };
        let entry = self.objects.get(&storage_id)?;
        let bytes = self.read_bytes(entry).ok()?;
        let mtype = mtype.unwrap_or_else(|| sniff_mime(&bytes, entry));
        Some((bytes, mtype))
    }
}

fn sniff_mime(bytes: &[u8], name: &str) -> String {
    let m = if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else if bytes.len() > 12 && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else if name.ends_with(".svg") {
        "image/svg+xml"
    } else {
        "application/octet-stream"
    };
    m.to_string()
}

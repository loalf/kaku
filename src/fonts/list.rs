//! The fonts a drawing could use, as the Tokens drawer's font picker lists
//! them, in the order kaku looks for a family: the font folders, Google
//! Fonts (those already in the cache first when offline), then the fonts
//! installed on this computer. A sample of a family for the picker to show
//! it in its own face, and a Google family copied into the drawing's
//! `fonts` folder, so that it travels with the drawing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use resvg::usvg::fontdb;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    Variant, cached_files, default_cache_dir, download, google_catalog, http_get, now,
    read_catalog, slug, write_atomic, write_catalog,
};

/// How long the Google Fonts catalogue is kept before it is asked for again.
const CATALOGUE_FOR: u64 = 24 * 60 * 60;
const CATALOGUE_URL: &str = "https://fonts.google.com/metadata/fonts";
/// A sample bigger than this is not sent to the picker: it shows the family
/// in the editor's font instead.
const MAX_SAMPLE: u64 = 2 * 1024 * 1024;

/// A family of Google Fonts, as the picker needs it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoogleFamily {
    pub family: String,
    /// Sans Serif, Serif, Display, Handwriting or Monospace.
    pub category: String,
    /// Its upright weights.
    pub weights: Vec<u16>,
    /// Its rank: 1 is the most used.
    pub popularity: u32,
}

#[derive(Serialize, Deserialize)]
struct Catalogue {
    fetched: u64,
    families: Vec<GoogleFamily>,
}

/// The Google Fonts catalogue, from `fonts.google.com/metadata/fonts`, kept
/// in the cache for a day. Offline (or when the request fails) the last one
/// kept is used, however old, with the reason it couldn't be renewed.
pub fn google_catalogue(
    cache: Option<&Path>,
    download: bool,
) -> (Option<Vec<GoogleFamily>>, Option<String>) {
    let dir = cache.map_or_else(default_cache_dir, Path::to_path_buf);
    let path = dir.join("google-fonts.json");
    let kept: Option<Catalogue> = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok());
    if let Some(c) = &kept
        && now().saturating_sub(c.fetched) < CATALOGUE_FOR
    {
        return (Some(c.families.clone()), None);
    }
    if !download {
        let why = "font downloads are off".to_string();
        return (kept.map(|c| c.families), Some(why));
    }
    match fetch_catalogue() {
        Ok(families) => {
            let c = Catalogue {
                fetched: now(),
                families,
            };
            if let Ok(bytes) = serde_json::to_vec(&c) {
                write_atomic(&path, &bytes).ok();
            }
            (Some(c.families), None)
        }
        Err(e) => (
            kept.map(|c| c.families),
            Some(format!("can't reach Google Fonts: {}", root_cause(&e))),
        ),
    }
}

fn root_cause(e: &anyhow::Error) -> String {
    e.chain()
        .last()
        .map_or_else(|| e.to_string(), ToString::to_string)
}

fn fetch_catalogue() -> Result<Vec<GoogleFamily>> {
    let bytes = http_get(CATALOGUE_URL)?;
    parse_catalogue(&bytes)
}

/// The families of Google Fonts' metadata (whose answer may start with a
/// `)]}'` line that keeps it from being run as script).
fn parse_catalogue(bytes: &[u8]) -> Result<Vec<GoogleFamily>> {
    let text = String::from_utf8_lossy(bytes);
    let json = text.trim_start_matches(")]}'").trim_start();
    let meta: Value = serde_json::from_str(json).context("Google Fonts' catalogue is not JSON")?;
    let list = meta["familyMetadataList"]
        .as_array()
        .ok_or_else(|| anyhow!("Google Fonts' catalogue has no families"))?;
    let mut out: Vec<GoogleFamily> = list
        .iter()
        .filter_map(|f| {
            let family = f["family"].as_str()?.to_string();
            let mut weights: Vec<u16> = f["fonts"]
                .as_object()
                .map(|fonts| fonts.keys().filter_map(|k| k.parse::<u16>().ok()).collect())
                .unwrap_or_default();
            weights.sort_unstable();
            weights.dedup();
            Some(GoogleFamily {
                family,
                category: f["category"].as_str().unwrap_or("").to_string(),
                weights,
                popularity: f["popularity"].as_u64().unwrap_or(u64::from(u32::MAX)) as u32,
            })
        })
        .collect();
    out.sort_by_key(|f| f.popularity);
    Ok(out)
}

/// A family found in files: a font folder's or this computer's.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LocalFamily {
    pub family: String,
    pub weights: Vec<u16>,
}

/// The families in a font database, with their upright weights (a family
/// with italics only lists those).
fn families_of(db: &fontdb::Database) -> Vec<LocalFamily> {
    let mut by: BTreeMap<String, (BTreeSet<u16>, BTreeSet<u16>)> = BTreeMap::new();
    for face in db.faces() {
        let Some((name, _)) = face.families.first() else {
            continue;
        };
        let entry = by.entry(name.clone()).or_default();
        if face.style == fontdb::Style::Normal {
            entry.0.insert(face.weight.0);
        } else {
            entry.1.insert(face.weight.0);
        }
    }
    by.into_iter()
        .map(|(family, (upright, slanted))| LocalFamily {
            family,
            weights: if upright.is_empty() { slanted } else { upright }
                .into_iter()
                .collect(),
        })
        .collect()
}

/// The families in font folders.
pub fn folder_families(dirs: &[PathBuf]) -> Vec<LocalFamily> {
    let mut db = fontdb::Database::new();
    for d in dirs {
        db.load_fonts_dir(d);
    }
    families_of(&db)
}

/// The families installed on this computer.
pub fn system_families() -> Vec<LocalFamily> {
    families_of(&super::system_db())
}

/// The Google families kaku has downloaded into its cache: those it can use
/// offline.
pub fn cached_families(cache: Option<&Path>) -> Vec<String> {
    let dir = cache.map_or_else(default_cache_dir, Path::to_path_buf);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(slug) = name.strip_suffix(".json") else {
            continue;
        };
        if slug == "google-fonts" {
            continue;
        }
        // The family's name, as its files declare it.
        if read_catalog(&dir, slug).is_some_and(|c| !c.sources.is_empty())
            && let Some((_, file)) = cached_files(&dir, slug).into_iter().next()
            && let Ok(data) = std::fs::read(file)
            && let Some(family) = super::declared_families(&data).into_iter().next()
        {
            out.push(family);
        }
    }
    out.sort();
    out
}

/// Where a drawing in `dir` keeps its fonts: its `fonts` folder, or one to
/// make next to it.
pub fn fonts_folder(dir: &Path) -> PathBuf {
    super::project_fonts_dir(dir).unwrap_or_else(|| {
        std::path::absolute(dir)
            .unwrap_or_else(|_| dir.to_path_buf())
            .join("fonts")
    })
}

/// Everything the picker lists, as JSON:
///
/// ```json
/// { "folders": [{"dir": "/…/fonts", "families": [{"family": "Caladea", "weights": [400, 700]}]}],
///   "fontsDir": "/…/fonts",
///   "google": {"families": [{"family": "Inter", "category": "Sans Serif", "weights": [100, …], "popularity": 3}],
///              "error": null},
///   "cached": ["Inter"],
///   "system": [{"family": "DejaVu Serif", "weights": [400, 700]}] }
/// ```
///
/// `google.families` is null when there is no catalogue yet and it can't
/// be fetched; `error` says why it couldn't be renewed.
pub fn list(
    drawing_dir: &Path,
    extra_dirs: &[PathBuf],
    cache: Option<&Path>,
    download: bool,
) -> Value {
    let mut dirs: Vec<PathBuf> = extra_dirs.to_vec();
    if let Some(own) = super::project_fonts_dir(drawing_dir)
        && !dirs.contains(&own)
    {
        dirs.push(own);
    }
    let folders: Vec<Value> = dirs
        .iter()
        .map(|d| json!({ "dir": d.display().to_string(), "families": folder_families(std::slice::from_ref(d)) }))
        .collect();
    let (google, error) = google_catalogue(cache, download);
    json!({
        "folders": folders,
        "fontsDir": fonts_folder(drawing_dir).display().to_string(),
        "google": { "families": google, "error": error },
        "cached": cached_families(cache),
        "system": system_families(),
    })
}

/// A sample of `family` for the picker to show its name in it: the
/// regular file from a font folder or the cache, else Google Fonts' file
/// of just the letters of `text`, kept in the cache. With its MIME type.
pub fn sample(
    family: &str,
    text: &str,
    dirs: &[PathBuf],
    cache: Option<&Path>,
    download: bool,
) -> Result<(Vec<u8>, &'static str)> {
    // A folder's font: its file nearest to 400.
    let mut db = fontdb::Database::new();
    for d in dirs {
        db.load_fonts_dir(d);
    }
    let regular = db
        .faces()
        .filter(|f| {
            f.families
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case(family))
        })
        .min_by_key(|f| (f.style != fontdb::Style::Normal, f.weight.0.abs_diff(400)));
    if let Some(face) = regular
        && let fontdb::Source::File(path) = &face.source
        && std::fs::metadata(path).is_ok_and(|m| m.len() <= MAX_SAMPLE)
    {
        return Ok((std::fs::read(path)?, "font/ttf"));
    }
    let dir = cache.map_or_else(default_cache_dir, Path::to_path_buf);
    let s = slug(family);
    // Downloaded already: the cached file nearest to 400.
    if let Some((_, path)) = cached_files(&dir, &s)
        .into_iter()
        .min_by_key(|(v, _)| (v.italic, v.weight.abs_diff(400)))
        && std::fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_SAMPLE)
    {
        return Ok((std::fs::read(path)?, "font/ttf"));
    }
    let letters: String = {
        let set: BTreeSet<char> = text.chars().filter(|c| !c.is_control()).collect();
        set.into_iter().collect()
    };
    let kept = dir
        .join("samples")
        .join(format!("{s}-{}.ttf", short_hash(&letters)));
    if let Ok(bytes) = std::fs::read(&kept) {
        return Ok((bytes, "font/ttf"));
    }
    if !download {
        bail!("font downloads are off");
    }
    let url = format!(
        "https://fonts.googleapis.com/css2?family={}&text={}",
        family.replace(' ', "+"),
        percent(&letters)
    );
    let css = http_get(&url)?;
    let css = String::from_utf8_lossy(&css);
    let font =
        super::first_font_url(&css).ok_or_else(|| anyhow!("Google Fonts has no {family}"))?;
    let bytes = http_get(&font)?;
    write_atomic(&kept, &bytes).ok();
    Ok((bytes, "font/ttf"))
}

fn short_hash(s: &str) -> String {
    // FNV-1a: a name for the letters, not a checksum.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")[..8].to_string()
}

fn percent(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Copy `family`'s files from Google Fonts into `dest` (the drawing's
/// `fonts` folder), downloading those the cache doesn't have: the drawing
/// then renders the same anywhere, offline too. Without `download`, only
/// what the cache has. The files written.
pub fn copy_into(
    family: &str,
    dest: &Path,
    cache: Option<&Path>,
    download: bool,
) -> Result<Vec<PathBuf>> {
    let dir = cache.map_or_else(default_cache_dir, Path::to_path_buf);
    let s = slug(family);
    let off = || anyhow!("kaku's cache doesn't have all of {family}, and font downloads are off");
    let sources = match read_catalog(&dir, &s).filter(|c| !c.sources.is_empty()) {
        Some(c) => c.sources,
        None if !download => return Err(off()),
        None => {
            let sources = google_catalog(family)?
                .ok_or_else(|| anyhow!("Google Fonts has no family '{family}'"))?;
            write_catalog(&dir, &s, &sources);
            sources
        }
    };
    std::fs::create_dir_all(dest).with_context(|| format!("cannot make {}", dest.display()))?;
    let base: String = family.chars().filter(|c| !c.is_whitespace()).collect();
    let mut written = Vec::new();
    for source in &sources {
        let v: Variant = source.variant();
        let cached = dir.join(v.file_name(&s));
        let data = match std::fs::read(&cached) {
            Ok(d) => d,
            Err(_) if !download => return Err(off()),
            Err(_) => {
                let d = self::download(&source.url, family)?;
                write_atomic(&cached, &d).ok();
                d
            }
        };
        let to = dest.join(format!(
            "{base}-{}{}.ttf",
            v.weight,
            if v.italic { "Italic" } else { "" }
        ));
        std::fs::write(&to, data).with_context(|| format!("cannot write {}", to.display()))?;
        written.push(to);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_keeps_what_the_picker_needs() {
        let meta = br#")]}'
{"familyMetadataList": [
  {"family": "Lora", "category": "Serif", "popularity": 40,
   "fonts": {"400": {}, "400i": {}, "700": {}, "500": {}}},
  {"family": "Inter", "category": "Sans Serif", "popularity": 3,
   "fonts": {"100": {}, "900": {}}}
]}"#;
        let families = parse_catalogue(meta).unwrap();
        assert_eq!(families[0].family, "Inter");
        assert_eq!(
            families[1],
            GoogleFamily {
                family: "Lora".into(),
                category: "Serif".into(),
                weights: vec![400, 500, 700],
                popularity: 40,
            }
        );
        assert!(parse_catalogue(b"<html>").is_err());
    }

    #[test]
    fn a_kept_catalogue_is_used_for_a_day_and_offline() {
        let dir = std::env::temp_dir().join(format!("kaku-catalogue-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // None yet, and no downloads: nothing, and why.
        let (none, why) = google_catalogue(Some(&dir), false);
        assert!(none.is_none());
        assert_eq!(why.as_deref(), Some("font downloads are off"));
        let fam = GoogleFamily {
            family: "Lora".into(),
            category: "Serif".into(),
            weights: vec![400],
            popularity: 1,
        };
        let kept = |fetched| {
            let c = Catalogue {
                fetched,
                families: vec![fam.clone()],
            };
            std::fs::write(
                dir.join("google-fonts.json"),
                serde_json::to_vec(&c).unwrap(),
            )
            .unwrap();
        };
        kept(now());
        assert_eq!(
            google_catalogue(Some(&dir), false),
            (Some(vec![fam.clone()]), None)
        );
        // Old, and no way to renew it: still shown, with the reason.
        kept(now() - 2 * CATALOGUE_FOR);
        let (old, why) = google_catalogue(Some(&dir), false);
        assert_eq!(old, Some(vec![fam]));
        assert!(why.is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn letters_are_sent_as_a_query() {
        assert_eq!(percent("Ab c"), "Ab%20c");
        assert_eq!(short_hash("abc").len(), 8);
        assert_ne!(short_hash("abc"), short_hash("abd"));
    }
}

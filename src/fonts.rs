//! Font resolution.
//!
//! Text in a `.penpot` file references fonts by family name. Files do not
//! embed the font binaries, so they are found, in order, in:
//!
//! 1. the font folders: directories given with `--fonts-dir`, and the
//!    `fonts` folder that goes with the drawing (see [`project_fonts_dir`]),
//! 2. the local cache (`<cache dir>/kaku/fonts`), which holds
//! 3. downloads: Penpot's built-in Source Sans Pro from the Penpot repository,
//!    anything else from Google Fonts,
//! 4. fonts installed on the system.
//!
//! A family is looked up as a whole. The first time it is needed, kaku asks
//! Google Fonts which weights and slants it comes in, and keeps the answer in
//! the cache (`<slug>.json`, its catalog). A text in a weight the family
//! lacks gets the nearest one, by the CSS font-matching rules that the
//! renderer also follows, with a warning. A family Google Fonts doesn't have
//! is remembered for a week, so it costs no request on every run. The files
//! a drawing needs are downloaded in parallel.
//!
//! When none of those has the family, Source Sans Pro (Penpot's default) is
//! used and a warning is printed.
//!
//! Scanning every installed font takes 100 ms or more, so the system fonts
//! are only added to the database when the text to draw has characters no
//! loaded font covers (see [`Fonts::needs_system_fonts`]).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow};

pub mod list;
use resvg::usvg::fontdb;
use serde::{Deserialize, Serialize};

const BUILTIN_FAMILY_ID: &str = "sourcesanspro";
const BUILTIN_FAMILY_NAME: &str = "Source Sans Pro";
const BUILTIN_BASE_URL: &str =
    "https://raw.githubusercontent.com/penpot/penpot/develop/frontend/resources/fonts";
/// Any non-browser user agent makes Google Fonts serve TrueType files.
const USER_AGENT: &str = "kaku/0.1";

/// Built-in variants: (weight, italic, file suffix).
const BUILTIN_VARIANTS: &[(u16, bool, &str)] = &[
    (200, false, "extralight"),
    (200, true, "extralightitalic"),
    (300, false, "light"),
    (300, true, "lightitalic"),
    (400, false, "regular"),
    (400, true, "italic"),
    (600, false, "semibold"),
    (600, true, "semibolditalic"),
    (700, false, "bold"),
    (700, true, "bolditalic"),
    (900, false, "black"),
    (900, true, "blackitalic"),
];

/// Every weight and slant: asked for together, Google Fonts answers with
/// the ones a family has.
const ALL_VARIANTS: &str =
    "100,100i,200,200i,300,300i,400,400i,500,500i,600,600i,700,700i,800,800i,900,900i";

/// How long the cache remembers that Google Fonts doesn't have a family.
const MISSING_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Requests made at once.
const WORKERS: usize = 8;

pub struct FontOptions {
    pub download: bool,
    /// Font folders, searched first: `--fonts-dir` and the drawing's own.
    pub extra_dirs: Vec<PathBuf>,
    pub verbose: bool,
    /// Where downloaded fonts and catalogs are kept; the user's cache folder
    /// when `None`.
    pub cache: Option<PathBuf>,
}

/// A loaded set of fonts plus the mapping from file family names to the
/// family names the font files actually declare.
pub struct Fonts {
    pub db: fontdb::Database,
    /// Font files loaded into `db` (kept for other consumers such as PDF).
    pub files: Vec<PathBuf>,
    aliases: HashMap<String, String>,
    /// Script/emoji fallback families that were loaded.
    fallbacks: Vec<String>,
    /// What `load` was asked for: (family, weight, italic).
    requested: Vec<(String, u16, bool)>,
    /// Families (lowercase) that could not be found anywhere, the system
    /// fonts included.
    unavailable: Vec<String>,
    /// Whether every installed font is in `db` as well.
    pub system_loaded: bool,
    pub warnings: Vec<String>,
    /// Texts already shaped, by face. Text is measured word by word, and
    /// the same words come back in every copy of a component and again when
    /// the compiled drawing is rendered.
    advances: Mutex<HashMap<fontdb::ID, Advances>>,
    /// Whether a face has every printable ASCII character.
    ascii: Mutex<HashMap<fontdb::ID, bool>>,
}

/// Texts shaped with one face: each one's advance in font units, and the
/// face's units per em.
type Advances = HashMap<String, (i64, i32)>;

pub fn parse_weight(w: &str) -> u16 {
    match w.trim() {
        "normal" | "regular" => 400,
        "bold" => 700,
        other => other.parse::<f64>().map(|v| v as u16).unwrap_or(400),
    }
}

fn is_italic(style: &str) -> bool {
    matches!(style.trim(), "italic" | "oblique")
}

fn default_cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("kaku")
        .join("fonts")
}

fn slug(family: &str) -> String {
    family
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

/// The `fonts` folder that goes with a drawing in `dir`: the nearest one in
/// `dir` or a folder above it, up to the root of the repository `dir` is in
/// (the folder with `.git`). Outside a repository, only `dir` itself.
pub fn project_fonts_dir(dir: &Path) -> Option<PathBuf> {
    let dir = dir
        .canonicalize()
        .or_else(|_| std::path::absolute(dir))
        .ok()?;
    let ancestors: Vec<&Path> = dir.ancestors().collect();
    let searched = match ancestors.iter().position(|d| d.join(".git").exists()) {
        Some(root) => &ancestors[..=root],
        None => &ancestors[..1],
    };
    searched
        .iter()
        .map(|d| d.join("fonts"))
        .find(|f| f.is_dir())
}

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into()
    })
}

fn http_get(url: &str) -> Result<Vec<u8>> {
    let mut resp = agent()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .with_context(|| format!("GET {url}"))?;
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_vec()
        .with_context(|| format!("reading {url}"))?;
    Ok(bytes)
}

/// Whether a request failed with a 4xx answer.
fn is_client_error(e: &anyhow::Error) -> bool {
    e.chain().any(|c| {
        matches!(
            c.downcast_ref::<ureq::Error>(),
            Some(ureq::Error::StatusCode(400..=499))
        )
    })
}

fn is_font_data(bytes: &[u8]) -> bool {
    bytes.len() > 4
        && (bytes.starts_with(&[0, 1, 0, 0])
            || bytes.starts_with(b"OTTO")
            || bytes.starts_with(b"true")
            || bytes.starts_with(b"ttcf"))
}

/// Write a file whole or not at all, as other kaku processes (a preview and
/// a lint) may be reading the cache at the same time.
fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        std::fs::remove_file(&tmp).ok();
    })
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A weight and slant of a family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Variant {
    weight: u16,
    italic: bool,
}

impl Variant {
    /// Its file in the cache, e.g. `lato-700i.ttf`.
    fn file_name(self, slug: &str) -> String {
        format!(
            "{slug}-{}{}.ttf",
            self.weight,
            if self.italic { "i" } else { "" }
        )
    }
}

impl std::fmt::Display for Variant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.weight)?;
        if self.italic {
            write!(f, " italic")?;
        }
        Ok(())
    }
}

/// The variant a cache file name stands for: `lato-700i.ttf` is Lato's 700
/// italic. Other families' files (`lato-sans-400.ttf`) give `None`.
fn cached_variant(file_name: &str, slug: &str) -> Option<Variant> {
    let rest = file_name
        .strip_prefix(slug)?
        .strip_prefix('-')?
        .strip_suffix(".ttf")?;
    let (digits, italic) = match rest.strip_suffix('i') {
        Some(d) => (d, true),
        None => (rest, false),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(Variant {
        weight: digits.parse().ok()?,
        italic,
    })
}

/// A family's files in the cache.
fn cached_files(dir: &Path, slug: &str) -> Vec<(Variant, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(Variant, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let v = cached_variant(e.file_name().to_str()?, slug)?;
            Some((v, e.path()))
        })
        .collect();
    out.sort();
    out
}

/// The variant of `have` the CSS font-matching rules pick for `want`: the
/// same slant if there is one, then the same weight, or for a weight up to
/// 500 the nearest lighter one (400 and 500 trying each other first), for a
/// heavier weight the nearest heavier one. It is what fontdb picks, so the
/// variant downloaded is the one drawn.
fn nearest(have: &[Variant], want: Variant) -> Option<Variant> {
    let italic = if have.iter().any(|v| v.italic == want.italic) {
        want.italic
    } else {
        !want.italic
    };
    let weights: Vec<u16> = have
        .iter()
        .filter(|v| v.italic == italic)
        .map(|v| v.weight)
        .collect();
    let w = want.weight;
    let lighter = || weights.iter().copied().filter(|&x| x <= w).max();
    let heavier = || weights.iter().copied().filter(|&x| x >= w).min();
    let weight = if weights.contains(&w) {
        Some(w)
    } else if (400..450).contains(&w) && weights.contains(&500) {
        Some(500)
    } else if (450..=500).contains(&w) && weights.contains(&400) {
        Some(400)
    } else if w <= 500 {
        lighter().or_else(heavier)
    } else {
        heavier().or_else(lighter)
    }?;
    Some(Variant { weight, italic })
}

/// Where to download one variant of a family.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Source {
    weight: u16,
    italic: bool,
    url: String,
}

impl Source {
    fn variant(&self) -> Variant {
        Variant {
            weight: self.weight,
            italic: self.italic,
        }
    }
}

/// What the cache knows of a family (`<slug>.json`): its variants, or, with
/// none, that Google Fonts doesn't have it.
#[derive(Serialize, Deserialize)]
struct Catalog {
    /// When Google Fonts was asked, in seconds since the Unix epoch.
    checked: u64,
    sources: Vec<Source>,
    /// [`CATALOG_VERSION`] when it was written; older catalogs are asked
    /// for again.
    #[serde(default)]
    version: u32,
}

/// Catalogs before version 2 point at files with only Latin characters.
const CATALOG_VERSION: u32 = 2;

fn catalog_path(dir: &Path, slug: &str) -> PathBuf {
    dir.join(format!("{slug}.json"))
}

fn read_catalog(dir: &Path, slug: &str) -> Option<Catalog> {
    let bytes = std::fs::read(catalog_path(dir, slug)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_catalog(dir: &Path, slug: &str, sources: &[Source]) {
    let catalog = Catalog {
        checked: now(),
        sources: sources.to_vec(),
        version: CATALOG_VERSION,
    };
    if let Ok(json) = serde_json::to_vec_pretty(&catalog) {
        write_atomic(&catalog_path(dir, slug), &json).ok();
    }
}

/// Remove a family's cached files that are not among its variants (older
/// kaku saved the closest weight under the name of the one asked for), and
/// those whose address changed since `old` was written: a newer version of
/// the font, or the whole font where only its Latin part was served.
fn prune(dir: &Path, slug: &str, sources: &[Source], old: &[Source]) {
    for (v, path) in cached_files(dir, slug) {
        let keep = sources
            .iter()
            .find(|s| s.variant() == v)
            .is_some_and(|s| !old.iter().any(|o| o.variant() == v && o.url != s.url));
        if !keep {
            std::fs::remove_file(path).ok();
        }
    }
}

fn builtin_sources() -> Vec<Source> {
    BUILTIN_VARIANTS
        .iter()
        .map(|&(weight, italic, suffix)| Source {
            weight,
            italic,
            url: format!("{BUILTIN_BASE_URL}/sourcesanspro-{suffix}.ttf"),
        })
        .collect()
}

/// The variants of a Google Fonts family, or `None` when Google Fonts
/// doesn't have it.
fn google_catalog(family: &str) -> Result<Option<Vec<Source>>> {
    let fam = family.replace(' ', "+");
    // Without `subset=all` Google Fonts serves only a family's Latin
    // characters: a Japanese font without its kana and kanji, Inter
    // without Greek and Cyrillic.
    let url = format!("https://fonts.googleapis.com/css?family={fam}:{ALL_VARIANTS}&subset=all");
    let css = match http_get(&url) {
        Ok(css) => css,
        // A 4xx answer means Google doesn't know the family.
        Err(e) if is_client_error(&e) => return Ok(None),
        Err(e) => return Err(e),
    };
    let faces = parse_font_faces(&String::from_utf8_lossy(&css));
    if faces.is_empty() {
        return Err(anyhow!("no fonts in Google Fonts' answer"));
    }
    // Unknown families can get a generated stand-in (`/l/font?kit=`)
    // instead of an error; real files live under `/s/<family>/`.
    let mut sources: Vec<Source> = faces
        .into_iter()
        .filter(|s| s.url.contains("fonts.gstatic.com/s/"))
        .collect();
    sources.sort_by_key(Source::variant);
    sources.dedup_by_key(|s| s.variant());
    Ok((!sources.is_empty()).then_some(sources))
}

/// The `@font-face` rules of a Google Fonts stylesheet.
fn parse_font_faces(css: &str) -> Vec<Source> {
    css.split("@font-face")
        .skip(1)
        .filter_map(|block| {
            let block = &block[..block.find('}').unwrap_or(block.len())];
            let prop = |name: &str| {
                let at = block.find(name)? + name.len();
                let value = block[at..].trim_start().strip_prefix(':')?;
                Some(value[..value.find(';').unwrap_or(value.len())].trim())
            };
            Some(Source {
                italic: matches!(prop("font-style")?, "italic" | "oblique"),
                weight: prop("font-weight")?.parse().ok()?,
                url: first_font_url(block)?,
            })
        })
        .collect()
}

fn first_font_url(css: &str) -> Option<String> {
    let start = css.find("url(")? + 4;
    let end = css[start..].find(')')? + start;
    Some(
        css[start..end]
            .trim_matches(|c| c == '\'' || c == '"')
            .to_string(),
    )
}

/// Download a font file, checking it is the family asked for.
fn download(url: &str, family: &str) -> Result<Vec<u8>> {
    let data = http_get(url)?;
    if !is_font_data(&data) {
        return Err(anyhow!("{url} is not a font in a supported format"));
    }
    if !family_matches(&data, family) {
        return Err(anyhow!("download returned a different font"));
    }
    Ok(data)
}

/// Family names declared by a font file.
fn declared_families(data: &[u8]) -> Vec<String> {
    let mut db = fontdb::Database::new();
    db.load_font_data(data.to_vec());
    db.faces()
        .flat_map(|f| f.families.iter().map(|(n, _)| n.clone()))
        .collect()
}

fn family_matches(data: &[u8], wanted: &str) -> bool {
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase()
    };
    let w = norm(wanted);
    declared_families(data).iter().any(|n| {
        let n = norm(n);
        !n.is_empty() && (n == w || n.starts_with(&w) || w.starts_with(&n))
    })
}

/// Whether a cached file is there and is the family's. A file that isn't
/// is removed.
fn usable(path: &Path, family: &str) -> bool {
    match std::fs::read(path) {
        Ok(data) if family_matches(&data, family) => true,
        Ok(_) => {
            std::fs::remove_file(path).ok();
            false
        }
        Err(_) => false,
    }
}

/// `f` applied to every item, by up to [`WORKERS`] threads at once.
fn parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    if items.len() < 2 {
        return items.iter().map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let results: Vec<Mutex<Option<R>>> = items.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..WORKERS.min(items.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    let r = f(item);
                    *results[i].lock().unwrap() = Some(r);
                }
            });
        }
    });
    results
        .into_iter()
        .map(|m| m.into_inner().unwrap().expect("every item is done"))
        .collect()
}

/// How a family is found.
enum Lookup {
    /// In the font folders.
    Folders,
    /// Not known yet: Google Fonts is to be asked.
    Ask,
    /// Its variants. `stored` when they come from the cache, whose download
    /// addresses may have gone stale.
    Known { sources: Vec<Source>, stored: bool },
    /// Google Fonts doesn't have it.
    Missing,
    /// It could not be found out: downloads are off, or asking failed.
    Unknown(String),
}

/// A family to load: the variants wanted of it and how it is found.
struct Family {
    /// The names texts use for it (Penpot's default is `sourcesanspro`).
    names: Vec<String>,
    /// The name the font goes by.
    real: String,
    slug: String,
    wanted: Vec<Variant>,
    lookup: Lookup,
    /// Downloads that could not be written to the cache.
    loose: Vec<Vec<u8>>,
    /// Downloads that failed.
    errors: Vec<String>,
}

impl Family {
    /// The variants drawn for the wanted ones, when they are known.
    fn chosen(&self) -> Vec<Source> {
        let Lookup::Known { sources, .. } = &self.lookup else {
            return Vec::new();
        };
        let have: Vec<Variant> = sources.iter().map(Source::variant).collect();
        let mut out: Vec<Source> = Vec::new();
        for w in &self.wanted {
            if let Some(v) = nearest(&have, *w)
                && let Some(s) = sources.iter().find(|s| s.variant() == v)
                && !out.contains(s)
            {
                out.push(s.clone());
            }
        }
        out
    }
}

/// Ask Google Fonts for the variants of the families still to be asked,
/// and remember the answers.
fn ask_google(families: &mut [Family], cache: &Path, opts: &FontOptions) {
    let asked: Vec<usize> = (0..families.len())
        .filter(|&i| matches!(families[i].lookup, Lookup::Ask))
        .collect();
    let names: Vec<String> = asked.iter().map(|&i| families[i].real.clone()).collect();
    let answers = parallel(&names, |name| google_catalog(name));
    for (i, answer) in asked.into_iter().zip(answers) {
        let f = &mut families[i];
        f.lookup = match answer {
            Ok(Some(sources)) => {
                if opts.verbose {
                    let list: Vec<String> =
                        sources.iter().map(|s| s.variant().to_string()).collect();
                    eprintln!("font {} on Google Fonts: {}", f.real, list.join(", "));
                }
                let old = read_catalog(cache, &f.slug).map(|c| c.sources);
                write_catalog(cache, &f.slug, &sources);
                prune(cache, &f.slug, &sources, old.as_deref().unwrap_or(&[]));
                Lookup::Known {
                    sources,
                    stored: false,
                }
            }
            Ok(None) => {
                write_catalog(cache, &f.slug, &[]);
                Lookup::Missing
            }
            Err(e) => Lookup::Unknown(format!("{e:#}")),
        };
    }
}

/// Download the variants to draw that the cache lacks. Returns the families
/// with a download that failed from an address the cache had kept.
fn download_chosen(families: &mut [Family], cache: &Path, opts: &FontOptions) -> Vec<usize> {
    let mut jobs: Vec<(usize, Source, PathBuf)> = Vec::new();
    for (i, f) in families.iter().enumerate() {
        for s in f.chosen() {
            let path = cache.join(s.variant().file_name(&f.slug));
            if !usable(&path, &f.real) {
                jobs.push((i, s, path));
            }
        }
    }
    let fams = &*families;
    let results = parallel(&jobs, |(i, s, _)| download(&s.url, &fams[*i].real));
    let mut stale = Vec::new();
    for ((i, s, path), result) in jobs.into_iter().zip(results) {
        let f = &mut families[i];
        match result {
            Ok(data) => {
                if opts.verbose {
                    eprintln!("downloaded font {} {}", f.real, s.variant());
                }
                if write_atomic(&path, &data).is_err() {
                    f.loose.push(data);
                }
            }
            Err(e) => {
                if matches!(f.lookup, Lookup::Known { stored: true, .. }) && !stale.contains(&i) {
                    stale.push(i);
                }
                f.errors.push(format!("{} {}: {e:#}", f.real, s.variant()));
            }
        }
    }
    stale
}

impl Fonts {
    /// Load every font needed for `used` (family, weight, style) triples.
    pub fn load(
        used: &[(String, String, String)],
        fallbacks: &[&str],
        opts: &FontOptions,
    ) -> Fonts {
        let mut fonts = Fonts {
            db: fontdb::Database::new(),
            files: Vec::new(),
            aliases: HashMap::new(),
            fallbacks: Vec::new(),
            requested: Vec::new(),
            unavailable: Vec::new(),
            system_loaded: false,
            warnings: Vec::new(),
            advances: Mutex::default(),
            ascii: Mutex::default(),
        };
        let mut folder_files = Vec::new();
        for dir in &opts.extra_dirs {
            collect_font_files(dir, &mut folder_files);
        }
        for path in folder_files {
            fonts.load_font_file(&path);
            fonts.files.push(path);
        }
        let cache = opts.cache.clone().unwrap_or_else(default_cache_dir);

        let wanted = wanted(used, fallbacks);
        fonts.requested = wanted.clone();

        let mut families = fonts.plan(&wanted, opts, &cache);
        if opts.download {
            ask_google(&mut families, &cache, opts);
            let stale = download_chosen(&mut families, &cache, opts);
            if !stale.is_empty() {
                // The addresses kept in the cache no longer work: ask again.
                for &i in &stale {
                    families[i].lookup = Lookup::Ask;
                    families[i].errors.clear();
                }
                ask_google(&mut families, &cache, opts);
                download_chosen(&mut families, &cache, opts);
            }
        }

        let mut system: Option<fontdb::Database> = None;
        let mut failed: Vec<(String, String)> = Vec::new();
        for f in &families {
            match fonts.add_family(f, &cache, opts, &mut system) {
                Ok(()) => {
                    for e in &f.errors {
                        fonts.warnings.push(format!("could not download font {e}"));
                    }
                }
                Err(e) => {
                    for name in f.names.iter().chain([&f.real]) {
                        fonts.unavailable.push(name.to_lowercase());
                    }
                    let shown = if f
                        .names
                        .iter()
                        .any(|n| n.eq_ignore_ascii_case(BUILTIN_FAMILY_ID))
                    {
                        BUILTIN_FAMILY_ID.to_string()
                    } else {
                        f.names[0].clone()
                    };
                    failed.push((shown, format!("{e:#}")));
                }
            }
        }
        for f in fallbacks {
            if !fonts.unavailable.contains(&f.to_lowercase()) {
                fonts.fallbacks.push(f.to_string());
            }
        }
        failed.sort();
        for (family, why) in failed {
            if family.eq_ignore_ascii_case(BUILTIN_FAMILY_ID) {
                fonts.warnings.push(format!(
                    "could not get Penpot's default font Source Sans Pro ({why}); using a system sans-serif font"
                ));
            } else if why == "not on Google Fonts" {
                fonts.warnings.push(format!(
                    "font '{family}' is not installed and not on Google Fonts; using {BUILTIN_FAMILY_NAME} \
                     instead (put it in a fonts folder next to the drawing, or pass --fonts-dir)"
                ));
            } else {
                fonts.warnings.push(format!(
                    "font '{family}' is not available ({why}); using {BUILTIN_FAMILY_NAME} instead"
                ));
            }
        }

        if fonts.has_family(BUILTIN_FAMILY_NAME) {
            fonts.db.set_sans_serif_family(BUILTIN_FAMILY_NAME);
        } else {
            // Without the default font every text falls back to a system
            // sans-serif, so all system fonts are needed.
            let sys = system.get_or_insert_with(system_db);
            if let Some(name) = ["Helvetica", "Arial", "DejaVu Sans", "Liberation Sans"]
                .iter()
                .find(|n| db_has_family(sys, n))
            {
                fonts.db.set_sans_serif_family(*name);
            }
            for face in sys.faces() {
                fonts.db.push_face_info(face.clone());
            }
            fonts.system_loaded = true;
        }

        fonts.warn_substitutes(used);
        fonts
    }

    /// The families to load, and what is known of each before asking.
    fn plan(
        &self,
        wanted: &[(String, u16, bool)],
        opts: &FontOptions,
        cache: &Path,
    ) -> Vec<Family> {
        let mut families: Vec<Family> = Vec::new();
        for (name, weight, italic) in wanted {
            let variant = Variant {
                weight: *weight,
                italic: *italic,
            };
            let real = if name.eq_ignore_ascii_case(BUILTIN_FAMILY_ID) {
                BUILTIN_FAMILY_NAME
            } else {
                name.as_str()
            };
            if let Some(f) = families
                .iter_mut()
                .find(|f| f.real.eq_ignore_ascii_case(real))
            {
                if !f.names.contains(name) {
                    f.names.push(name.clone());
                }
                f.wanted.push(variant);
                continue;
            }
            let slug = slug(real);
            // The font folders win; Penpot's default comes from Penpot.
            let lookup = if !opts.extra_dirs.is_empty() && self.has_family(real) {
                Lookup::Folders
            } else if real.eq_ignore_ascii_case(BUILTIN_FAMILY_NAME) {
                Lookup::Known {
                    sources: builtin_sources(),
                    stored: false,
                }
            } else {
                match read_catalog(cache, &slug) {
                    // Written before kaku asked for every subset: ask again.
                    Some(c)
                        if !c.sources.is_empty()
                            && c.version < CATALOG_VERSION
                            && opts.download =>
                    {
                        Lookup::Ask
                    }
                    Some(c) if !c.sources.is_empty() => Lookup::Known {
                        sources: c.sources,
                        stored: true,
                    },
                    Some(c) if now().saturating_sub(c.checked) < MISSING_FOR.as_secs() => {
                        Lookup::Missing
                    }
                    _ if opts.download => Lookup::Ask,
                    _ => Lookup::Unknown("not installed and downloads are disabled".into()),
                }
            };
            families.push(Family {
                names: vec![name.clone()],
                real: real.to_string(),
                slug,
                wanted: vec![variant],
                lookup,
                loose: Vec::new(),
                errors: Vec::new(),
            });
        }
        families
    }

    /// Load a family's fonts: the variants chosen for it from the cache, or
    /// else whatever the cache holds of it, or else the installed fonts.
    fn add_family(
        &mut self,
        f: &Family,
        cache: &Path,
        opts: &FontOptions,
        system: &mut Option<fontdb::Database>,
    ) -> Result<()> {
        if let Lookup::Folders = f.lookup {
            if opts.verbose {
                eprintln!("font {} from the font folders", f.real);
            }
            self.alias(f);
            return Ok(());
        }
        let mut added = false;
        for s in f.chosen() {
            let path = cache.join(s.variant().file_name(&f.slug));
            if path.is_file() && self.add_file(&f.real, &path).is_ok() {
                added = true;
            }
        }
        for data in &f.loose {
            added |= self.register(&f.real, data.clone());
        }
        if !added {
            // Offline, or files cached before kaku kept catalogs. A file's
            // weight and slant are read from the file, so one saved under
            // the wrong weight is still drawn as what it is.
            for (_, path) in cached_files(cache, &f.slug) {
                if usable(&path, &f.real) && self.add_file(&f.real, &path).is_ok() {
                    added = true;
                }
            }
        }
        if added {
            self.alias(f);
            return Ok(());
        }

        let sys = system.get_or_insert_with(system_db);
        if db_has_family(sys, &f.real) {
            for face in sys.faces() {
                if face
                    .families
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(&f.real))
                    && let fontdb::Source::File(path) = &face.source
                {
                    self.load_font_file(path);
                    self.files.push(path.clone());
                }
            }
            self.alias(f);
            return Ok(());
        }

        Err(match &f.lookup {
            Lookup::Missing => anyhow!("not on Google Fonts"),
            Lookup::Unknown(why) => anyhow!("{why}"),
            _ => match f.errors.first() {
                Some(e) => anyhow!("{e}"),
                None => anyhow!("not installed and downloads are disabled"),
            },
        })
    }

    fn alias(&mut self, f: &Family) {
        for name in &f.names {
            self.aliases.insert(name.to_lowercase(), f.real.clone());
        }
    }

    /// Warn about every text whose weight or slant its family lacks, saying
    /// what it is drawn with instead.
    fn warn_substitutes(&mut self, used: &[(String, String, String)]) {
        let mut seen: HashSet<(String, Variant)> = HashSet::new();
        for (family, weight, style) in used {
            let want = Variant {
                weight: parse_weight(weight),
                italic: is_italic(style),
            };
            let Some(real) = self.aliases.get(&family.to_lowercase()).cloned() else {
                continue;
            };
            if !seen.insert((real.to_lowercase(), want)) {
                continue;
            }
            let Some(face) = self
                .face_id(family, weight, style)
                .and_then(|id| self.db.face(id))
            else {
                continue;
            };
            if !face
                .families
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case(&real))
            {
                continue;
            }
            let got = Variant {
                weight: face.weight.0,
                italic: face.style != fontdb::Style::Normal,
            };
            if got != want {
                self.warnings.push(format!(
                    "\"{real}\" is not available in weight {want}; using {got}"
                ));
            }
        }
    }

    /// Whether this set was loaded for everything `used` and `fallbacks`
    /// ask for, so it can be reused instead of loading again.
    pub fn covers(&self, used: &[(String, String, String)], fallbacks: &[&str]) -> bool {
        wanted(used, fallbacks)
            .iter()
            .all(|w| self.requested.binary_search(w).is_ok())
    }

    /// Whether drawing `svg` needs the system fonts (call
    /// [`Fonts::load_system_fonts`]): it names a font family that is not
    /// loaded (as raw SVG content can, e.g. `font-family="Arial"`), or has a
    /// character no loaded font has a glyph for. ASCII is not checked:
    /// Source Sans Pro covers it, and without it the system fonts are
    /// already loaded.
    pub fn needs_system_fonts(&self, svg: &str) -> bool {
        if self.system_loaded {
            return false;
        }
        // The CSS `font` shorthand is not worth parsing: be safe.
        if svg.contains("font:") {
            return true;
        }
        let unknown_family = svg_font_families(svg).any(|name| {
            !self.has_family(&name) && !self.unavailable.contains(&name.to_lowercase())
        });
        if unknown_family {
            return true;
        }
        let mut missing: Vec<char> = svg.chars().filter(|c| !c.is_ascii()).collect();
        missing.sort_unstable();
        missing.dedup();
        for face in self.db.faces() {
            if missing.is_empty() {
                break;
            }
            self.db.with_face_data(face.id, |data, index| {
                if let Ok(f) = rustybuzz::ttf_parser::Face::parse(data, index) {
                    missing.retain(|c| f.glyph_index(*c).is_none());
                }
            });
        }
        !missing.is_empty()
    }

    /// The families of the fonts kaku loaded itself (downloaded, cached or
    /// from the font folders), not the system's.
    pub fn own_families(&self) -> HashSet<String> {
        self.db
            .faces()
            .filter(|f| matches!(f.source, fontdb::Source::Binary(_)))
            .flat_map(|f| f.families.iter().map(|(n, _)| n.clone()))
            .collect()
    }

    /// Add every installed font, as a fallback for glyphs no loaded font has.
    pub fn load_system_fonts(&mut self) {
        if !self.system_loaded {
            self.db.load_system_fonts();
            self.system_loaded = true;
        }
    }

    fn has_family(&self, name: &str) -> bool {
        db_has_family(&self.db, name)
    }

    /// Load a font file under the family names it declares, read into
    /// memory. fontdb's own `load_font_file` keeps only the path, and then
    /// opens and maps the file again each time the font is used: for every
    /// text measured, thousands of times in a large drawing. A file that
    /// can't be read or isn't a font is skipped, as fontdb does.
    fn load_font_file(&mut self, path: &Path) {
        if let Ok(data) = std::fs::read(path) {
            self.db.load_font_data(data);
        }
    }

    fn add_file(&mut self, real_name: &str, path: &Path) -> Result<()> {
        let data = std::fs::read(path)?;
        if !self.register(real_name, data) {
            return Err(anyhow!("{} is not a usable font", path.display()));
        }
        self.files.push(path.to_path_buf());
        Ok(())
    }

    /// Load a font file under the family name it was found for. Static
    /// instances often declare per-weight family names ("IBM Plex Mono
    /// SemiBold", even "Figtree Light SemiBold"), which would otherwise make
    /// variants of one family unreachable or mixed up. Their weight and
    /// slant are right, so they are kept: matching picks among them.
    fn register(&mut self, real_name: &str, data: Vec<u8>) -> bool {
        let ids = self
            .db
            .load_font_source(fontdb::Source::Binary(std::sync::Arc::new(data)));
        if ids.is_empty() {
            return false;
        }
        for id in ids {
            let Some(mut info) = self.db.face(id).cloned() else {
                continue;
            };
            self.db.remove_face(id);
            info.families.insert(
                0,
                (
                    real_name.to_string(),
                    fontdb::Language::English_UnitedStates,
                ),
            );
            self.db.push_face_info(info);
        }
        true
    }

    /// The CSS font-family list to emit for a family used in the file.
    pub fn css_family(&self, family: &str) -> String {
        let real = self.aliases.get(&family.to_lowercase()).cloned();
        let mut list = Vec::new();
        match real {
            Some(r) => list.push(format!("\"{r}\"")),
            None => list.push(format!("\"{family}\"")),
        }
        if !family.eq_ignore_ascii_case(BUILTIN_FAMILY_ID) {
            list.push(format!("\"{BUILTIN_FAMILY_NAME}\""));
        }
        for f in &self.fallbacks {
            list.push(format!("\"{f}\""));
        }
        list.push("sans-serif".into());
        list.join(", ")
    }
}

/// The family names in the `font-family` attributes and CSS properties of
/// an SVG document, without generic families.
fn svg_font_families(svg: &str) -> impl Iterator<Item = String> + '_ {
    const GENERIC: &[&str] = &[
        "serif",
        "sans-serif",
        "monospace",
        "cursive",
        "fantasy",
        "system-ui",
        "ui-serif",
        "ui-sans-serif",
        "ui-monospace",
        "ui-rounded",
        "emoji",
        "math",
        "fangsong",
        "inherit",
        "initial",
        "unset",
        "revert",
    ];
    svg.match_indices("font-family").flat_map(|(at, key)| {
        let rest = svg[at + key.len()..].trim_start();
        let rest = rest.strip_prefix(['=', ':']).unwrap_or("").trim_start();
        // An attribute value runs to its closing quote, a CSS one to the end
        // of the declaration.
        let value = match rest.chars().next() {
            Some(q @ ('"' | '\'')) => rest[1..].split(q).next().unwrap_or(""),
            _ => &rest[..css_value_end(rest)],
        };
        let value = value
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&");
        value
            .split(',')
            .map(|n| n.trim().trim_matches(['"', '\'']).trim().to_string())
            .filter(|n| !n.is_empty() && !GENERIC.contains(&n.to_lowercase().as_str()))
            .collect::<Vec<_>>()
    })
}

/// Where a CSS value in SVG text ends: at `;`, `}`, `"` or `<`, except for
/// the `;` closing an XML entity such as `&quot;`.
fn css_value_end(s: &str) -> usize {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'&' => {
                let name = b[i + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == b'#')
                    .count();
                if name > 0 && b.get(i + 1 + name) == Some(&b';') {
                    i += name + 2;
                    continue;
                }
            }
            b';' | b'}' | b'"' | b'<' => return i,
            _ => {}
        }
        i += 1;
    }
    b.len()
}

/// The (family, weight, italic) list `Fonts::load` resolves: the families in
/// use, Penpot's default font and the fallbacks, sorted and deduplicated.
fn wanted(used: &[(String, String, String)], fallbacks: &[&str]) -> Vec<(String, u16, bool)> {
    let mut wanted: Vec<(String, u16, bool)> = used
        .iter()
        .map(|(f, w, s)| (f.clone(), parse_weight(w), is_italic(s)))
        .collect();
    // Penpot's default font, also our fallback.
    wanted.push((BUILTIN_FAMILY_ID.to_string(), 400, false));
    for f in fallbacks {
        wanted.push((f.to_string(), 400, false));
    }
    wanted.sort();
    wanted.dedup();
    wanted
}

fn system_db() -> fontdb::Database {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    db
}

fn db_has_family(db: &fontdb::Database, name: &str) -> bool {
    db.faces()
        .any(|f| f.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)))
}

fn collect_font_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_font_files(&p, out);
        } else if matches!(
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .as_deref(),
            Some("ttf" | "otf" | "ttc" | "otc")
        ) {
            out.push(p);
        }
    }
}

/// Font metrics used by the text layout, per em.
#[derive(Debug, Clone, Copy)]
pub struct Metrics {
    pub ascent: f64,
    /// Positive distance below the baseline.
    pub descent: f64,
}

impl Fonts {
    /// The face that will be used for a family/weight/style (with fallbacks).
    pub fn face_id(&self, family: &str, weight: &str, style: &str) -> Option<fontdb::ID> {
        let real = self
            .aliases
            .get(&family.to_lowercase())
            .cloned()
            .unwrap_or_else(|| family.to_string());
        let families = [
            fontdb::Family::Name(&real),
            fontdb::Family::Name(BUILTIN_FAMILY_NAME),
            fontdb::Family::SansSerif,
        ];
        self.db.query(&fontdb::Query {
            families: &families,
            weight: fontdb::Weight(parse_weight(weight)),
            style: if is_italic(style) {
                fontdb::Style::Italic
            } else {
                fontdb::Style::Normal
            },
            stretch: fontdb::Stretch::Normal,
        })
    }

    pub fn metrics(&self, id: fontdb::ID) -> Option<Metrics> {
        self.db.with_face_data(id, |data, index| {
            let face = rustybuzz::ttf_parser::Face::parse(data, index).ok()?;
            let upem = face.units_per_em() as f64;
            Some(Metrics {
                ascent: face.ascender() as f64 / upem,
                descent: -(face.descender() as f64) / upem,
            })
        })?
    }

    /// Advance width of `text` at `size` px, shaped with HarfBuzz rules.
    pub fn measure(&self, id: fontdb::ID, size: f64, text: &str) -> Option<f64> {
        let mut advances = self.advances.lock().unwrap();
        let by_text = advances.entry(id).or_default();
        let (advance, units_per_em) = match by_text.get(text) {
            Some(&shaped) => shaped,
            None => {
                let shaped = self.shape(id, text)?;
                by_text.insert(text.to_string(), shaped);
                shaped
            }
        };
        Some(advance as f64 * size / units_per_em as f64)
    }

    /// The advance of `text` shaped with face `id`, in font units, and the
    /// face's units per em.
    fn shape(&self, id: fontdb::ID, text: &str) -> Option<(i64, i32)> {
        self.db.with_face_data(id, |data, index| {
            let face = rustybuzz::Face::from_slice(data, index)?;
            let mut buf = rustybuzz::UnicodeBuffer::new();
            buf.push_str(text);
            let shaped = rustybuzz::shape(&face, &[], buf);
            let advance: i64 = shaped
                .glyph_positions()
                .iter()
                .map(|p| p.x_advance as i64)
                .sum();
            Some((advance, face.units_per_em()))
        })?
    }
}

/// Fallback families Penpot loads for text in other scripts or with emoji
/// (`app.common.fonts` fallback table), for the characters in `text`.
pub fn fallback_families(text: &str) -> Vec<&'static str> {
    const BMP_EMOJI: &[(u32, u32)] = &[
        (0x231A, 0x231B),
        (0x23E9, 0x23EC),
        (0x23F0, 0x23F0),
        (0x23F3, 0x23F3),
        (0x25FD, 0x25FE),
        (0x2614, 0x2615),
        (0x2648, 0x2653),
        (0x267F, 0x267F),
        (0x2693, 0x2693),
        (0x26A1, 0x26A1),
        (0x26AA, 0x26AB),
        (0x26BD, 0x26BE),
        (0x26C4, 0x26C5),
        (0x26CE, 0x26CE),
        (0x26D4, 0x26D4),
        (0x26EA, 0x26EA),
        (0x26F2, 0x26F3),
        (0x26F5, 0x26F5),
        (0x26FA, 0x26FA),
        (0x26FD, 0x26FD),
        (0x2705, 0x2705),
        (0x270A, 0x270B),
        (0x2728, 0x2728),
        (0x274C, 0x274C),
        (0x274E, 0x274E),
        (0x2753, 0x2755),
        (0x2757, 0x2757),
        (0x2795, 0x2797),
        (0x27B0, 0x27B0),
        (0x27BF, 0x27BF),
        (0x2B1B, 0x2B1C),
        (0x2B50, 0x2B50),
        (0x2B55, 0x2B55),
        (0xFE0F, 0xFE0F),
    ];
    const SCRIPTS: &[(&str, &[(u32, u32)])] = &[
        (
            "Noto Sans JP",
            &[(0x3040, 0x30FF), (0x31F0, 0x31FF), (0xFF66, 0xFF9F)],
        ),
        ("Noto Sans SC", &[(0x4E00, 0x9FFF), (0x3400, 0x4DBF)]),
        ("Noto Sans KR", &[(0xAC00, 0xD7AF)]),
        (
            "Noto Sans Arabic",
            &[(0x0600, 0x06FF), (0x0750, 0x077F), (0x0870, 0x08FF)],
        ),
        ("Noto Sans Hebrew", &[(0x0590, 0x05FF), (0xFB1D, 0xFB4F)]),
        ("Noto Sans Thai", &[(0x0E00, 0x0E7F)]),
        (
            "Noto Sans Devanagari",
            &[(0x0900, 0x097F), (0xA8E0, 0xA8FF)],
        ),
        ("Noto Sans Bengali", &[(0x0980, 0x09FF)]),
        ("Noto Sans Tamil", &[(0x0B80, 0x0BFF)]),
        ("Noto Sans Armenian", &[(0x0530, 0x058F)]),
        ("Noto Sans Georgian", &[(0x10A0, 0x10FF)]),
        (
            "Noto Sans Symbols 2",
            &[
                (0x2190, 0x21FF),
                (0x2200, 0x22FF),
                (0x2300, 0x23FF),
                (0x25A0, 0x27BF),
                (0x2900, 0x2BFF),
            ],
        ),
    ];
    let in_ranges =
        |c: u32, ranges: &[(u32, u32)]| ranges.iter().any(|(a, b)| (*a..=*b).contains(&c));
    let mut out = Vec::new();
    for ch in text.chars() {
        let c = ch as u32;
        if c < 0x0530 {
            continue;
        }
        if (0x1F000..=0x1FAFF).contains(&c) || in_ranges(c, BMP_EMOJI) {
            if !out.contains(&"Noto Color Emoji") {
                out.push("Noto Color Emoji");
            }
            continue;
        }
        for (family, ranges) in SCRIPTS {
            if in_ranges(c, ranges) && !out.contains(family) {
                out.push(family);
            }
        }
    }
    out
}

impl Fonts {
    fn has_glyph(&self, id: fontdb::ID, c: char) -> bool {
        self.db
            .with_face_data(id, |data, index| {
                rustybuzz::ttf_parser::Face::parse(data, index)
                    .ok()
                    .and_then(|f| f.glyph_index(c))
                    .is_some()
            })
            .unwrap_or(false)
    }

    /// Like [`Fonts::measure`], but characters the font lacks are measured
    /// with the first fallback font that has them, as the renderer does.
    pub fn measure_with_fallback(
        &self,
        family: &str,
        weight: &str,
        style: &str,
        size: f64,
        text: &str,
    ) -> Option<f64> {
        let primary = self.face_id(family, weight, style)?;
        // ASCII text in a font that has it skips building the fallback
        // chain: that looks up a face per fallback, for every word measured.
        if text.is_ascii() && self.has_ascii(primary) {
            return self.measure(primary, size, text);
        }
        let mut total = 0.0;
        for (face, run) in self.face_runs(primary, weight, style, text) {
            total += self
                .measure(face.unwrap_or(primary), size, &run)
                .unwrap_or(0.0);
        }
        Some(total)
    }

    /// `text` in stretches drawn by one font each: its own where it has the
    /// characters, else the first fallback that has them. The renderer
    /// draws each stretch in its font, so a missing character changes only
    /// itself, never the font of the whole text.
    pub fn font_runs(
        &self,
        family: &str,
        weight: &str,
        style: &str,
        text: &str,
    ) -> Vec<(RunFont, String)> {
        let primary = match self.face_id(family, weight, style) {
            Some(id) if !(text.is_ascii() && self.has_ascii(id)) => id,
            _ => return vec![(RunFont::Own, text.to_string())],
        };
        self.face_runs(primary, weight, style, text)
            .into_iter()
            .map(|(face, run)| {
                let font = match face {
                    None => RunFont::Missing,
                    Some(id) if id == primary => RunFont::Own,
                    Some(id) => match self.db.face(id).and_then(|f| f.families.first()) {
                        Some((name, _)) => RunFont::Fallback(name.clone()),
                        None => RunFont::Own,
                    },
                };
                (font, run)
            })
            .collect()
    }

    fn has_ascii(&self, id: fontdb::ID) -> bool {
        *self.ascii.lock().unwrap().entry(id).or_insert_with(|| {
            self.db
                .with_face_data(id, |data, index| {
                    rustybuzz::ttf_parser::Face::parse(data, index)
                        .is_ok_and(|f| (' '..='~').all(|c| f.glyph_index(c).is_some()))
                })
                .unwrap_or(false)
        })
    }

    /// `text` split into runs of characters served by the same face of
    /// `primary`'s fallback chain; `None` for characters none of them has.
    fn face_runs(
        &self,
        primary: fontdb::ID,
        weight: &str,
        style: &str,
        text: &str,
    ) -> Vec<(Option<fontdb::ID>, String)> {
        let mut chain = vec![primary];
        for f in
            std::iter::once(BUILTIN_FAMILY_NAME).chain(self.fallbacks.iter().map(String::as_str))
        {
            if let Some(id) = self.face_id(f, weight, style)
                && !chain.contains(&id)
            {
                chain.push(id);
            }
        }
        let mut runs: Vec<(Option<fontdb::ID>, String)> = Vec::new();
        for c in text.chars() {
            let face = match runs.last() {
                // Marks, variation selectors and joiners belong to the
                // character before them, whatever font has them.
                Some((face, _)) if attaches(c) => *face,
                _ => chain.iter().copied().find(|id| self.has_glyph(*id, c)),
            };
            match runs.last_mut() {
                Some((f, run)) if *f == face => run.push(c),
                _ => runs.push((face, c.to_string())),
            }
        }
        runs
    }
}

/// The font that draws a stretch of a text (see [`Fonts::font_runs`]).
#[derive(Clone, Debug, PartialEq)]
pub enum RunFont {
    /// The text's own font.
    Own,
    /// A fallback family, for characters the text's font lacks.
    Fallback(String),
    /// No loaded font has these characters.
    Missing,
}

/// A character drawn as part of the one before it: a combining mark, a
/// variation selector (the emoji one among them), a zero-width joiner or a
/// skin-tone modifier.
fn attaches(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x200D | 0x20D0..=0x20FF
        | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0x1F3FB..=0x1F3FF | 0xE0100..=0xE01EF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_font_families_reads_attributes_and_css() {
        let svg = r#"<svg><style>.a { font-family: 'Fira Code', monospace; }</style>
<text font-family="Arial, sans-serif">a</text>
<text style="font-size:2px;font-family:&quot;Source Sans Pro&quot;, &quot;Noto Color Emoji&quot;, sans-serif;fill:red">b</text>
<text font-family='Georgia'>c</text></svg>"#;
        let names: Vec<String> = svg_font_families(svg).collect();
        assert_eq!(
            names,
            [
                "Fira Code",
                "Arial",
                "Source Sans Pro",
                "Noto Color Emoji",
                "Georgia"
            ]
        );
    }

    #[test]
    fn needs_system_fonts_only_for_unknown_families() {
        let opts = FontOptions {
            download: false,
            extra_dirs: Vec::new(),
            verbose: false,
            cache: Some(scratch("system")),
        };
        let mut fonts = Fonts::load(&[], &[], &opts);
        // Without Source Sans Pro in the font cache (a fresh machine, CI),
        // loading already brought in the system fonts. Start from a set
        // that has not.
        fonts.system_loaded = false;
        fonts.unavailable.push("missing family".into());
        assert!(fonts.needs_system_fonts(r#"<text font-family="No Such Font Here">a</text>"#));
        assert!(!fonts.needs_system_fonts(r#"<text font-family="Missing Family, serif">a</text>"#));
        fonts.load_system_fonts();
        assert!(!fonts.needs_system_fonts(r#"<text font-family="No Such Font Here">a</text>"#));
    }

    /// An empty folder of its own for a test.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kaku-fonts-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A font cache holding test fonts under the given names: (file in
    /// tests/fonts, name in the cache).
    fn cache_with(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = scratch(name);
        for (from, to) in files {
            std::fs::copy(Path::new("tests/fonts").join(from), dir.join(to)).unwrap();
        }
        dir
    }

    fn offline(cache: &Path) -> FontOptions {
        FontOptions {
            download: false,
            extra_dirs: Vec::new(),
            verbose: false,
            cache: Some(cache.to_path_buf()),
        }
    }

    fn used(family: &str, weight: &str) -> Vec<(String, String, String)> {
        vec![(family.into(), weight.into(), "normal".into())]
    }

    fn v(weight: u16, italic: bool) -> Variant {
        Variant { weight, italic }
    }

    #[test]
    fn google_stylesheets_give_the_variants() {
        let css = "@font-face {
  font-family: 'Lato';
  font-style: italic;
  font-weight: 100;
  src: url(https://fonts.gstatic.com/s/lato/v25/a.ttf) format('truetype');
}
@font-face {
  font-family: 'Lato';
  font-style: normal;
  font-weight: 700;
  src: url(https://fonts.gstatic.com/s/lato/v25/b.ttf) format('truetype');
}
";
        assert_eq!(
            parse_font_faces(css),
            [
                Source {
                    weight: 100,
                    italic: true,
                    url: "https://fonts.gstatic.com/s/lato/v25/a.ttf".into()
                },
                Source {
                    weight: 700,
                    italic: false,
                    url: "https://fonts.gstatic.com/s/lato/v25/b.ttf".into()
                },
            ]
        );
    }

    #[test]
    fn the_nearest_variant_follows_css_font_matching() {
        // Lato: 100, 300, 400, 700, 900, each also in italic.
        let lato: Vec<Variant> = [100, 300, 400, 700, 900]
            .iter()
            .flat_map(|&w| [v(w, false), v(w, true)])
            .collect();
        let pick = |w, i| nearest(&lato, v(w, i)).unwrap();
        assert_eq!(pick(400, false), v(400, false));
        assert_eq!(pick(600, false), v(700, false), "heavier first above 500");
        assert_eq!(pick(500, false), v(400, false), "500 tries 400 first");
        assert_eq!(pick(800, true), v(900, true));
        assert_eq!(pick(200, false), v(100, false), "lighter first up to 500");
        assert_eq!(
            nearest(&[v(100, false), v(500, false)], v(420, false)),
            Some(v(500, false))
        );
        assert_eq!(nearest(&[v(400, false)], v(700, true)), Some(v(400, false)));
        assert_eq!(
            nearest(&[v(500, false)], v(300, false)),
            Some(v(500, false))
        );
        assert_eq!(nearest(&[], v(400, false)), None);
    }

    #[test]
    fn cache_file_names_give_variants() {
        assert_eq!(cached_variant("lato-700i.ttf", "lato"), Some(v(700, true)));
        assert_eq!(cached_variant("lato-400.ttf", "lato"), Some(v(400, false)));
        assert_eq!(cached_variant("lato-sans-400.ttf", "lato"), None);
        assert_eq!(
            cached_variant("noto-sans-symbols-2-400.ttf", "noto-sans"),
            None
        );
        assert_eq!(cached_variant("lato.json", "lato"), None);
        assert_eq!(cached_variant("lato-700.123.tmp", "lato"), None);
    }

    #[test]
    fn cached_files_are_drawn_as_the_weight_they_are() {
        // Older kaku saved the closest weight Google sent under the name of
        // the one asked for: here, a Regular saved as dm-sans-600.ttf.
        let cache = cache_with(
            "legacy",
            &[
                ("source-sans-pro-400.ttf", "source-sans-pro-400.ttf"),
                ("dm-sans-400.ttf", "dm-sans-400.ttf"),
                ("dm-sans-400.ttf", "dm-sans-600.ttf"),
                ("dm-sans-700.ttf", "dm-sans-700.ttf"),
            ],
        );
        let fonts = Fonts::load(&used("DM Sans", "600"), &[], &offline(&cache));
        let id = fonts.face_id("DM Sans", "600", "normal").unwrap();
        assert_eq!(fonts.db.face(id).unwrap().weight.0, 700);
        assert_eq!(
            fonts.warnings,
            ["\"DM Sans\" is not available in weight 600; using 700"]
        );
    }

    #[test]
    fn measurements_are_remembered_by_face_and_scaled_by_size() {
        let cache = cache_with(
            "measure",
            &[
                ("dm-sans-400.ttf", "dm-sans-400.ttf"),
                ("dm-sans-700.ttf", "dm-sans-700.ttf"),
            ],
        );
        let fonts = Fonts::load(&used("DM Sans", "400"), &[], &offline(&cache));
        let regular = fonts.face_id("DM Sans", "400", "normal").unwrap();
        let bold = fonts.face_id("DM Sans", "700", "normal").unwrap();
        let (advance, units_per_em) = fonts.shape(regular, "Kaku").unwrap();
        let expected = advance as f64 * 12.0 / units_per_em as f64;
        assert_eq!(fonts.measure(regular, 12.0, "Kaku"), Some(expected));
        // Now from what was remembered, at any size.
        assert_eq!(fonts.measure(regular, 12.0, "Kaku"), Some(expected));
        assert_eq!(fonts.measure(regular, 24.0, "Kaku"), Some(expected * 2.0));
        // The bold face is measured on its own.
        assert!(fonts.measure(bold, 12.0, "Kaku").unwrap() > expected);
    }

    #[test]
    fn a_catalog_picks_the_variant_to_load() {
        let cache = cache_with(
            "catalog",
            &[
                ("source-sans-pro-400.ttf", "source-sans-pro-400.ttf"),
                ("dm-sans-400.ttf", "dm-sans-400.ttf"),
                ("dm-sans-700.ttf", "dm-sans-700.ttf"),
            ],
        );
        let source = |weight| Source {
            weight,
            italic: false,
            url: format!("https://example.invalid/{weight}.ttf"),
        };
        write_catalog(&cache, "dm-sans", &[source(400), source(500), source(700)]);
        let fonts = Fonts::load(&used("DM Sans", "650"), &[], &offline(&cache));
        assert!(fonts.files.contains(&cache.join("dm-sans-700.ttf")));
        assert!(!fonts.files.contains(&cache.join("dm-sans-400.ttf")));
        assert_eq!(
            fonts.warnings,
            ["\"DM Sans\" is not available in weight 650; using 700"]
        );
    }

    #[test]
    fn files_whose_address_changed_are_dropped() {
        let cache = cache_with(
            "pruned",
            &[
                ("source-sans-pro-400.ttf", "lato-400.ttf"),
                ("source-sans-pro-400.ttf", "lato-700.ttf"),
                ("source-sans-pro-400.ttf", "lato-900.ttf"),
            ],
        );
        let source = |weight, url: &str| Source {
            weight,
            italic: false,
            url: url.into(),
        };
        let old = [source(400, "a/400"), source(700, "a/700")];
        // 400 is the same file; 700 is now served whole; 900 is gone.
        prune(
            &cache,
            "lato",
            &[source(400, "a/400"), source(700, "b/700")],
            &old,
        );
        assert!(cache.join("lato-400.ttf").exists());
        assert!(!cache.join("lato-700.ttf").exists());
        assert!(!cache.join("lato-900.ttf").exists());
    }

    #[test]
    fn families_google_lacks_are_remembered() {
        let cache = cache_with(
            "missing",
            &[("source-sans-pro-400.ttf", "source-sans-pro-400.ttf")],
        );
        let checked = now() - 3600;
        let catalog = Catalog {
            checked,
            sources: Vec::new(),
            version: 1,
        };
        std::fs::write(
            catalog_path(&cache, "no-such-family-xyz"),
            serde_json::to_vec(&catalog).unwrap(),
        )
        .unwrap();
        // Downloads on, but Google Fonts is not asked again.
        let opts = FontOptions {
            download: true,
            ..offline(&cache)
        };
        let fonts = Fonts::load(&used("No Such Family Xyz", "400"), &[], &opts);
        assert!(
            fonts.warnings[0].contains("not on Google Fonts"),
            "{:?}",
            fonts.warnings
        );
        let after = read_catalog(&cache, "no-such-family-xyz").unwrap();
        assert_eq!(after.checked, checked);
    }

    #[test]
    fn the_fonts_folder_is_found_up_to_the_repository_root() {
        let root = scratch("project").canonicalize().unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join("fonts")).unwrap();
        std::fs::create_dir_all(root.join("art/icons")).unwrap();
        assert_eq!(
            project_fonts_dir(&root.join("art/icons")),
            Some(root.join("fonts"))
        );
        std::fs::create_dir_all(root.join("art/fonts")).unwrap();
        assert_eq!(
            project_fonts_dir(&root.join("art/icons")),
            Some(root.join("art/fonts")),
            "the nearest one"
        );
        // Outside a repository, only the drawing's own folder counts.
        std::fs::remove_dir_all(root.join(".git")).unwrap();
        assert_eq!(project_fonts_dir(&root.join("art/icons")), None);
        assert_eq!(
            project_fonts_dir(&root.join("art")),
            Some(root.join("art/fonts"))
        );
    }
}

//! Font resolution.
//!
//! Text in a `.penpot` file references fonts by family name. Files do not
//! embed the font binaries, so they are found, in order, in:
//!
//! 1. directories given with `--fonts-dir`,
//! 2. the local cache (`<cache dir>/kaku/fonts`),
//! 3. downloads: Penpot's built-in Source Sans Pro from the Penpot repository,
//!    anything else from Google Fonts,
//! 4. fonts installed on the system.
//!
//! When none of those has the family, Source Sans Pro (Penpot's default) is
//! used and a warning is printed.
//!
//! Scanning every installed font takes 100 ms or more, so the system fonts
//! are only added to the database when the text to draw has characters no
//! loaded font covers (see [`Fonts::needs_system_fonts`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use resvg::usvg::fontdb;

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

pub struct FontOptions {
    pub download: bool,
    pub extra_dirs: Vec<PathBuf>,
    pub verbose: bool,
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
}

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

fn cache_dir() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("kaku").join("fonts"))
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

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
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

fn is_font_data(bytes: &[u8]) -> bool {
    bytes.len() > 4
        && (bytes.starts_with(&[0, 1, 0, 0])
            || bytes.starts_with(b"OTTO")
            || bytes.starts_with(b"true")
            || bytes.starts_with(b"ttcf"))
}

/// Download one variant of a Google Fonts family. Returns the TTF bytes.
fn google_font(family: &str, weight: u16, italic: bool) -> Result<Vec<u8>> {
    let fam = family.replace(' ', "+");
    let variant = format!("{weight}{}", if italic { "italic" } else { "" });
    // The v1 CSS API accepts variants that don't exist and returns the closest.
    let urls = [
        format!("https://fonts.googleapis.com/css?family={fam}:{variant}"),
        format!("https://fonts.googleapis.com/css?family={fam}"),
    ];
    let mut last_err = anyhow!("not on Google Fonts");
    for url in &urls {
        match http_get(url) {
            Ok(css) => {
                let css = String::from_utf8_lossy(&css);
                let Some(font_url) = first_font_url(&css) else {
                    last_err = anyhow!("no font URL in Google Fonts response");
                    continue;
                };
                // Unknown families get a generated stand-in (`/l/font?kit=`)
                // instead of an error; real files live under `/s/<family>/`.
                if !font_url.contains("fonts.gstatic.com/s/") {
                    bail!("not on Google Fonts");
                }
                let data = http_get(&font_url)?;
                if !is_font_data(&data) {
                    bail!("Google Fonts returned an unsupported font format");
                }
                return Ok(data);
            }
            Err(e) => {
                // A 4xx answer means Google doesn't know the family.
                let unknown = e.chain().any(|c| {
                    matches!(
                        c.downcast_ref::<ureq::Error>(),
                        Some(ureq::Error::StatusCode(400..=499))
                    )
                });
                last_err = if unknown {
                    anyhow!("not on Google Fonts")
                } else {
                    e
                };
            }
        }
    }
    Err(last_err)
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

fn first_font_url(css: &str) -> Option<String> {
    let start = css.find("url(")? + 4;
    let end = css[start..].find(')')? + start;
    Some(
        css[start..end]
            .trim_matches(|c| c == '\'' || c == '"')
            .to_string(),
    )
}

fn builtin_font(weight: u16, italic: bool) -> Result<Vec<u8>> {
    let (_, _, suffix) = BUILTIN_VARIANTS
        .iter()
        .filter(|(_, i, _)| *i == italic)
        .min_by_key(|(w, _, _)| (*w as i32 - weight as i32).abs())
        .copied()
        .unwrap();
    let data = http_get(&format!("{BUILTIN_BASE_URL}/sourcesanspro-{suffix}.ttf"))?;
    if !is_font_data(&data) {
        bail!("unexpected content for built-in font");
    }
    Ok(data)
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
        };
        for dir in &opts.extra_dirs {
            fonts.db.load_fonts_dir(dir);
            collect_font_files(dir, &mut fonts.files);
        }

        let wanted = wanted(used, fallbacks);
        fonts.requested = wanted.clone();

        let mut system: Option<fontdb::Database> = None;
        let mut failed: HashMap<String, (String, String)> = HashMap::new();
        for (family, weight, italic) in wanted {
            let key = family.to_lowercase();
            if failed.contains_key(&key) {
                continue;
            }
            match fonts.resolve(&family, weight, italic, opts, &mut system) {
                Ok(()) => {}
                Err(e) => {
                    failed.insert(key, (family.clone(), format!("{e:#}")));
                }
            }
        }
        for f in fallbacks {
            if !failed.contains_key(&f.to_lowercase()) {
                fonts.fallbacks.push(f.to_string());
            }
        }
        fonts.unavailable = failed.keys().cloned().collect();
        let mut failed: Vec<_> = failed.into_values().collect();
        failed.sort();
        for (family, why) in failed {
            if family.eq_ignore_ascii_case(BUILTIN_FAMILY_ID) {
                fonts.warnings.push(format!(
                    "could not get Penpot's default font Source Sans Pro ({why}); using a system sans-serif font"
                ));
            } else if why == "not on Google Fonts" {
                fonts.warnings.push(format!(
                    "font '{family}' is not installed and not on Google Fonts; using {BUILTIN_FAMILY_NAME} \
                     instead (supply it with --fonts-dir)"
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
        fonts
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

    fn resolve(
        &mut self,
        family: &str,
        weight: u16,
        italic: bool,
        opts: &FontOptions,
        system: &mut Option<fontdb::Database>,
    ) -> Result<()> {
        let builtin = family.eq_ignore_ascii_case(BUILTIN_FAMILY_ID);
        let real_name = if builtin { BUILTIN_FAMILY_NAME } else { family };

        // Fonts given with --fonts-dir win.
        if !opts.extra_dirs.is_empty() && self.has_variant(real_name, weight, italic) {
            self.aliases
                .insert(family.to_lowercase(), real_name.to_string());
            return Ok(());
        }

        let file_name = format!(
            "{}-{}{}.ttf",
            slug(real_name),
            weight,
            if italic { "i" } else { "" }
        );
        let cached = cache_dir().map(|d| d.join(&file_name));
        if let Some(path) = cached.as_ref().filter(|p| p.is_file()) {
            match std::fs::read(path) {
                Ok(data) if family_matches(&data, real_name) => {
                    return self.add_file(family, real_name, weight, italic, path);
                }
                _ => {
                    std::fs::remove_file(path).ok();
                }
            }
        }

        let mut download_err = None;
        if opts.download {
            let result = if builtin {
                builtin_font(weight, italic)
            } else {
                google_font(family, weight, italic)
            };
            let result = result.and_then(|data| {
                if family_matches(&data, real_name) {
                    Ok(data)
                } else {
                    Err(anyhow!("download returned a different font"))
                }
            });
            match result {
                Ok(data) => {
                    if opts.verbose {
                        eprintln!(
                            "downloaded font {real_name} {weight}{}",
                            if italic { " italic" } else { "" }
                        );
                    }
                    if let Some(path) = &cached
                        && std::fs::create_dir_all(path.parent().unwrap()).is_ok()
                        && std::fs::write(path, &data).is_ok()
                    {
                        return self.add_file(family, real_name, weight, italic, path);
                    }
                    self.register(family, real_name, weight, italic, data);
                    return Ok(());
                }
                Err(e) => download_err = Some(e),
            }
        }

        let sys = system.get_or_insert_with(system_db);
        if db_has_family(sys, real_name) {
            for face in sys.faces() {
                if face
                    .families
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(real_name))
                    && let fontdb::Source::File(path) = &face.source
                {
                    self.db.load_font_file(path).ok();
                    self.files.push(path.clone());
                }
            }
            self.aliases
                .insert(family.to_lowercase(), real_name.to_string());
            return Ok(());
        }

        match download_err {
            Some(e) => Err(e),
            None => Err(anyhow!("not installed and downloads are disabled")),
        }
    }

    fn has_variant(&self, family: &str, weight: u16, italic: bool) -> bool {
        self.db.faces().any(|f| {
            f.families
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case(family))
                && (f.style != fontdb::Style::Normal) == italic
                && (f.weight.0 as i32 - weight as i32).abs() < 100
        })
    }

    fn add_file(
        &mut self,
        family: &str,
        real_name: &str,
        weight: u16,
        italic: bool,
        path: &Path,
    ) -> Result<()> {
        let data = std::fs::read(path)?;
        if !self.register(family, real_name, weight, italic, data) {
            bail!("{} is not a usable font", path.display());
        }
        self.files.push(path.to_path_buf());
        Ok(())
    }

    /// Load a downloaded font and register it under the family name, weight
    /// and style it was requested for. Static instances often declare
    /// per-weight family names ("IBM Plex Mono SemiBold"), which would
    /// otherwise make variants of one family unreachable or mixed up.
    fn register(
        &mut self,
        family: &str,
        real_name: &str,
        weight: u16,
        italic: bool,
        data: Vec<u8>,
    ) -> bool {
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
            info.weight = fontdb::Weight(weight);
            info.style = if italic {
                fontdb::Style::Italic
            } else {
                fontdb::Style::Normal
            };
            self.db.push_face_info(info);
        }
        self.aliases
            .insert(family.to_lowercase(), real_name.to_string());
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
            Some(advance as f64 * size / face.units_per_em() as f64)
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
        if chain.len() == 1 || text.is_ascii() {
            return self.measure(primary, size, text);
        }
        // Split into runs of characters served by the same face.
        let mut total = 0.0;
        let mut run = String::new();
        let mut run_face = primary;
        for c in text.chars() {
            let face = chain
                .iter()
                .copied()
                .find(|id| self.has_glyph(*id, c))
                .unwrap_or(primary);
            if face != run_face && !run.is_empty() {
                total += self.measure(run_face, size, &run).unwrap_or(0.0);
                run.clear();
            }
            run_face = face;
            run.push(c);
        }
        if !run.is_empty() {
            total += self.measure(run_face, size, &run).unwrap_or(0.0);
        }
        Some(total)
    }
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
}

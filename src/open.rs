//! Opening a file to render, lint or describe: a `.kaku` drawing, compiled
//! on the fly, or a `.penpot` file, and the fonts its text needs.
//!
//! Warnings that don't stop the work, such as a font that could not be
//! found, go to a `warn` function the caller gives.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use base64::Engine;

use crate::diag::Diag;
use crate::document::Document;
use crate::fonts::{self, FontOptions, Fonts, RunFont};
use crate::model::{Page, Shape};
use crate::render::{self, Resources};
use crate::{kaku, penpot};

/// A file to open: one on disk, or its bytes (read from standard input,
/// say) and the path they stand for.
pub struct Input {
    path: Option<PathBuf>,
    bytes: Option<Vec<u8>>,
    kaku: bool,
}

/// Whether `path` names a .kaku drawing.
pub fn is_kaku(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("kaku"))
}

impl Input {
    /// The file at `path`: a .kaku drawing when its extension says so, a
    /// .penpot file otherwise.
    pub fn file(path: &Path) -> Input {
        Input {
            path: Some(path.to_path_buf()),
            bytes: None,
            kaku: is_kaku(path),
        }
    }

    /// A file's bytes. `path` is the file they stand for: its directory is
    /// where images and imports are looked up, its name labels findings and
    /// names the drawing, and its extension says whether they are a .kaku
    /// drawing. Without it, the content decides.
    pub fn bytes(bytes: Vec<u8>, path: Option<PathBuf>) -> Input {
        let kaku = match &path {
            Some(name) => is_kaku(name),
            // Penpot files are ZIP archives; anything else is taken as text.
            None => !bytes.starts_with(b"PK\x03\x04"),
        };
        Input {
            path,
            bytes: Some(bytes),
            kaku,
        }
    }

    /// The file, or the one the bytes stand for.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn is_kaku(&self) -> bool {
        self.kaku
    }

    /// Whether the drawing came on standard input: its path, if any, is
    /// only the name `--stdin-filename` gave it.
    pub fn is_stdin(&self) -> bool {
        self.bytes.is_some()
    }

    /// The name findings are reported under.
    pub fn label(&self) -> String {
        match &self.path {
            Some(p) => p.display().to_string(),
            None => "<stdin>".into(),
        }
    }

    /// The file name without its extension.
    pub fn stem(&self) -> String {
        let fallback = if self.bytes.is_some() {
            "drawing"
        } else {
            "output"
        };
        self.path
            .as_deref()
            .and_then(Path::file_stem)
            .map_or_else(|| fallback.into(), |s| s.to_string_lossy().to_string())
    }

    /// Where paths in the drawing (images, imports) are relative to.
    pub fn base_dir(&self) -> &Path {
        self.path
            .as_deref()
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    }

    pub fn read_text(&self) -> Result<String> {
        match (&self.bytes, &self.path) {
            (Some(bytes), _) => {
                String::from_utf8(bytes.clone()).context("standard input is not UTF-8 text")
            }
            (None, Some(path)) => std::fs::read_to_string(path)
                .with_context(|| format!("cannot read {}", path.display())),
            (None, None) => unreachable!("an input is a file or its bytes"),
        }
    }

    /// Parse the input as a .kaku drawing, with the files it imports
    /// (see [`kaku::load`]). Its errors come back as `Ok(Err(..))`.
    pub fn load(&self) -> Result<std::result::Result<kaku::Doc, Vec<Diag>>> {
        let src = self.read_text()?;
        Ok(kaku::load(&src, self.path(), self.base_dir()))
    }

    /// The .kaku files the drawing imports, and those they import, even
    /// when they have errors or are missing: the files a preview watches
    /// besides the drawing.
    pub fn imported_files(&self) -> Vec<PathBuf> {
        match self.read_text() {
            Ok(src) => kaku::imported_files(&src, self.base_dir()),
            Err(_) => Vec::new(),
        }
    }

    /// Open the input as a .penpot file.
    pub fn open_penpot(&self) -> Result<Document> {
        match (&self.bytes, &self.path) {
            (Some(bytes), _) => penpot::from_bytes(bytes.clone())
                .context("standard input is not a .penpot file (expected a ZIP archive)"),
            (None, Some(path)) => penpot::open(path),
            (None, None) => unreachable!("an input is a file or its bytes"),
        }
    }
}

/// How to open a file: the themes to apply, and where fonts come from.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// For .kaku drawings with design tokens: themes to apply instead of
    /// the active ones (each replaces the active theme of its group).
    pub themes: Vec<String>,
    /// Font folders to search first, besides the `fonts` folder that goes
    /// with the drawing.
    pub fonts_dirs: Vec<PathBuf>,
    /// Whether fonts that are nowhere else may be downloaded.
    pub download: bool,
    /// Print progress information.
    pub verbose: bool,
    /// Values to use in place of design tokens' written ones (`--token`,
    /// and the preview while a value is edited).
    pub tokens: Vec<kaku::tokens::Override>,
}

/// Whether two paths name the same folder.
fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

impl Options {
    /// The font options for `input`: the font folders are [`Self::fonts_dirs`]
    /// and the `fonts` folder that goes with the drawing.
    pub fn font_options(&self, input: &Input) -> FontOptions {
        let mut extra_dirs = self.fonts_dirs.clone();
        if let Some(dir) = fonts::project_fonts_dir(input.base_dir())
            && !extra_dirs.iter().any(|d| same_dir(d, &dir))
        {
            extra_dirs.push(dir);
        }
        FontOptions {
            download: self.download,
            extra_dirs,
            verbose: self.verbose,
            cache: None,
        }
    }
}

/// What the renderer, lint and describe need from an opened file: its
/// images and fonts.
pub struct Res<'a> {
    pub doc: Option<&'a Document>,
    pub fonts: &'a Fonts,
}

impl Resources for Res<'_> {
    fn image_data_uri(&self, media_id: &str) -> Option<String> {
        let (bytes, mime) = self.doc?.media_bytes(media_id)?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        Some(format!("data:{mime};base64,{b64}"))
    }

    fn font_family(&self, family: &str, _weight: &str, _style: &str) -> String {
        self.fonts.css_family(family)
    }

    fn measure_text(&self, family: &str, weight: &str, style: &str, size: f64, text: &str) -> f64 {
        self.fonts
            .measure_with_fallback(family, weight, style, size, text)
            // Rough average advance when no font at all is available.
            .unwrap_or(size * 0.5 * text.chars().count() as f64)
    }

    fn font_runs(
        &self,
        family: &str,
        weight: &str,
        style: &str,
        text: &str,
    ) -> Vec<(RunFont, String)> {
        self.fonts.font_runs(family, weight, style, text)
    }

    fn font_metrics(&self, family: &str, weight: &str, style: &str) -> (f64, f64) {
        self.fonts
            .face_id(family, weight, style)
            .and_then(|id| self.fonts.metrics(id))
            .map(|m| (m.ascent, m.descent))
            .unwrap_or((0.9, 0.25))
    }
}

/// The fonts some text uses, as (family, weight, style), and the fallback
/// families its characters need.
pub type FontNeeds = (Vec<(String, String, String)>, Vec<&'static str>);

/// The fonts the text on `page` (or under `root`) uses.
pub fn collect_fonts(page: &Page, root: Option<&Shape>) -> FontNeeds {
    let mut out = Vec::new();
    let mut fallbacks: Vec<&'static str> = Vec::new();
    let mut stack: Vec<&Shape> = match root {
        Some(s) => vec![s],
        None => page.root_shapes(),
    };
    while let Some(s) = stack.pop() {
        if s.is_text() {
            out.extend(render::text_fonts(s));
            for t in render::text_strings(s) {
                for f in fonts::fallback_families(&t) {
                    if !fallbacks.contains(&f) {
                        fallbacks.push(f);
                    }
                }
            }
        }
        stack.extend(page.children(&s.id));
    }
    out.sort();
    out.dedup();
    (out, fallbacks)
}

/// The fonts `pages` use, and the fallbacks they need.
pub fn pages_fonts(pages: &[Page]) -> FontNeeds {
    let mut used = Vec::new();
    let mut fallbacks: Vec<&'static str> = Vec::new();
    for page in pages {
        let (u, f) = collect_fonts(page, None);
        used.extend(u);
        for f in f {
            if !fallbacks.contains(&f) {
                fallbacks.push(f);
            }
        }
    }
    used.sort();
    used.dedup();
    (used, fallbacks)
}

/// A compiled drawing, and the fonts loaded to lay out its text (reused to
/// render or lint it).
pub struct Drawing {
    pub built: kaku::Built,
    pub fonts: Fonts,
}

impl Drawing {
    /// The drawing, opened to render, lint or describe, and the notes its
    /// compilation left for lint.
    pub fn open(self) -> (Opened, Vec<Diag>) {
        let Drawing { mut built, fonts } = self;
        let origins = std::mem::take(&mut built.origins);
        let notes = std::mem::take(&mut built.notes);
        let annotations = std::mem::take(&mut built.annotations);
        let opened = Opened {
            doc: built.into_document(),
            fonts: Some(fonts),
            origins,
            annotations,
        };
        (opened, notes)
    }
}

/// A compiled drawing, or the syntax and compile errors that stopped it.
pub type Compiled = std::result::Result<Drawing, Vec<Diag>>;

/// Compile a .kaku drawing. Its font warnings go to `warn`.
pub fn compile(input: &Input, opts: &Options, warn: &mut dyn FnMut(&str)) -> Result<Compiled> {
    let mut doc = match input.load()? {
        Ok(d) => d,
        Err(e) => return Ok(Err(e)),
    };
    let unmatched: Vec<Diag> = kaku::tokens::apply(&mut doc.token_sets, &opts.tokens)
        .into_iter()
        .map(|msg| {
            let mut d = Diag::error(0, format!("--token: {msg}"));
            d.line = None;
            d
        })
        .collect();
    if !unmatched.is_empty() {
        return Ok(Err(unmatched));
    }
    let (used, texts) = kaku::text_fonts(&doc, &opts.themes);
    let mut fallbacks: Vec<&'static str> = Vec::new();
    for t in &texts {
        for f in fonts::fallback_families(t) {
            if !fallbacks.contains(&f) {
                fallbacks.push(f);
            }
        }
    }
    let loaded = Fonts::load(&used, &fallbacks, &opts.font_options(input));
    for w in &loaded.warnings {
        warn(w);
    }
    let res = Res {
        doc: None,
        fonts: &loaded,
    };
    let name = input.stem();
    let ctx = kaku::Ctx {
        base_dir: input.base_dir(),
        name: &name,
        res: &res,
        themes: &opts.themes,
    };
    let built = match kaku::compile(&doc, &ctx) {
        Ok(b) => b,
        Err(e) => return Ok(Err(e)),
    };
    Ok(Ok(Drawing {
        built,
        fonts: loaded,
    }))
}

/// An opened file: for a compiled drawing, also the fonts its compilation
/// loaded and the .kaku line each layer came from.
pub struct Opened {
    pub doc: Document,
    pub fonts: Option<Fonts>,
    pub origins: HashMap<String, kaku::Origin>,
    /// What the drawing's `note`, `on` and `when` lines say (nothing for a
    /// .penpot file).
    pub annotations: kaku::notes::Annotations,
}

/// Compile a .kaku drawing, or open a .penpot file. A drawing's errors come
/// back as `Ok(Err(..))`. The fonts a compilation loaded keep their
/// warnings, for whoever uses them to show.
pub fn open(input: &Input, opts: &Options) -> Result<std::result::Result<Opened, Vec<Diag>>> {
    if input.is_kaku() {
        Ok(compile(input, opts, &mut |_| {})?.map(|d| d.open().0))
    } else {
        Ok(Ok(Opened {
            doc: input.open_penpot()?,
            fonts: None,
            origins: HashMap::new(),
            annotations: Default::default(),
        }))
    }
}

/// A drawing's theme names, as [`Options::themes`] takes them, and the one
/// applied when none is chosen (see [`kaku::tokens::theme_names`]). A
/// .penpot file has none; `None` when the drawing cannot be read or parsed.
pub fn theme_names(input: &Input) -> Option<(Vec<String>, Option<String>)> {
    if !input.is_kaku() {
        return Some((Vec::new(), None));
    }
    let doc = input.load().ok()?.ok()?;
    Some(kaku::tokens::theme_names(&doc.themes))
}

/// The fonts for `used` and `fallbacks`: `loaded` when it already has them
/// all (a drawing's compilation loads the same ones), otherwise loaded now.
/// The flag says whether they were loaded now.
pub fn fonts_for(
    input: &Input,
    loaded: Option<Fonts>,
    used: &[(String, String, String)],
    fallbacks: &[&str],
    opts: &Options,
) -> (Fonts, bool) {
    match loaded {
        Some(f) if f.covers(used, fallbacks) => (f, false),
        _ => (
            Fonts::load(used, fallbacks, &opts.font_options(input)),
            true,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_components_compile_with_their_own_paths_and_lines() {
        let dir = std::env::temp_dir().join(format!("kaku-open-imports-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("ds")).unwrap();
        let mut png = Vec::new();
        image::RgbImage::new(2, 2)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        std::fs::write(dir.join("ds/dot.png"), png).unwrap();
        std::fs::write(
            dir.join("ds/brand.kaku"),
            "component Badge 40x20 #D02425\n  image Dot 0,0 20x20 \"dot.png\"\n",
        )
        .unwrap();
        let path = dir.join("home.kaku");
        std::fs::write(
            &path,
            "# Home\nimport \"ds/brand.kaku\"\nboard Home 100x100\n  use Badge 0,0\n",
        )
        .unwrap();
        let drawing = compile(&Input::file(&path), &Options::default(), &mut |_| {})
            .unwrap()
            .unwrap_or_else(|e| panic!("{e:?}"));
        // The image is found next to the file that names it.
        assert_eq!(drawing.built.media.len(), 1);
        let pages: Vec<&str> = drawing
            .built
            .pages
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(pages, ["Page 1", "brand"]);
        // Shapes from the imported file say so, and point at the import.
        let dot = drawing
            .built
            .origins
            .values()
            .find(|o| o.path == "Badge/Dot")
            .unwrap();
        let (file, line) = dot.imported.clone().unwrap();
        assert!(file.ends_with("ds/brand.kaku"), "{file}");
        assert_eq!((line, dot.line), (2, 2));
        assert!(dot.place().ends_with("ds/brand.kaku:2"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_path_bytes_stand_for_gives_the_kind_label_and_base_dir() {
        let input = Input::bytes(Vec::new(), Some(PathBuf::from("art/pot.kaku")));
        assert!(input.is_kaku());
        assert_eq!(input.label(), "art/pot.kaku");
        assert_eq!(input.stem(), "pot");
        assert_eq!(input.base_dir(), Path::new("art"));
        let input = Input::bytes(Vec::new(), None);
        assert!(input.is_kaku());
        assert_eq!(input.label(), "<stdin>");
        assert_eq!(input.stem(), "drawing");
        assert_eq!(input.base_dir(), Path::new("."));
        assert!(!Input::bytes(b"PK\x03\x04zip".to_vec(), None).is_kaku());
        assert!(!Input::file(Path::new("design.penpot")).is_kaku());
    }
}

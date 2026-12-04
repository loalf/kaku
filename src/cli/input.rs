//! Reading the input: a .kaku drawing (compiled on the fly) or a .penpot
//! file, from a file or standard input, and the fonts it needs.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use base64::Engine;

use ::kaku::diag::Diag;
use ::kaku::document::Document;
use ::kaku::fonts::Fonts;
use ::kaku::model::{Page, Shape};
use ::kaku::render::Resources;
use ::kaku::{diag, fonts, kaku, penpot, render};

use super::args::{FontArgs, StdinArgs};

pub(crate) struct Res<'a> {
    pub(crate) doc: Option<&'a Document>,
    pub(crate) fonts: &'a Fonts,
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

    fn font_metrics(&self, family: &str, weight: &str, style: &str) -> (f64, f64) {
        self.fonts
            .face_id(family, weight, style)
            .and_then(|id| self.fonts.metrics(id))
            .map(|m| (m.ascent, m.descent))
            .unwrap_or((0.9, 0.25))
    }
}

pub(crate) fn collect_fonts(
    page: &Page,
    root: Option<&Shape>,
) -> (Vec<(String, String, String)>, Vec<&'static str>) {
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

pub(crate) fn is_kaku(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("kaku"))
}

/// The path that stands for standard input or output.
pub(crate) fn is_dash(path: &Path) -> bool {
    path.as_os_str() == "-"
}

/// Write `bytes` to `path`, or to standard output when it is `-`.
pub(crate) fn write_output(path: &Path, bytes: &[u8]) -> Result<()> {
    if is_dash(path) {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        out.write_all(bytes)
            .and_then(|_| out.flush())
            .context("cannot write to standard output")
    } else {
        std::fs::write(path, bytes).with_context(|| format!("cannot write {}", path.display()))
    }
}

/// The file to read: a path, or standard input (`-`) read up front.
pub(crate) struct Input {
    /// The file; for standard input, the --stdin-filename, if any.
    pub(crate) path: Option<PathBuf>,
    /// The bytes read from standard input.
    pub(crate) stdin: Option<Vec<u8>>,
    pub(crate) kaku: bool,
}

impl Input {
    pub(crate) fn new(arg: &Path, stdin: &StdinArgs) -> Result<Input> {
        if !is_dash(arg) {
            if stdin.stdin_filename.is_some() {
                bail!("--stdin-filename only applies when the input is `-`");
            }
            return Ok(Input {
                path: Some(arg.to_path_buf()),
                stdin: None,
                kaku: is_kaku(arg),
            });
        }
        use std::io::Read;
        let mut bytes = Vec::new();
        std::io::stdin()
            .read_to_end(&mut bytes)
            .context("cannot read standard input")?;
        let kaku = match &stdin.stdin_filename {
            Some(name) => is_kaku(name),
            // Penpot files are ZIP archives; anything else is taken as text.
            None => !bytes.starts_with(b"PK\x03\x04"),
        };
        Ok(Input {
            path: stdin.stdin_filename.clone(),
            stdin: Some(bytes),
            kaku,
        })
    }

    pub(crate) fn is_kaku(&self) -> bool {
        self.kaku
    }

    /// The name findings are reported under.
    pub(crate) fn label(&self) -> String {
        match &self.path {
            Some(p) => p.display().to_string(),
            None => "<stdin>".into(),
        }
    }

    /// The file name without its extension.
    pub(crate) fn stem(&self) -> String {
        let fallback = if self.stdin.is_some() {
            "drawing"
        } else {
            "output"
        };
        self.path
            .as_deref()
            .and_then(Path::file_stem)
            .map_or_else(|| fallback.into(), |s| s.to_string_lossy().to_string())
    }

    /// Where paths in the drawing (images) are relative to.
    pub(crate) fn base_dir(&self) -> &Path {
        self.path
            .as_deref()
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    }

    pub(crate) fn read_text(&self) -> Result<String> {
        match (&self.stdin, &self.path) {
            (Some(bytes), _) => {
                String::from_utf8(bytes.clone()).context("standard input is not UTF-8 text")
            }
            (None, Some(path)) => std::fs::read_to_string(path)
                .with_context(|| format!("cannot read {}", path.display())),
            (None, None) => unreachable!("an input is a file or standard input"),
        }
    }

    /// Open the input as a .penpot file.
    pub(crate) fn open_penpot(&self) -> Result<Document> {
        match (&self.stdin, &self.path) {
            (Some(bytes), _) => penpot::from_bytes(bytes.clone())
                .context("standard input is not a .penpot file (expected a ZIP archive)"),
            (None, Some(path)) => penpot::open(path),
            (None, None) => unreachable!("an input is a file or standard input"),
        }
    }
}

pub(crate) fn print_diags(diags: &[Diag], file: &str) {
    for d in diags {
        eprintln!("{}", d.format(file));
    }
}

/// A compiled drawing, and the fonts loaded to lay out its text (reused to
/// render or lint it).
pub(crate) struct Drawing {
    pub(crate) built: kaku::Built,
    pub(crate) fonts: Fonts,
}

impl Drawing {
    /// The drawing, opened to render, lint or describe, and the notes its
    /// compilation left for lint.
    pub(crate) fn open(self) -> (Opened, Vec<Diag>) {
        let Drawing { mut built, fonts } = self;
        let origins = std::mem::take(&mut built.origins);
        let notes = std::mem::take(&mut built.notes);
        let opened = Opened {
            doc: built.into_document(),
            fonts: Some(fonts),
            origins,
        };
        (opened, notes)
    }
}

pub(crate) type Compiled = std::result::Result<Drawing, Vec<Diag>>;

/// Compile a .kaku file. Syntax and compile errors come back as
/// diagnostics (`Ok(Err(..))`).
pub(crate) fn build_kaku(
    input: &Input,
    fonts: &FontArgs,
    show_font_warnings: bool,
) -> Result<Compiled> {
    let src = input.read_text()?;
    let doc = match kaku::parse(&src) {
        Ok(d) => d,
        Err(e) => return Ok(Err(e)),
    };
    let (used, texts) = kaku::text_fonts(&doc, &fonts.theme);
    let mut fallbacks: Vec<&'static str> = Vec::new();
    for t in &texts {
        for f in fonts::fallback_families(t) {
            if !fallbacks.contains(&f) {
                fallbacks.push(f);
            }
        }
    }
    let loaded = Fonts::load(&used, &fallbacks, &fonts.options(input));
    if show_font_warnings {
        for w in &loaded.warnings {
            eprintln!("warning: {w}");
        }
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
        themes: &fonts.theme,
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

/// `build_kaku`, with diagnostics printed and turned into an error.
pub(crate) fn build_kaku_or_fail(
    input: &Input,
    fonts: &FontArgs,
    show_font_warnings: bool,
) -> Result<Drawing> {
    match build_kaku(input, fonts, show_font_warnings)? {
        Ok(v) => Ok(v),
        Err(mut diags) => {
            diag::sort(&mut diags);
            let label = input.label();
            print_diags(&diags, &label);
            bail!(
                "{} error{} in {label}",
                diags.len(),
                if diags.len() == 1 { "" } else { "s" },
            )
        }
    }
}

/// An opened file: for a compiled drawing, also the fonts its compilation
/// loaded and the .kaku line each layer came from.
pub(crate) struct Opened {
    pub(crate) doc: Document,
    pub(crate) fonts: Option<Fonts>,
    pub(crate) origins: HashMap<String, kaku::Origin>,
}

/// Compile a .kaku drawing, or open a .penpot file.
pub(crate) fn open_input(input: &Input, fonts: &FontArgs) -> Result<Opened> {
    if input.is_kaku() {
        Ok(build_kaku_or_fail(input, fonts, false)?.open().0)
    } else {
        Ok(Opened {
            doc: input.open_penpot()?,
            fonts: None,
            origins: HashMap::new(),
        })
    }
}

/// The fonts for `used` and `fallbacks`: `loaded` when it already has them
/// all (a drawing's compilation loads the same ones), otherwise loaded now.
/// The flag says whether they were loaded now.
pub(crate) fn fonts_for(
    input: &Input,
    loaded: Option<Fonts>,
    used: &[(String, String, String)],
    fallbacks: &[&str],
    opts: &FontArgs,
) -> (Fonts, bool) {
    match loaded {
        Some(f) if f.covers(used, fallbacks) => (f, false),
        _ => (Fonts::load(used, fallbacks, &opts.options(input)), true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stdin_filename_gives_the_kind_label_and_base_dir() {
        let input = Input {
            path: Some(PathBuf::from("art/pot.kaku")),
            stdin: Some(Vec::new()),
            kaku: true,
        };
        assert_eq!(input.label(), "art/pot.kaku");
        assert_eq!(input.stem(), "pot");
        assert_eq!(input.base_dir(), Path::new("art"));
        let input = Input {
            path: None,
            stdin: Some(Vec::new()),
            kaku: true,
        };
        assert_eq!(input.label(), "<stdin>");
        assert_eq!(input.stem(), "drawing");
        assert_eq!(input.base_dir(), Path::new("."));
    }
}

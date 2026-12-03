//! kaku: write `.kaku` drawings, check them, and render them or `.penpot`
//! files to PNG, JPEG, WebP, PDF or SVG.

mod archive;
mod describe;
mod diag;
mod export;
mod figma;
mod fonts;
mod geom;
mod kaku;
mod lint;
mod model;
mod render;
mod view;
mod xml;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use clap::{Args, Parser, Subcommand};

use diag::{Diag, Level};

use archive::{Archive, PageInfo};
use export::Format;
use fonts::{FontOptions, Fonts};
use geom::Rect;
use model::{Page, Shape};
use render::{Renderer, Resources};

/// Penpot's default canvas color, used behind page exports.
const DEFAULT_PAGE_BACKGROUND: &str = "#E8E9EA";

/// Longest side, in pixels, of a preview (`--preview`, and `check`).
const DEFAULT_PREVIEW: u32 = 800;

#[derive(Parser, Debug)]
#[command(
    name = "kaku",
    version,
    about = "Render .kaku drawings and .penpot files (or one of their boards) to PNG, JPEG, WebP, PDF or SVG; check drawings for mistakes and build them into .penpot files",
    after_help = "Examples:\n  \
        kaku design.penpot --export design.png\n  \
        kaku --in design.penpot --export hero.png --export-scale 2\n  \
        kaku design.penpot --list\n  \
        kaku design.penpot --export-node \"Login screen\" --export login.pdf\n  \
        kaku design.penpot --export-node 813f5a49-092a-80c8-8005-a64ccf49b25a -e board.webp\n  \
        kaku drawing.kaku -e drawing.png        (render a .kaku drawing directly)\n  \
        kaku build drawing.kaku -o drawing.penpot\n  \
        kaku lint drawing.kaku\n  \
        kaku describe drawing.kaku              (the drawing as text: boxes, gaps, contrast)\n  \
        kaku figma drawing.kaku                 (for the Figma plugin in figma/)\n  \
        kaku check drawing.kaku -e drawing.png  (lint, then a preview if clean)\n  \
        kaku check drawing.kaku --diff          (also: what changed since the last image)\n  \
        kaku drawing.kaku --around Board/Logo -s 4 -e logo.png  (zoom in on a layer)",
    args_conflicts_with_subcommands = true,
    subcommand_negates_reqs = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// Input .penpot file (or a .kaku drawing, compiled on the fly); `-`
    /// reads it from standard input.
    #[arg(
        value_name = "INPUT",
        required_unless_present = "input_flag",
        conflicts_with = "input_flag"
    )]
    input: Option<PathBuf>,

    /// Input .penpot file (alternative to the positional argument).
    #[arg(short = 'i', long = "in", value_name = "PATH")]
    input_flag: Option<PathBuf>,

    #[command(flatten)]
    out: OutputArgs,

    /// List the pages and boards in the file (with their ids) and exit.
    #[arg(short = 'l', long = "list")]
    list: bool,

    #[command(flatten)]
    stdin: StdinArgs,

    #[command(flatten)]
    fonts: FontArgs,
}

/// How to read an input given as `-` (standard input).
#[derive(Args, Debug, Clone)]
struct StdinArgs {
    /// With input `-`: the file the text on standard input stands for. Its
    /// directory is where images are looked up, its name labels findings and
    /// names the drawing, and its extension says whether it is a .kaku
    /// drawing (without it, the content decides).
    #[arg(long = "stdin-filename", value_name = "PATH")]
    stdin_filename: Option<PathBuf>,
}

/// How `lint` prints its findings.
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
enum LintFormat {
    /// `file:line: level: layer: message` lines and a summary.
    Text,
    /// One JSON object with the findings and the counts.
    Json,
}

/// Which part of the file to render, and how to write it.
#[derive(Args, Debug, Clone)]
struct OutputArgs {
    /// Output file, or `-` for standard output. Defaults to the input name
    /// with the format's extension, in the current directory.
    #[arg(
        short = 'e',
        long = "export",
        visible_alias = "out",
        short_alias = 'o',
        value_name = "PATH"
    )]
    export: Option<PathBuf>,

    /// Output format. Defaults to the --export file extension, or png.
    #[arg(short = 't', long = "export-type", value_enum, value_name = "TYPE")]
    export_type: Option<Format>,

    /// Scale factor (2 = twice the size in pixels).
    #[arg(
        short = 's',
        long = "export-scale",
        default_value_t = 1.0,
        value_name = "N"
    )]
    export_scale: f64,

    /// Node or page to export, by id or exact name. Default: the first page with content.
    #[arg(short = 'n', long = "export-node", value_name = "ID|NAME")]
    export_node: Option<String>,

    /// Restrict --export-node name lookups to this page (id or name).
    #[arg(short = 'p', long = "page", value_name = "ID|NAME")]
    page: Option<String>,

    /// Background color (e.g. "#ffffff") or "none". Page exports default to the
    /// page's canvas color; node exports default to transparent.
    #[arg(short = 'b', long = "background", value_name = "COLOR|none")]
    background: Option<String>,

    /// Preview: fit the image within PX pixels on its longest side
    /// (default 800) and compress PNGs fast. For a quick, cheap look;
    /// PDF and SVG are not affected.
    #[arg(
        long = "preview",
        value_name = "PX",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "800",
        value_parser = clap::value_parser!(u32).range(16..)
    )]
    preview: Option<u32>,

    /// Render only this area, in canvas coordinates (the ones .kaku files and
    /// lint use), e.g. 120,40,200x80. The rest of the design stays in place
    /// around it.
    #[arg(
        long = "crop",
        value_name = "X,Y,WxH",
        value_parser = view::parse_crop,
        allow_hyphen_values = true,
        conflicts_with = "around"
    )]
    crop: Option<Rect>,

    /// Render only the area around a layer (id, path as lint prints it such
    /// as Board/Group/Layer, or a unique name), with --pad around it.
    #[arg(long = "around", value_name = "LAYER")]
    around: Option<String>,

    /// Margin around the --around layer, in canvas units.
    #[arg(
        long = "pad",
        value_name = "N",
        default_value_t = 24.0,
        requires = "around"
    )]
    pad: f64,

    /// Compare with an earlier image of the same view (default: the output
    /// file, read before it is overwritten). Prints the changed areas and the
    /// layers there, and writes them, before | after, to <output>.diff.png.
    #[arg(
        long = "diff",
        value_name = "OLD",
        num_args = 0..=1,
        require_equals = true
    )]
    diff: Option<Option<PathBuf>>,

    /// Also write where each visible layer is in the image, and the .kaku
    /// line it came from, as JSON (`-` for standard output). For editors
    /// that map a click on the image to the source.
    #[arg(long = "layers", value_name = "PATH")]
    layers: Option<PathBuf>,
}

impl OutputArgs {
    fn check(&self) -> Result<()> {
        if !(self.export_scale.is_finite() && self.export_scale > 0.0) {
            bail!("--export-scale must be a positive number");
        }
        if !(self.pad.is_finite() && self.pad >= 0.0) {
            bail!("--pad must be zero or more");
        }
        Ok(())
    }
}

#[derive(Args, Debug, Clone)]
struct FontArgs {
    /// Extra directory with font files (searched before downloading). Repeatable.
    #[arg(long = "fonts-dir", value_name = "DIR")]
    fonts_dir: Vec<PathBuf>,

    /// Never download fonts; use only --fonts-dir, the cache and system fonts.
    #[arg(long = "no-font-download")]
    no_font_download: bool,

    /// Print progress information.
    #[arg(short = 'v', long = "verbose")]
    verbose: bool,

    /// For .kaku drawings with design tokens: apply this theme instead of the
    /// active one (it replaces the active theme of its group). Repeatable.
    #[arg(long = "theme", value_name = "NAME")]
    theme: Vec<String>,
}

impl FontArgs {
    fn options(&self) -> FontOptions {
        FontOptions {
            download: !self.no_font_download,
            extra_dirs: self.fonts_dir.clone(),
            verbose: self.verbose,
        }
    }

    fn check(&self) -> Result<()> {
        for dir in &self.fonts_dir {
            if !dir.is_dir() {
                bail!("--fonts-dir {} is not a directory", dir.display());
            }
        }
        Ok(())
    }
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Compile a .kaku drawing into a .penpot file (see docs/kaku.md).
    Build {
        /// The .kaku drawing, or `-` for standard input.
        input: PathBuf,
        /// Output .penpot file, or `-` for standard output. Defaults to the
        /// input name, in the current directory.
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        output: Option<PathBuf>,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontArgs,
    },
    /// Write a .kaku drawing (or a .penpot file) as JSON for the kaku Figma
    /// plugin, which turns it into Figma layers (see figma/README.md).
    Figma {
        /// The .kaku drawing or .penpot file, or `-` for standard input.
        input: PathBuf,
        /// Output file, or `-` for standard output. Defaults to
        /// <input name>.figma.json, in the current directory.
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        output: Option<PathBuf>,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontArgs,
    },
    /// Check a .kaku drawing (or a .penpot file) for likely mistakes.
    Lint {
        /// The .kaku drawing or .penpot file, or `-` for standard input.
        input: PathBuf,
        /// Exit with status 1 on warnings too, not only on errors.
        #[arg(long)]
        strict: bool,
        /// Leave out hints (near-miss alignment, duplicate names).
        #[arg(long = "no-hints")]
        no_hints: bool,
        /// Output format.
        #[arg(long, value_enum, default_value_t = LintFormat::Text)]
        format: LintFormat,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontArgs,
    },
    /// Describe a drawing as text: every layer's box in its board's
    /// coordinates, measured text, colours and contrast, what it sits on and
    /// its distances to that shape's edges and to its neighbours. Answers
    /// most "how does it look" questions without rendering an image.
    Describe {
        /// The .kaku drawing or .penpot file, or `-` for standard input.
        input: PathBuf,
        /// Only this page (id or name).
        #[arg(short = 'p', long = "page", value_name = "ID|NAME")]
        page: Option<String>,
        /// Only this layer and what is inside it: an id, a path as lint
        /// prints it (Board/Group/Layer) or a unique name. A page's id or
        /// name (without --page) describes that whole page.
        #[arg(short = 'n', long = "node", value_name = "LAYER|PAGE")]
        node: Option<String>,
        /// Show only this many levels below the boards (or the --node).
        #[arg(long, value_name = "N")]
        depth: Option<usize>,
        /// Also draw a map of each board, COLS characters wide (default 60):
        /// one character per cell for the top-most shape there.
        #[arg(
            long,
            value_name = "COLS",
            num_args = 0..=1,
            require_equals = true,
            default_missing_value = "60",
            value_parser = clap::value_parser!(u16).range(8..=400)
        )]
        map: Option<u16>,
        /// Leave out the legend at the top.
        #[arg(long = "no-legend")]
        no_legend: bool,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontArgs,
    },
    /// Lint a drawing and, only if it has no errors, render a preview of it
    /// (800 px on the longest side): the review loop in one step.
    Check {
        /// The .kaku drawing or .penpot file, or `-` for standard input.
        input: PathBuf,
        /// Treat warnings as failures too: exit with status 1 and don't render.
        #[arg(long)]
        strict: bool,
        /// Leave out hints (near-miss alignment, duplicate names).
        #[arg(long = "no-hints")]
        no_hints: bool,
        /// Render at full size (--export-scale) instead of a preview.
        #[arg(long = "full-size", conflicts_with = "preview")]
        full_size: bool,
        #[command(flatten)]
        out: OutputArgs,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontArgs,
    },
}

struct Res<'a> {
    archive: Option<&'a Archive>,
    fonts: &'a Fonts,
}

impl Resources for Res<'_> {
    fn image_data_uri(&self, media_id: &str) -> Option<String> {
        let (bytes, mime) = self.archive?.media_bytes(media_id)?;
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

enum Target {
    Page(Page),
    Node(Page, String),
}

fn matches(id_or_name: &str, id: &str, name: &str) -> bool {
    id.eq_ignore_ascii_case(id_or_name) || name == id_or_name
}

fn find_page<'a>(archive: &'a Archive, sel: &str) -> Result<&'a PageInfo> {
    let found: Vec<&PageInfo> = archive
        .pages()
        .filter(|p| matches(sel, &p.id, &p.name))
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

fn select_target(archive: &Archive, cli: &OutputArgs) -> Result<Target> {
    let pages: Vec<&PageInfo> = match &cli.page {
        Some(sel) => vec![find_page(archive, sel)?],
        None => archive.pages().collect(),
    };

    let Some(sel) = &cli.export_node else {
        if let Some(info) = pages.first().filter(|_| cli.page.is_some()) {
            return Ok(Target::Page(archive.load_page(info)?));
        }
        for info in &pages {
            let page = archive.load_page(info)?;
            if page.has_content() {
                return Ok(Target::Page(page));
            }
        }
        bail!("the file has no page with content");
    };

    // A page id/name selects the whole page.
    if cli.page.is_none()
        && let Ok(info) = find_page(archive, sel)
    {
        return Ok(Target::Page(archive.load_page(info)?));
    }

    let mut by_name: Vec<(String, String, String, String)> = Vec::new();
    // Of several layers with the name, the one board at the top level: a
    // component's set of variants, whose mains have its name too.
    let mut top: Vec<(String, String)> = Vec::new();
    for info in &pages {
        let page = archive.load_page(info)?;
        if let Some(s) = page.get(sel).or_else(|| {
            page.objects
                .values()
                .find(|s| s.id.eq_ignore_ascii_case(sel))
        }) {
            let id = s.id.clone();
            return Ok(Target::Node(page, id));
        }
        for s in page
            .objects
            .values()
            .filter(|s| s.name == *sel && !s.is_root())
        {
            if s.parent_id.as_deref() == Some(model::ROOT_ID) {
                top.push((page.id.clone(), s.id.clone()));
            }
            by_name.push((
                page.id.clone(),
                page.name.clone(),
                s.id.clone(),
                s.kind.clone(),
            ));
        }
        if by_name.len() == 1 && cli.page.is_some() {
            break;
        }
    }
    match by_name.len() {
        0 => bail!("no node or page with id or name '{sel}' (use --list to see boards and pages)"),
        1 => {
            let (page_id, _, shape_id, _) = by_name.remove(0);
            let info = archive.pages().find(|p| p.id == page_id).unwrap();
            Ok(Target::Node(archive.load_page(info)?, shape_id))
        }
        _ if top.len() == 1 => {
            let (page_id, shape_id) = top.remove(0);
            let info = archive.pages().find(|p| p.id == page_id).unwrap();
            Ok(Target::Node(archive.load_page(info)?, shape_id))
        }
        n => {
            let mut lines: Vec<String> = by_name
                .iter()
                .take(10)
                .map(|(_, pname, id, kind)| format!("  {id}  {kind:<6} on page '{pname}'"))
                .collect();
            if n > 10 {
                lines.push(format!("  ... and {} more", n - 10));
            }
            bail!(
                "{n} nodes are named '{sel}'; use an id instead (or narrow with --page):\n{}",
                lines.join("\n")
            )
        }
    }
}

fn list(archive: &Archive) -> Result<()> {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    // Stop quietly when the reader goes away (e.g. piped into `head`).
    macro_rules! line {
        ($($arg:tt)*) => {
            if writeln!(out, $($arg)*).is_err() {
                return Ok(());
            }
        };
    }
    for file in &archive.files {
        if archive.files.len() > 1 {
            line!("file {}  {}", file.id, file.name);
        }
        for info in &file.pages {
            line!("page  {}  {}", info.id, info.name);
            let page = archive.load_page(info)?;
            for s in page.root_shapes() {
                let b = s.selrect();
                line!(
                    "  {:<6} {}  {}  ({}x{})",
                    if s.is_frame() {
                        "board"
                    } else {
                        s.kind.as_str()
                    },
                    s.id,
                    s.name,
                    geom::fmt_num(b.width.round()),
                    geom::fmt_num(b.height.round())
                );
            }
        }
    }
    Ok(())
}

fn collect_fonts(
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

fn background_for(cli: &OutputArgs, page: &Page, is_page: bool) -> Option<String> {
    match cli.background.as_deref() {
        Some("none") | Some("transparent") => None,
        Some(c) => Some(c.to_string()),
        None if is_page => Some(
            page.background
                .clone()
                .unwrap_or_else(|| DEFAULT_PAGE_BACKGROUND.into()),
        ),
        None => None,
    }
}

fn default_output(input: &Input, format: Format) -> PathBuf {
    PathBuf::from(format!("{}.{}", input.stem(), format.extension()))
}

fn is_kaku(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("kaku"))
}

/// The path that stands for standard input or output.
fn is_dash(path: &Path) -> bool {
    path.as_os_str() == "-"
}

/// Write `bytes` to `path`, or to standard output when it is `-`.
fn write_output(path: &Path, bytes: &[u8]) -> Result<()> {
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
struct Input {
    /// The file; for standard input, the --stdin-filename, if any.
    path: Option<PathBuf>,
    /// The bytes read from standard input.
    stdin: Option<Vec<u8>>,
    kaku: bool,
}

impl Input {
    fn new(arg: &Path, stdin: &StdinArgs) -> Result<Input> {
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

    fn is_kaku(&self) -> bool {
        self.kaku
    }

    /// The name findings are reported under.
    fn label(&self) -> String {
        match &self.path {
            Some(p) => p.display().to_string(),
            None => "<stdin>".into(),
        }
    }

    /// The file name without its extension.
    fn stem(&self) -> String {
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
    fn base_dir(&self) -> &Path {
        self.path
            .as_deref()
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    }

    fn read_text(&self) -> Result<String> {
        match (&self.stdin, &self.path) {
            (Some(bytes), _) => {
                String::from_utf8(bytes.clone()).context("standard input is not UTF-8 text")
            }
            (None, Some(path)) => std::fs::read_to_string(path)
                .with_context(|| format!("cannot read {}", path.display())),
            (None, None) => unreachable!("an input is a file or standard input"),
        }
    }

    fn open_archive(&self) -> Result<Archive> {
        match (&self.stdin, &self.path) {
            (Some(bytes), _) => Archive::from_bytes(bytes.clone())
                .context("standard input is not a .penpot file (expected a ZIP archive)"),
            (None, Some(path)) => Archive::open(path),
            (None, None) => unreachable!("an input is a file or standard input"),
        }
    }
}

fn print_diags(diags: &[Diag], file: &str) {
    for d in diags {
        eprintln!("{}", d.format(file));
    }
}

/// A compiled drawing: the .penpot bytes, where each layer came from, and
/// the fonts loaded to lay out its text (reused to render or lint it).
type Built = (Vec<u8>, HashMap<String, kaku::Origin>, Fonts, Vec<Diag>);
type Compiled = std::result::Result<Built, Vec<Diag>>;

/// Compile a .kaku file into .penpot bytes. Syntax and compile errors come
/// back as diagnostics (`Ok(Err(..))`).
fn build_kaku(input: &Input, fonts: &FontArgs, show_font_warnings: bool) -> Result<Compiled> {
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
    let loaded = Fonts::load(&used, &fallbacks, &fonts.options());
    if show_font_warnings {
        for w in &loaded.warnings {
            eprintln!("warning: {w}");
        }
    }
    let res = Res {
        archive: None,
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
    let bytes = kaku::to_zip(&built)?;
    Ok(Ok((bytes, built.origins, loaded, built.notes)))
}

/// `build_kaku`, with diagnostics printed and turned into an error.
fn build_kaku_or_fail(input: &Input, fonts: &FontArgs, show_font_warnings: bool) -> Result<Built> {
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
struct Opened {
    archive: Archive,
    fonts: Option<Fonts>,
    origins: HashMap<String, kaku::Origin>,
}

/// Open a .penpot file, or compile a .kaku drawing.
fn open_input(input: &Input, fonts: &FontArgs) -> Result<Opened> {
    if input.is_kaku() {
        let (bytes, origins, loaded, _) = build_kaku_or_fail(input, fonts, false)?;
        Ok(Opened {
            archive: Archive::from_bytes(bytes)?,
            fonts: Some(loaded),
            origins,
        })
    } else {
        Ok(Opened {
            archive: input.open_archive()?,
            fonts: None,
            origins: HashMap::new(),
        })
    }
}

/// The fonts for `used` and `fallbacks`: `loaded` when it already has them
/// all (a drawing's compilation loads the same ones), otherwise loaded now.
/// The flag says whether they were loaded now.
fn fonts_for(
    loaded: Option<Fonts>,
    used: &[(String, String, String)],
    fallbacks: &[&str],
    opts: &FontArgs,
) -> (Fonts, bool) {
    match loaded {
        Some(f) if f.covers(used, fallbacks) => (f, false),
        _ => (Fonts::load(used, fallbacks, &opts.options()), true),
    }
}

fn build_cmd(input: &Input, output: Option<PathBuf>, fonts: &FontArgs) -> Result<()> {
    fonts.check()?;
    if !input.is_kaku() {
        bail!("build takes a .kaku drawing, not {}", input.label());
    }
    let (bytes, _, _, _) = build_kaku_or_fail(input, fonts, true)?;
    let output = output.unwrap_or_else(|| PathBuf::from(format!("{}.penpot", input.stem())));
    write_output(&output, &bytes)?;
    if fonts.verbose {
        eprintln!("wrote {} ({} bytes)", output.display(), bytes.len());
    }
    Ok(())
}

fn figma_cmd(input: &Input, output: Option<PathBuf>, font_args: &FontArgs) -> Result<()> {
    font_args.check()?;
    let opened = open_input(input, font_args)?;
    // Fonts only matter for layers drawn as SVG (imported SVG content).
    let fonts = match opened.fonts {
        Some(f) => f,
        None => Fonts::load(&[], &[], &font_args.options()),
    };
    let res = Res {
        archive: Some(&opened.archive),
        fonts: &fonts,
    };
    let name = opened
        .archive
        .files
        .first()
        .map(|f| f.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| input.stem());
    let converted = figma::convert(&opened.archive, &name, &res)?;
    for w in &converted.warnings {
        eprintln!("warning: {w}");
    }
    let output = output.unwrap_or_else(|| PathBuf::from(format!("{}.figma.json", input.stem())));
    let bytes = serde_json::to_vec(&converted.json)?;
    write_output(&output, &bytes)?;
    if font_args.verbose {
        eprintln!("wrote {} ({} bytes)", output.display(), bytes.len());
    }
    Ok(())
}

struct DescribeArgs {
    page: Option<String>,
    node: Option<String>,
    no_legend: bool,
    opts: describe::Options,
}

/// The pages `describe` looks at, and the layer to find on them. As when
/// rendering, a page id or name given to `-n` (without `--page`) selects
/// that whole page.
fn describe_scope<'a, 's>(
    archive: &'a Archive,
    page: Option<&str>,
    node: Option<&'s str>,
) -> Result<(Vec<&'a PageInfo>, Option<&'s str>)> {
    if page.is_none()
        && let Some(sel) = node
        && let Ok(info) = find_page(archive, sel)
    {
        return Ok((vec![info], None));
    }
    let pages = match page {
        Some(sel) => vec![find_page(archive, sel)?],
        None => archive.pages().collect(),
    };
    Ok((pages, node))
}

fn describe_cmd(input: &Input, args: &DescribeArgs, font_args: &FontArgs) -> Result<()> {
    font_args.check()?;
    let opened = open_input(input, font_args)?;
    let archive = &opened.archive;
    let (pages, node) = describe_scope(archive, args.page.as_deref(), args.node.as_deref())?;
    let mut loaded_pages = Vec::new();
    for info in &pages {
        loaded_pages.push(archive.load_page(info)?);
    }
    // Text is measured with the real fonts, as lint and the renderer do.
    let mut used = Vec::new();
    let mut fallbacks: Vec<&'static str> = Vec::new();
    for page in &loaded_pages {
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
    let (fonts, fresh) = fonts_for(opened.fonts, &used, &fallbacks, font_args);
    if fresh {
        for w in &fonts.warnings {
            eprintln!("warning: {w}");
        }
    }
    let res = Res {
        archive: Some(archive),
        fonts: &fonts,
    };

    let mut out = String::new();
    if !args.no_legend {
        out.push_str(describe::LEGEND);
        out.push('\n');
    }
    let mut found = false;
    let variants = describe::variants(&loaded_pages);
    let many = loaded_pages.iter().filter(|p| p.has_content()).count() > 1;
    for page in &loaded_pages {
        if !page.has_content() {
            continue;
        }
        let root = match node {
            Some(sel) => {
                let layers = view::layers(page);
                match view::find_layer(&layers, sel) {
                    Ok(l) => Some(l.shape.id.clone()),
                    // Look on the other pages before giving up.
                    Err(e) if loaded_pages.len() == 1 => return Err(e),
                    Err(_) => continue,
                }
            }
            None => None,
        };
        found = true;
        if many && node.is_none() {
            out.push_str(&format!("page {}\n", page.name));
        }
        describe::describe(
            page,
            root.as_deref(),
            &opened.origins,
            &variants,
            &res,
            &args.opts,
            &mut out,
        );
        if node.is_some() {
            break;
        }
    }
    if !found {
        match node {
            Some(sel) => bail!("no visible layer or page with id, path or name '{sel}'"),
            None => bail!("the file has no page with content"),
        }
    }
    use std::io::Write;
    let mut stdout = std::io::stdout().lock();
    // Stop quietly when the reader goes away (e.g. piped into `head`).
    let _ = stdout.write_all(out.as_bytes());
    Ok(())
}

/// Lint `input` and print the findings and a summary. Returns whether it
/// passed (no errors; no warnings either with `strict`) and, when it
/// compiled, the file and its fonts, ready to render.
fn lint_report(
    input: &Input,
    strict: bool,
    no_hints: bool,
    format: LintFormat,
    fonts: &FontArgs,
) -> Result<(bool, Option<Opened>)> {
    fonts.check()?;
    let label = input.label();
    let (archive, origins, compiled_fonts, notes) = if input.is_kaku() {
        match build_kaku(input, fonts, true)? {
            Ok((bytes, origins, loaded, notes)) => {
                (Archive::from_bytes(bytes)?, origins, Some(loaded), notes)
            }
            Err(mut diags) => {
                diag::sort(&mut diags);
                print_lint(&diags, &label, format, false, false);
                return Ok((false, None));
            }
        }
    } else {
        (input.open_archive()?, HashMap::new(), None, Vec::new())
    };

    let mut used = Vec::new();
    let mut fallbacks: Vec<&'static str> = Vec::new();
    for info in archive.pages() {
        let page = archive.load_page(info)?;
        let (u, f) = collect_fonts(&page, None);
        used.extend(u);
        for f in f {
            if !fallbacks.contains(&f) {
                fallbacks.push(f);
            }
        }
    }
    used.sort();
    used.dedup();
    let (loaded, fresh) = fonts_for(compiled_fonts, &used, &fallbacks, fonts);
    if fresh && !input.is_kaku() {
        for w in &loaded.warnings {
            eprintln!("warning: {w}");
        }
    }
    let res = Res {
        archive: Some(&archive),
        fonts: &loaded,
    };
    let mut diags = lint::lint(&archive, &origins, &res)?;
    diags.extend(notes);
    diag::sort(&mut diags);
    if no_hints {
        diags.retain(|d| d.level != Level::Hint);
    }
    print_lint(&diags, &label, format, true, !no_hints);
    let count = |l: Level| diags.iter().filter(|d| d.level == l).count();
    let passed = count(Level::Error) == 0 && !(strict && count(Level::Warning) > 0);
    Ok((
        passed,
        Some(Opened {
            archive,
            fonts: Some(loaded),
            origins,
        }),
    ))
}

/// Print lint findings and their summary as `format` says. `compiled` is
/// false when the findings are the compile errors that stopped the lint;
/// `with_hints` whether the summary counts hints.
fn print_lint(diags: &[Diag], label: &str, format: LintFormat, compiled: bool, with_hints: bool) {
    let count = |l: Level| diags.iter().filter(|d| d.level == l).count();
    let (errors, warnings, hints) = (
        count(Level::Error),
        count(Level::Warning),
        count(Level::Hint),
    );
    match format {
        LintFormat::Json => {
            let findings: Vec<serde_json::Value> = diags
                .iter()
                .map(|d| {
                    serde_json::json!({
                        "line": d.line,
                        "level": d.level.to_string(),
                        "layer": d.layer(),
                        "message": d.msg,
                    })
                })
                .collect();
            let report = serde_json::json!({
                "file": label,
                "compiled": compiled,
                "findings": findings,
                "errors": errors,
                "warnings": warnings,
                "hints": hints,
            });
            println!("{report}");
        }
        LintFormat::Text => {
            for d in diags {
                println!("{}", d.format(label));
            }
            let plural = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
            if diags.is_empty() {
                println!("no issues found");
            } else if !compiled {
                println!("{}", plural(errors, "error"));
            } else {
                let mut parts = vec![plural(errors, "error"), plural(warnings, "warning")];
                if with_hints {
                    parts.push(plural(hints, "hint"));
                }
                println!("{}", parts.join(", "));
            }
        }
    }
}

fn lint_cmd(
    input: &Input,
    strict: bool,
    no_hints: bool,
    format: LintFormat,
    fonts: &FontArgs,
) -> Result<ExitCode> {
    let (passed, _) = lint_report(input, strict, no_hints, format, fonts)?;
    Ok(if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Lint, then render a preview only if the lint passed: one process, one
/// compilation and one font load.
fn check_cmd(
    input: &Input,
    strict: bool,
    no_hints: bool,
    full_size: bool,
    out: &OutputArgs,
    fonts: &FontArgs,
) -> Result<ExitCode> {
    out.check()?;
    if out.export.as_deref().is_some_and(is_dash) {
        bail!("check prints its report on standard output; export to a file, or use `kaku -e -`");
    }
    let (passed, opened) = lint_report(input, strict, no_hints, LintFormat::Text, fonts)?;
    let Some(opened) = opened.filter(|_| passed) else {
        println!(
            "not rendered: fix the errors{} first",
            if strict { " and warnings" } else { "" }
        );
        return Ok(ExitCode::FAILURE);
    };
    let preview = if full_size {
        None
    } else {
        Some(out.preview.unwrap_or(DEFAULT_PREVIEW))
    };
    let written = render(input, opened, true, out, preview, fonts)?;
    println!("wrote {written}");
    for line in &written.report {
        println!("{line}");
    }
    Ok(ExitCode::SUCCESS)
}

/// What `render` wrote.
struct Written {
    path: PathBuf,
    width: f64,
    height: f64,
    /// Lines to print about it (the --diff result).
    report: Vec<String>,
}

impl std::fmt::Display for Written {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let path = if is_dash(&self.path) {
            "standard output".to_string()
        } else {
            self.path.display().to_string()
        };
        write!(f, "{path} ({}x{} px)", self.width, self.height)
    }
}

/// Scale that fits `width` x `height` (already at `scale`) within `max_px`
/// pixels on the longest side. Only ever shrinks.
fn preview_scale(width: f64, height: f64, scale: f64, max_px: u32) -> f64 {
    let longest = width.max(height) * scale;
    if longest > max_px as f64 {
        // A hair under, so that rounding up lands on `max_px`, not above it.
        scale * max_px as f64 / longest * (1.0 - 1e-9)
    } else {
        scale
    }
}

/// Render the target `out` selects from the opened file and write it. Its
/// fonts are reused when they cover what the target needs; their warnings
/// are printed unless `font_warnings_shown`.
fn render(
    input: &Input,
    opened: Opened,
    font_warnings_shown: bool,
    out: &OutputArgs,
    preview: Option<u32>,
    font_args: &FontArgs,
) -> Result<Written> {
    let format = out
        .export_type
        .or_else(|| out.export.as_deref().and_then(Format::from_path))
        .unwrap_or(Format::Png);
    let output = out
        .export
        .clone()
        .unwrap_or_else(|| default_output(input, format));
    let raster = matches!(format, Format::Png | Format::Jpeg | Format::Webp);
    if out.diff.is_some() && !raster {
        bail!("--diff compares images: export PNG, JPEG or WebP");
    }
    if out.diff.is_some() && is_dash(&output) {
        bail!("--diff needs an output file to write next to; it cannot export to `-`");
    }
    if is_dash(&output) && out.layers.as_deref().is_some_and(is_dash) {
        bail!("the image and --layers cannot both go to standard output");
    }
    let Opened {
        archive,
        fonts: loaded,
        origins,
    } = opened;
    let archive = &archive;

    let target = select_target(archive, out)?;
    let (page, node_id) = match &target {
        Target::Page(p) => (p, None),
        Target::Node(p, id) => (p, Some(id.as_str())),
    };
    let node = node_id.and_then(|id| page.get(id));
    let is_page = node.is_none_or(|n| n.is_root());
    if font_args.verbose {
        match node.filter(|n| !n.is_root()) {
            Some(n) => eprintln!(
                "rendering {} '{}' ({}) from page '{}'",
                n.kind, n.name, n.id, page.name
            ),
            None => eprintln!("rendering page '{}'", page.name),
        }
    }

    let (used, fallbacks) = collect_fonts(page, node.filter(|n| !n.is_root()));
    let (fonts, fresh) = fonts_for(loaded, &used, &fallbacks, font_args);
    if fresh || !font_warnings_shown {
        for w in &fonts.warnings {
            eprintln!("warning: {w}");
        }
    }

    let res = Res {
        archive: Some(archive),
        fonts: &fonts,
    };
    let layers = view::layers(page);
    let crop = match &out.around {
        Some(sel) => {
            let layer = view::find_layer(&layers, sel)?;
            Some(
                render::bounds::get_object_bounds(page, layer.shape, false)
                    .expand(out.pad, out.pad),
            )
        }
        None => out.crop,
    };
    let renderer = Renderer::new(page, &res);
    let background = background_for(out, page, is_page);
    let rendered = match node.filter(|n| !n.is_root()) {
        Some(n) => renderer.render_object(n, background.as_deref(), crop),
        None => renderer.render_page(background.as_deref(), crop),
    };
    for w in renderer.take_warnings() {
        eprintln!("warning: {w}");
    }
    drop(renderer);

    // A preview only changes raster output: PDF and SVG keep their size.
    let preview = preview.filter(|_| raster);
    let scale = match preview {
        Some(px) => preview_scale(rendered.width, rendered.height, out.export_scale, px),
        None => out.export_scale,
    };
    let bytes = export::encode(&rendered.svg, format, scale, preview.is_some(), fonts)?;
    // Read the earlier image before the new one may overwrite it.
    let old = match &out.diff {
        Some(old) => {
            let path = old.clone().unwrap_or_else(|| output.clone());
            Some((std::fs::read(&path).ok(), path))
        }
        None => None,
    };
    write_output(&output, &bytes)?;
    if let Some(path) = &out.layers {
        let root = node.filter(|n| !n.is_root()).map(|n| n.id.as_str());
        let map = layer_map(page, root, &origins, &rendered, scale);
        write_output(path, format!("{map}\n").as_bytes())?;
    }
    let report = match old {
        Some((old_bytes, old_path)) => diff_report(
            old_bytes.as_deref(),
            &old_path,
            &bytes,
            &output,
            (rendered.x, rendered.y, scale),
            &layers,
            &origins,
        )?,
        None => Vec::new(),
    };
    Ok(Written {
        path: output,
        width: (rendered.width * scale).ceil(),
        height: (rendered.height * scale).ceil(),
        report,
    })
}

/// `--layers`: the rendered view and its visible layers, topmost last, with
/// their boxes in canvas coordinates. A canvas point (cx, cy) is at image
/// pixel ((cx - x) * scale, (cy - y) * scale).
fn layer_map(
    page: &Page,
    root: Option<&str>,
    origins: &HashMap<String, kaku::Origin>,
    rendered: &render::RenderedSvg,
    scale: f64,
) -> serde_json::Value {
    let layers: Vec<serde_json::Value> = view::paint_order(page, root)
        .iter()
        .map(|l| {
            let b = l.shape.points_rect();
            serde_json::json!({
                "id": l.shape.id,
                "path": l.path,
                "kind": if l.shape.is_frame() { "board" } else { l.shape.kind.as_str() },
                "line": origins.get(&l.shape.id).map(|o| o.line),
                "x": b.x,
                "y": b.y,
                "width": b.width,
                "height": b.height,
            })
        })
        .collect();
    serde_json::json!({
        "x": rendered.x,
        "y": rendered.y,
        "width": rendered.width,
        "height": rendered.height,
        "scale": scale,
        "layers": layers,
    })
}

/// Where `--diff` writes the changed areas: `<output stem>.diff.png`.
fn diff_output(output: &Path) -> PathBuf {
    let stem = output
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "output".into());
    output.with_file_name(format!("{stem}.diff.png"))
}

/// Compare the new image with the earlier one: the lines to print, and
/// the before | after image of the changed areas, written next to `output`.
/// `origin` is the canvas point at the image's top-left corner and the scale.
fn diff_report(
    old: Option<&[u8]>,
    old_path: &Path,
    new: &[u8],
    output: &Path,
    origin: (f64, f64, f64),
    layers: &[view::Layer],
    origins: &HashMap<String, kaku::Origin>,
) -> Result<Vec<String>> {
    const MAX_AREAS: usize = 8;
    let Some(old) = old else {
        return Ok(vec![format!(
            "diff: no earlier image at {}; nothing to compare",
            old_path.display()
        )]);
    };
    let old = image::load_from_memory(old)
        .with_context(|| format!("--diff: cannot read {} as an image", old_path.display()))?
        .to_rgba8();
    let new = image::load_from_memory(new)
        .context("internal error: cannot decode the new image")?
        .to_rgba8();
    if old.dimensions() != new.dimensions() {
        return Ok(vec![format!(
            "diff: the size changed from {}x{} to {}x{} px (another view, scale or \
             layout), so the images cannot be compared pixel by pixel",
            old.width(),
            old.height(),
            new.width(),
            new.height()
        )]);
    }
    let changes = view::changes(&old, &new);
    if changes.areas.is_empty() {
        return Ok(vec![format!("diff: no change from {}", old_path.display())]);
    }
    let (x, y, scale) = origin;
    let total = new.width() as f64 * new.height() as f64;
    let n = changes.areas.len();
    let mut lines = vec![format!(
        "diff: {n} changed area{} from {} ({:.1}% of the pixels); as --crop values:",
        if n == 1 { "" } else { "s" },
        old_path.display(),
        changes.pixels as f64 * 100.0 / total
    )];
    for area in changes.areas.iter().take(MAX_AREAS) {
        let r = view::to_canvas(*area, x, y, scale);
        let names = view::layers_at(layers, origins, r, 3);
        lines.push(format!("  {}  {}", view::crop_str(r), names.join(", ")));
    }
    if n > MAX_AREAS {
        lines.push(format!("  ... and {} more", n - MAX_AREAS));
    }
    let shown = &changes.areas[..n.min(MAX_AREAS)];
    let img = view::before_after(&old, &new, shown);
    let path = diff_output(output);
    let png = export::png_fast(img.width(), img.height(), img.as_raw())?;
    std::fs::write(&path, png).with_context(|| format!("cannot write {}", path.display()))?;
    lines.push(format!(
        "wrote {} (before | after, one row per area{}, {}x{} px)",
        path.display(),
        if n > MAX_AREAS { " listed" } else { "" },
        img.width(),
        img.height()
    ));
    Ok(lines)
}

fn run(cli: Cli) -> Result<()> {
    let input = cli
        .input
        .clone()
        .or(cli.input_flag.clone())
        .ok_or_else(|| anyhow!("no input file"))?;
    cli.out.check()?;
    cli.fonts.check()?;
    let input = Input::new(&input, &cli.stdin)?;
    let opened = open_input(&input, &cli.fonts)?;

    if cli.list {
        return list(&opened.archive);
    }

    let written = render(&input, opened, false, &cli.out, cli.out.preview, &cli.fonts)?;
    if cli.fonts.verbose {
        eprintln!("wrote {written}");
    }
    for line in &written.report {
        println!("{line}");
    }
    Ok(())
}

fn main() -> ExitCode {
    let mut cli = Cli::parse();
    let result = match cli.command.take() {
        Some(Command::Build {
            input,
            output,
            stdin,
            fonts,
        }) => Input::new(&input, &stdin)
            .and_then(|input| build_cmd(&input, output, &fonts))
            .map(|_| ExitCode::SUCCESS),
        Some(Command::Figma {
            input,
            output,
            stdin,
            fonts,
        }) => Input::new(&input, &stdin)
            .and_then(|input| figma_cmd(&input, output, &fonts))
            .map(|_| ExitCode::SUCCESS),
        Some(Command::Lint {
            input,
            strict,
            no_hints,
            format,
            stdin,
            fonts,
        }) => Input::new(&input, &stdin)
            .and_then(|input| lint_cmd(&input, strict, no_hints, format, &fonts)),
        Some(Command::Describe {
            input,
            page,
            node,
            depth,
            map,
            no_legend,
            stdin,
            fonts,
        }) => {
            let args = DescribeArgs {
                page,
                node,
                no_legend,
                opts: describe::Options {
                    depth,
                    map: map.map(usize::from),
                },
            };
            Input::new(&input, &stdin)
                .and_then(|input| describe_cmd(&input, &args, &fonts))
                .map(|_| ExitCode::SUCCESS)
        }
        Some(Command::Check {
            input,
            strict,
            no_hints,
            full_size,
            out,
            stdin,
            fonts,
        }) => Input::new(&input, &stdin)
            .and_then(|input| check_cmd(&input, strict, no_hints, full_size, &out, &fonts)),
        None => run(cli).map(|_| ExitCode::SUCCESS),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describe_node_can_be_a_page() {
        let built = kaku::tests_support::build(
            "page Screens\nboard Home 100x100\n  rect Card 0,0 50x50\npage Components\ncomponent Card 50x50\n  rect Box 0,0 10x10\n",
        )
        .unwrap();
        let archive = Archive::from_bytes(kaku::to_zip(&built).unwrap()).unwrap();
        let names = |pages: &[&PageInfo]| pages.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        // A page name selects the page, and no layer.
        let (pages, node) = describe_scope(&archive, None, Some("Components")).unwrap();
        assert_eq!(names(&pages), ["Components"]);
        assert_eq!(node, None);
        // Any other name is a layer, looked for on every page.
        let (pages, node) = describe_scope(&archive, None, Some("Home/Card")).unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(node, Some("Home/Card"));
        // With --page, -n is a layer on that page, even if a page has its name.
        let (pages, node) = describe_scope(&archive, Some("Screens"), Some("Components")).unwrap();
        assert_eq!(names(&pages), ["Screens"]);
        assert_eq!(node, Some("Components"));
    }

    #[test]
    fn stdin_and_stdout_options() {
        let cli = Cli::try_parse_from([
            "kaku",
            "lint",
            "-",
            "--stdin-filename",
            "d/a.kaku",
            "--format",
            "json",
        ])
        .unwrap();
        let Some(Command::Lint {
            input,
            stdin,
            format,
            ..
        }) = cli.command
        else {
            panic!("not a lint command");
        };
        assert!(is_dash(&input));
        assert_eq!(stdin.stdin_filename.as_deref(), Some(Path::new("d/a.kaku")));
        assert_eq!(format, LintFormat::Json);
        // `-` is taken as the input and as the output, not as a flag.
        let cli = Cli::try_parse_from(["kaku", "-", "-e", "-", "-t", "svg"]).unwrap();
        assert!(cli.input.as_deref().is_some_and(is_dash));
        assert!(cli.out.export.as_deref().is_some_and(is_dash));
    }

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

    #[test]
    fn preview_scale_only_shrinks_to_the_limit() {
        // 1390x724 at 1x into 800 px: the long side becomes exactly 800.
        let s = preview_scale(1390.0, 724.0, 1.0, 800);
        assert_eq!((1390.0 * s).ceil(), 800.0);
        assert_eq!((724.0 * s).ceil(), 417.0);
        // Portrait, and an export scale that is applied first.
        let s = preview_scale(360.0, 450.0, 4.0, 800);
        assert_eq!((450.0 * s).ceil(), 800.0);
        // Already small enough: unchanged.
        assert_eq!(preview_scale(480.0, 360.0, 1.0, 800), 1.0);
        assert_eq!(preview_scale(400.0, 400.0, 2.0, 800), 2.0);
    }

    #[test]
    fn check_takes_output_options() {
        let cli = Cli::try_parse_from([
            "kaku",
            "check",
            "a.kaku",
            "-e",
            "a.png",
            "--preview=600",
            "--strict",
        ])
        .unwrap();
        let Some(Command::Check { out, strict, .. }) = cli.command else {
            panic!("not a check command");
        };
        assert_eq!(out.preview, Some(600));
        assert!(strict);
        // `--preview` takes its size only with `=`, so it never swallows the input.
        let cli = Cli::try_parse_from(["kaku", "--preview", "a.kaku"]).unwrap();
        assert_eq!(cli.out.preview, Some(DEFAULT_PREVIEW));
        assert_eq!(cli.input.as_deref(), Some(Path::new("a.kaku")));
        assert!(
            Cli::try_parse_from(["kaku", "check", "a.kaku", "--full-size", "--preview"]).is_err()
        );
    }
}

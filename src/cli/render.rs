//! The default command: render a page or a board to an image, PDF or SVG
//! and write it, with --diff and --layers; and --list. The drawing is the
//! library's ([`kaku::picture`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};

use ::kaku::document::Document;
use ::kaku::export::{self, Format};
use ::kaku::open::{self, Input, Opened};
use ::kaku::{kaku, picture, view};

use super::args::{Cli, FontArgs, OutputArgs};
use super::input::{default_output, is_dash, open_input, read_input, warn, write_output};

/// The pages and their top-level layers, then the drawing's themes (its
/// own and those it imports), the one applied by default marked `active`.
pub(crate) fn list(input: &Input, doc: &Document) -> Result<()> {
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
    for file in &doc.files {
        if doc.files.len() > 1 {
            line!("file {}  {}", file.id, file.name);
        }
        for info in &file.pages {
            line!("page  {}  {}", info.id, info.name);
            let page = doc.load_page(info)?;
            for s in page.root_shapes() {
                let b = s.selrect();
                line!(
                    "  {:<6} {}  {}  ({})",
                    if s.is_frame() {
                        "board"
                    } else {
                        s.kind.as_str()
                    },
                    s.id,
                    s.name,
                    picture::size_label(&b)
                );
            }
        }
    }
    // As a drawing writes them, so that editors read them the same way.
    if let Some((themes, active)) = open::theme_names(input) {
        for theme in themes {
            let shown = if theme.contains([' ', '"', '\\']) {
                format!("\"{}\"", theme.replace('\\', "\\\\").replace('"', "\\\""))
            } else {
                theme.clone()
            };
            let mark = if active.as_ref() == Some(&theme) {
                "  active"
            } else {
                ""
            };
            line!("theme  {shown}{mark}");
        }
    }
    Ok(())
}

/// What `render` wrote.
pub(crate) struct Written {
    pub(crate) path: PathBuf,
    pub(crate) width: f64,
    pub(crate) height: f64,
    /// Lines to print about it (the --diff result).
    pub(crate) report: Vec<String>,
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

/// Render the target `out` selects from the opened file and write it, with
/// its warnings printed. Its fonts are reused when they cover what the
/// target needs; their warnings are printed unless `font_warnings_shown`.
pub(crate) fn render(
    input: &Input,
    opened: Opened,
    font_warnings_shown: bool,
    out: &OutputArgs,
    preview: Option<u32>,
    font_args: &FontArgs,
) -> Result<Written> {
    let format = out.format();
    let output = out
        .export
        .clone()
        .unwrap_or_else(|| default_output(input, format.extension()));
    let raster = matches!(format, Format::Png | Format::Jpeg | Format::Webp);
    if out.outline_text && format != Format::Svg {
        bail!("--outline-text applies to SVG output: export with -t svg");
    }
    if out.diff.is_some() && !raster {
        bail!("--diff compares images: export PNG, JPEG or WebP");
    }
    if out.diff.is_some() && is_dash(&output) {
        bail!("--diff needs an output file to write next to; it cannot export to `-`");
    }
    if is_dash(&output) && out.layers.as_deref().is_some_and(is_dash) {
        bail!("the image and --layers cannot both go to standard output");
    }
    let drawn = picture::draw(
        input,
        opened,
        &out.picture(preview),
        &font_args.open_options(),
        font_warnings_shown,
        &mut |w| warn(w),
    )?;
    // Read the earlier image before the new one may overwrite it.
    let old = match &out.diff {
        Some(old) => {
            let path = old.clone().unwrap_or_else(|| output.clone());
            Some((std::fs::read(&path).ok(), path))
        }
        None => None,
    };
    write_output(&output, &drawn.bytes)?;
    if let Some(path) = &out.layers {
        write_output(path, format!("{}\n", drawn.layer_map()).as_bytes())?;
    }
    let report = match old {
        Some((old_bytes, old_path)) => diff_report(
            old_bytes.as_deref(),
            &old_path,
            &drawn.bytes,
            &output,
            (drawn.area.x, drawn.area.y, drawn.scale),
            &view::layers(&drawn.page),
            &drawn.origins,
        )?,
        None => Vec::new(),
    };
    let (width, height) = drawn.size();
    Ok(Written {
        path: output,
        width,
        height,
        report,
    })
}

/// Where `--diff` writes the changed areas: `<output stem>.diff.png`.
pub(crate) fn diff_output(output: &Path) -> PathBuf {
    let stem = output
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "output".into());
    output.with_file_name(format!("{stem}.diff.png"))
}

/// Compare the new image with the earlier one: the lines to print, and
/// the before | after image of the changed areas, written next to `output`.
/// `origin` is the canvas point at the image's top-left corner and the scale.
pub(crate) fn diff_report(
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

pub(crate) fn run(cli: Cli) -> Result<()> {
    let input = cli
        .input
        .clone()
        .or(cli.input_flag.clone())
        .ok_or_else(|| anyhow!("no input file"))?;
    cli.out.check()?;
    cli.fonts.check()?;
    let input = read_input(&input, &cli.stdin)?;
    let opened = open_input(&input, &cli.fonts.open_options())?;

    if cli.list {
        return list(&input, &opened.doc);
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

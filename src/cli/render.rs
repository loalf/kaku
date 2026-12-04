//! The default command: render a page or a board to an image, PDF or SVG,
//! with --crop, --around, --diff and --layers; and --list.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};

use ::kaku::export::{self, Format};
use ::kaku::model::Page;
use ::kaku::penpot::{Archive, PageInfo};
use ::kaku::render::Renderer;
use ::kaku::{geom, kaku, model, render, view};

use super::args::{Cli, FontArgs, OutputArgs};
use super::input::{
    Input, Opened, Res, collect_fonts, fonts_for, is_dash, open_input, write_output,
};

/// Penpot's default canvas color, used behind page exports.
pub(crate) const DEFAULT_PAGE_BACKGROUND: &str = "#E8E9EA";

pub(crate) enum Target {
    Page(Page),
    Node(Page, String),
}

pub(crate) fn select_target(archive: &Archive, cli: &OutputArgs) -> Result<Target> {
    let pages: Vec<&PageInfo> = match &cli.page {
        Some(sel) => vec![archive.find_page(sel)?],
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
        && let Ok(info) = archive.find_page(sel)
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

pub(crate) fn list(archive: &Archive) -> Result<()> {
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

pub(crate) fn background_for(cli: &OutputArgs, page: &Page, is_page: bool) -> Option<String> {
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

pub(crate) fn default_output(input: &Input, format: Format) -> PathBuf {
    PathBuf::from(format!("{}.{}", input.stem(), format.extension()))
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

/// Scale that fits `width` x `height` (already at `scale`) within `max_px`
/// pixels on the longest side. Only ever shrinks.
pub(crate) fn preview_scale(width: f64, height: f64, scale: f64, max_px: u32) -> f64 {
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
pub(crate) fn render(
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
    let (fonts, fresh) = fonts_for(input, loaded, &used, &fallbacks, font_args);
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
    let bytes = if out.outline_text {
        export::outline_text(&rendered.svg, fonts)?.into_bytes()
    } else {
        export::encode(&rendered.svg, format, scale, preview.is_some(), fonts)?
    };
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
pub(crate) fn layer_map(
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

#[cfg(test)]
mod tests {
    use super::*;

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
}

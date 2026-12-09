//! A page or board of an opened file as a picture: choosing it, rendering
//! it to PNG, JPEG, WebP, PDF or SVG bytes, and the map of where each layer
//! is in it. Also what there is to choose from.

use std::collections::HashMap;

use anyhow::{Result, bail};

use crate::document::{Document, PageInfo};
use crate::export::{self, Format};
use crate::geom::{self, Rect};
use crate::kaku;
use crate::model::{self, Page};
use crate::open::{self, Input, Opened, Res, collect_fonts, fonts_for};
use crate::render::{self, Renderer};
use crate::view;

/// Penpot's default canvas color, used behind page exports.
pub const DEFAULT_PAGE_BACKGROUND: &str = "#E8E9EA";

/// What to draw, and how.
#[derive(Debug, Clone)]
pub struct Options {
    pub format: Format,
    /// Image pixels per canvas unit.
    pub scale: f64,
    /// Fit raster output within this many pixels on its longest side (it
    /// only ever shrinks), and compress PNGs fast. PDF and SVG keep their
    /// size.
    pub preview: Option<u32>,
    /// The page to draw (id or name), or to look for `node` on.
    pub page: Option<String>,
    /// The layer or page to draw, by id or exact name. Without it and
    /// `page`, the first page with content.
    pub node: Option<String>,
    /// A color, or `none`/`transparent`. By default, pages have their
    /// canvas color and layers none.
    pub background: Option<String>,
    /// Only this area, in canvas coordinates.
    pub crop: Option<Rect>,
    /// Only the area around this layer (id, path or unique name), with
    /// `pad` around it.
    pub around: Option<String>,
    pub pad: f64,
    /// SVG output: text as outlines.
    pub outline_text: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            format: Format::Png,
            scale: 1.0,
            preview: None,
            page: None,
            node: None,
            background: None,
            crop: None,
            around: None,
            pad: 24.0,
            outline_text: false,
        }
    }
}

/// What to draw: a whole page, or one layer on it.
pub enum Target {
    Page(Page),
    Node(Page, String),
}

/// The page or layer `node` and `page` select (see [`Options`]).
pub fn select(doc: &Document, page: Option<&str>, node: Option<&str>) -> Result<Target> {
    let pages: Vec<&PageInfo> = match page {
        Some(sel) => vec![doc.find_page(sel)?],
        None => doc.pages().collect(),
    };

    let Some(sel) = node else {
        if let Some(info) = pages.first().filter(|_| page.is_some()) {
            return Ok(Target::Page(doc.load_page(info)?));
        }
        for info in &pages {
            let page = doc.load_page(info)?;
            if page.has_content() {
                return Ok(Target::Page(page));
            }
        }
        bail!("the file has no page with content");
    };

    // A page id/name selects the whole page.
    if page.is_none()
        && let Ok(info) = doc.find_page(sel)
    {
        return Ok(Target::Page(doc.load_page(info)?));
    }

    let mut by_name: Vec<(String, String, String, String)> = Vec::new();
    // Of several layers with the name, the one board at the top level: a
    // component's set of variants, whose mains have its name too.
    let mut top: Vec<(String, String)> = Vec::new();
    for info in &pages {
        let loaded = doc.load_page(info)?;
        if let Some(s) = loaded.get(sel).or_else(|| {
            loaded
                .objects
                .values()
                .find(|s| s.id.eq_ignore_ascii_case(sel))
        }) {
            let id = s.id.clone();
            return Ok(Target::Node(loaded, id));
        }
        for s in loaded
            .objects
            .values()
            .filter(|s| s.name == *sel && !s.is_root())
        {
            if s.parent_id.as_deref() == Some(model::ROOT_ID) {
                top.push((loaded.id.clone(), s.id.clone()));
            }
            by_name.push((
                loaded.id.clone(),
                loaded.name.clone(),
                s.id.clone(),
                s.kind.clone(),
            ));
        }
        if by_name.len() == 1 && page.is_some() {
            break;
        }
    }
    match by_name.len() {
        // A layer's path, as lint, describe and --around print it.
        0 if sel.contains('/') => {
            let mut near = Vec::new();
            for info in &pages {
                let loaded = doc.load_page(info)?;
                let layers = view::paint_order(&loaded, None);
                if let Some(l) = layers.iter().find(|l| l.path == sel) {
                    let id = l.shape.id.clone();
                    return Ok(Target::Node(loaded, id));
                }
                near.extend(
                    view::path_candidates(&layers, sel)
                        .iter()
                        .map(|l| l.path.clone()),
                );
            }
            if near.is_empty() {
                bail!(
                    "no node or page with id, name or path '{sel}' (use --list to see boards and pages)"
                )
            }
            near.truncate(5);
            bail!(
                "no layer with path '{sel}': a path names every layer on the way, as in {}",
                near.join(", ")
            )
        }
        0 => bail!("no node or page with id or name '{sel}' (use --list to see boards and pages)"),
        1 => {
            let (page_id, _, shape_id, _) = by_name.remove(0);
            let info = doc.pages().find(|p| p.id == page_id).unwrap();
            Ok(Target::Node(doc.load_page(info)?, shape_id))
        }
        _ if top.len() == 1 => {
            let (page_id, shape_id) = top.remove(0);
            let info = doc.pages().find(|p| p.id == page_id).unwrap();
            Ok(Target::Node(doc.load_page(info)?, shape_id))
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

/// The background to draw behind `page` (or a layer on it, when not
/// `is_page`), as [`Options::background`] says.
pub fn background_for(background: Option<&str>, page: &Page, is_page: bool) -> Option<String> {
    match background {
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

/// Scale that fits `width` x `height` (already at `scale`) within `max_px`
/// pixels on the longest side. Only ever shrinks.
pub fn preview_scale(width: f64, height: f64, scale: f64, max_px: u32) -> f64 {
    let longest = width.max(height) * scale;
    if longest > max_px as f64 {
        // A hair under, so that rounding up lands on `max_px`, not above it.
        scale * max_px as f64 / longest * (1.0 - 1e-9)
    } else {
        scale
    }
}

/// A page or layer rendered and encoded, before it is written anywhere.
pub struct Picture {
    pub bytes: Vec<u8>,
    pub page: Page,
    /// The layer drawn; `None` for the whole page.
    pub root: Option<String>,
    pub origins: HashMap<String, kaku::Origin>,
    /// What the drawing's `note`, `on` and `when` lines say.
    pub annotations: kaku::notes::Annotations,
    /// The canvas area the image shows.
    pub area: Rect,
    /// Image pixels per canvas unit.
    pub scale: f64,
}

impl Picture {
    /// The image's size in pixels.
    pub fn size(&self) -> (f64, f64) {
        (
            (self.area.width * self.scale).ceil(),
            (self.area.height * self.scale).ceil(),
        )
    }

    /// The rendered view and its visible layers, topmost last, with their
    /// boxes in canvas coordinates and the .kaku line each came from. A
    /// canvas point (cx, cy) is at image pixel ((cx - x) * scale,
    /// (cy - y) * scale). A layer with `note`, `on` or `when` lines has
    /// them as `notes`, and the page's own notes are `pageNotes`.
    pub fn layer_map(&self) -> serde_json::Value {
        let layers: Vec<serde_json::Value> = view::paint_order(&self.page, self.root.as_deref())
            .iter()
            .map(|l| {
                let b = l.shape.points_rect();
                let origin = self.origins.get(&l.shape.id);
                let mut layer = serde_json::json!({
                    "id": l.shape.id,
                    "path": l.path,
                    "kind": if l.shape.is_frame() { "board" } else { l.shape.kind.as_str() },
                    "line": origin.map(|o| o.line),
                    "x": b.x,
                    "y": b.y,
                    "width": b.width,
                    "height": b.height,
                });
                // From an imported file: its line is the `import` line, which
                // every imported layer shares, so `imported` says where in
                // that file it is written (the same for each copy of it).
                if let Some((file, line)) = origin.and_then(|o| o.imported.as_ref()) {
                    layer["imported"] = format!("{file}:{line}").into();
                }
                // The tokens its values come from, for the Tokens drawer.
                let mut tokens: Vec<&str> = l
                    .shape
                    .applied_tokens
                    .values()
                    .filter_map(|v| v.as_str())
                    .collect();
                tokens.sort_unstable();
                tokens.dedup();
                if !tokens.is_empty() {
                    layer["tokens"] = tokens.into();
                }
                // What it paints, for the drawer's contrast: the token of
                // its fill (a text's colour), and a shape's solid fill, so
                // the layer under a text is known even without a token.
                if let Some(t) = l.shape.applied_tokens.get("fill").and_then(|v| v.as_str()) {
                    layer["fillToken"] = t.into();
                }
                // Large text needs 3:1, not 4.5:1, as lint judges it.
                if l.shape.is_text() && crate::lint::large_text(l.shape) {
                    layer["large"] = true.into();
                }
                if !l.shape.is_text()
                    && let Some(f) = l.shape.fills.iter().rev().find(|f| !f.hidden).filter(|f| {
                        f.fill_color_gradient.is_none()
                            && f.fill_image.is_none()
                            && f.fill_opacity.unwrap_or(1.0) >= 0.5
                    })
                    && let Some(c) = &f.fill_color
                {
                    layer["fill"] = c.as_str().into();
                }
                let notes = self.annotations.of(&l.shape.id);
                if !notes.is_empty() {
                    layer["notes"] = notes.iter().map(note_json).collect();
                    // The screen it is on: lines in a component's main lead
                    // nowhere until a screen has a copy.
                    let mut top = l.shape;
                    while let Some(parent) = top.parent_id.as_deref().and_then(|p| self.page.get(p))
                        && !parent.is_root()
                    {
                        top = parent;
                    }
                    if self.annotations.screen(&top.id).is_some() {
                        layer["screenId"] = top.id.as_str().into();
                    }
                }
                if let Some(flow) = self
                    .annotations
                    .screen(&l.shape.id)
                    .and_then(|s| s.start.as_ref())
                {
                    layer["start"] = flow.as_str().into();
                }
                layer
            })
            .collect();
        let mut map = serde_json::json!({
            "x": self.area.x,
            "y": self.area.y,
            "width": self.area.width,
            "height": self.area.height,
            "scale": self.scale,
            "layers": layers,
        });
        if self.root.is_none()
            && let Some(notes) = self.annotations.pages.get(&self.page.id)
        {
            map["pageNotes"] = notes.iter().map(note_json).collect();
        }
        map
    }
}

/// A `note`, `on` or `when` line as the layer map gives it: what it is,
/// the line as written, and for `go` and `open` the board it leads to.
fn note_json(a: &kaku::notes::Annotation) -> serde_json::Value {
    use kaku::notes::What;
    let mut v = serde_json::json!({
        "kind": match a.what {
            What::Note(_) => "note",
            What::On { .. } => "on",
            What::When { .. } => "when",
        },
        "source": a.source(),
        "line": a.line,
    });
    if let Some((file, line)) = &a.imported {
        v["file"] = file.as_str().into();
        v["fileLine"] = (*line).into();
    }
    if a.inherited {
        v["inherited"] = true.into();
    }
    if let Some(t) = a.text() {
        v["text"] = t.into();
    }
    match &a.what {
        What::On { trigger, .. } => v["trigger"] = trigger.word().into(),
        What::When { condition, .. } => v["condition"] = condition.as_str().into(),
        What::Note(_) => {}
    }
    if let Some(action) = a.action() {
        v["action"] = action.source().into();
        if let Some(t) = action.target() {
            v["target"] = t.name.as_str().into();
            v["targetId"] = t.id.as_str().into();
        }
    }
    v
}

/// Render what `opts` selects from the opened file. Its fonts are reused
/// when they cover what the target needs; their warnings go to `warn`
/// unless `font_warnings_shown` (and they were not loaded anew), and the
/// renderer's always do.
pub fn draw(
    input: &Input,
    opened: Opened,
    opts: &Options,
    open_opts: &open::Options,
    font_warnings_shown: bool,
    warn: &mut dyn FnMut(&str),
) -> Result<Picture> {
    let raster = matches!(opts.format, Format::Png | Format::Jpeg | Format::Webp);
    let Opened {
        doc,
        fonts: loaded,
        origins,
        annotations,
    } = opened;
    let doc = &doc;

    let (page, node_id) = match select(doc, opts.page.as_deref(), opts.node.as_deref())? {
        Target::Page(p) => (p, None),
        Target::Node(p, id) => (p, Some(id)),
    };
    let node = node_id
        .as_deref()
        .and_then(|id| page.get(id))
        .filter(|n| !n.is_root());
    if open_opts.verbose {
        match node {
            Some(n) => eprintln!(
                "rendering {} '{}' ({}) from page '{}'",
                n.kind, n.name, n.id, page.name
            ),
            None => eprintln!("rendering page '{}'", page.name),
        }
    }

    let (used, fallbacks) = collect_fonts(&page, node);
    let (fonts, fresh) = fonts_for(input, loaded, &used, &fallbacks, open_opts);
    if fresh || !font_warnings_shown {
        for w in &fonts.warnings {
            warn(w);
        }
    }

    let res = Res {
        doc: Some(doc),
        fonts: &fonts,
    };
    let crop = match &opts.around {
        Some(sel) => {
            let layers = view::layers(&page);
            let layer = view::find_layer(&layers, sel)?;
            Some(
                render::bounds::get_object_bounds(&page, layer.shape, false)
                    .expand(opts.pad, opts.pad),
            )
        }
        None => opts.crop,
    };
    let renderer = Renderer::new(&page, &res);
    let background = background_for(opts.background.as_deref(), &page, node.is_none());
    let rendered = match node {
        Some(n) => renderer.render_object(n, background.as_deref(), crop),
        None => renderer.render_page(background.as_deref(), crop),
    };
    for w in renderer.take_warnings() {
        warn(&w);
    }
    drop(renderer);

    // A preview only changes raster output: PDF and SVG keep their size.
    let preview = opts.preview.filter(|_| raster);
    let scale = match preview {
        Some(px) => preview_scale(rendered.width, rendered.height, opts.scale, px),
        // An SVG has a unit per canvas unit, whatever the scale.
        None if opts.format == Format::Svg => 1.0,
        None => opts.scale,
    };
    let bytes = if opts.outline_text {
        export::outline_text(&rendered.svg, fonts)?.into_bytes()
    } else {
        export::encode(&rendered.svg, opts.format, scale, preview.is_some(), fonts)?
    };
    let root = node.map(|n| n.id.clone());
    Ok(Picture {
        bytes,
        page,
        root,
        origins,
        annotations,
        area: Rect {
            x: rendered.x,
            y: rendered.y,
            width: rendered.width,
            height: rendered.height,
        },
        scale,
    })
}

/// A page, or a board at the top level of one: what a viewer offers to
/// show.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// True for a page, false for a board.
    pub is_page: bool,
    pub id: String,
    pub name: String,
    /// The board's page, by name.
    pub page: Option<String>,
}

/// Every page and the boards at its top level, in order.
pub fn choices(doc: &Document) -> Result<Vec<Choice>> {
    let mut out = Vec::new();
    for info in doc.pages() {
        out.push(Choice {
            is_page: true,
            id: info.id.clone(),
            name: info.name.clone(),
            page: None,
        });
        let page = doc.load_page(info)?;
        for s in page.root_shapes().into_iter().filter(|s| s.is_frame()) {
            out.push(Choice {
                is_page: false,
                id: s.id.clone(),
                name: s.name.clone(),
                page: Some(info.name.clone()),
            });
        }
    }
    Ok(out)
}

/// A shape's size, rounded, as `--list` prints it (`400x300`).
pub fn size_label(b: &Rect) -> String {
    format!(
        "{}x{}",
        geom::fmt_num(b.width.round()),
        geom::fmt_num(b.height.round())
    )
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

    #[test]
    fn a_node_is_selected_by_its_layer_path() {
        let src = "board Screen 200x100\n  group Bar\n    group Tabs\n      rect Tab 0,0 20x20\n  rect Tab 50,0 20x20\n";
        let input = Input::bytes(src.as_bytes().to_vec(), Some("t.kaku".into()));
        let opened = open::open(&input, &open::Options::default())
            .unwrap()
            .unwrap_or_else(|d| panic!("{d:?}"));
        let Target::Node(page, id) =
            select(&opened.doc, None, Some("Screen/Bar/Tabs/Tab")).unwrap()
        else {
            panic!("not a node")
        };
        assert_eq!(page.get(&id).unwrap().x, 0.0);
        let err = select(&opened.doc, None, Some("Screen/Tabs/Tab"))
            .err()
            .unwrap()
            .to_string();
        assert_eq!(
            err,
            "no layer with path 'Screen/Tabs/Tab': a path names every layer on the way, as in Screen/Bar/Tabs/Tab"
        );
    }

    #[test]
    fn choices_list_pages_and_their_boards() {
        let src = "board Card 200x100 #FFFFFF\n  rect Bg 0,0 200x100 #EEEEEE\nboard Toast 300x80 #FFFFFF\n";
        let input = Input::bytes(src.as_bytes().to_vec(), Some("t.kaku".into()));
        let opened = open::open(&input, &open::Options::default())
            .unwrap()
            .unwrap_or_else(|d| panic!("{d:?}"));
        let names: Vec<(bool, String)> = choices(&opened.doc)
            .unwrap()
            .into_iter()
            .map(|c| (c.is_page, c.name))
            .collect();
        assert_eq!(
            names,
            [
                (true, "Page 1".to_string()),
                (false, "Card".to_string()),
                (false, "Toast".to_string())
            ]
        );
    }
}

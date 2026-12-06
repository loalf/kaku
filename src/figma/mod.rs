//! The JSON the kaku Figma plugin (`figma/`) turns into Figma layers.
//!
//! Figma's own file format is private and changes without notice, so
//! drawings reach Figma through its plugin API instead. This module writes
//! every page of a compiled `.kaku` drawing (or of a `.penpot` file) as a tree
//! of nodes whose properties are already in Figma's terms: transforms
//! relative to the containing frame, paints with Figma's gradient
//! transforms, effects, vector path data in the node's own coordinates, and
//! text as styled runs. The plugin only has to create the layers.
//!
//! Format (`"format": "kaku-figma"`, `"version": 1`):
//!
//! ```text
//! { format, version, name,
//!   pages: [{ name, background: RGB|null, children: [Node] }],
//!   images: { id: { mime, data: base64 } },
//!   variables: { collections, textStyles } | null,
//!   warnings: [string] }
//! ```
//!
//! A node has `type` (FRAME, GROUP, RECTANGLE, ELLIPSE, VECTOR, TEXT or SVG),
//! `id`, `name` and, depending on the type, the properties of the Figma node
//! of that type with the same names. GROUP has no geometry of its own (Figma
//! derives it from the children). Components: a main has `mainOf` (the
//! component id), a copy's head has `instanceOf`, and the layers of a copy
//! have `ref`, the id of the layer of the main they stand for. A layer linked
//! to design tokens has `tokens`: Figma property (`fills`, `strokes`,
//! `topLeftRadius`, `textStyle`, `fontSize`...) -> token name, for tokens
//! that became a variable or a text style (see `tokens.rs`).

mod tokens;

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use base64::Engine;
use serde_json::{Map, Value, json};

use crate::document::Document;
use crate::fonts::Fonts;
use crate::geom::{Matrix, Point};
use crate::kaku::pathd::{self, Seg};
use crate::model::de::value_f64;
use crate::model::{Fill, Gradient, ImageRef, Page, Shadow, Shape, Stroke};
use crate::open::{self, Input, Opened, Res};
use crate::render::{Renderer, Resources, boolean, path};

pub const FORMAT: &str = "kaku-figma";
pub const VERSION: u32 = 1;

/// Penpot's id for its built-in font.
const BUILTIN_FAMILY_ID: &str = "sourcesanspro";

/// The document for the plugin, and what could not be carried over exactly.
pub struct Converted {
    pub json: Value,
    pub warnings: Vec<String>,
}

/// Convert every page of an opened file, named as the drawing names itself
/// (`file "..."`) or else after `input`.
pub fn convert_opened(opened: Opened, input: &Input, opts: &open::Options) -> Result<Converted> {
    // Fonts only matter for layers drawn as SVG (imported SVG content).
    let fonts = match opened.fonts {
        Some(f) => f,
        None => Fonts::load(&[], &[], &opts.font_options(input)),
    };
    let res = Res {
        doc: Some(&opened.doc),
        fonts: &fonts,
    };
    let name = opened
        .doc
        .name()
        .map(str::to_string)
        .unwrap_or_else(|| input.stem());
    convert(&opened.doc, &name, &res)
}

/// Convert every page of `doc`. `name` names the document.
pub fn convert(doc: &Document, name: &str, res: &dyn Resources) -> Result<Converted> {
    let mut warnings = Vec::new();
    let library = doc
        .tokens()
        .and_then(|t| tokens::convert(&t, &mut warnings));
    let mut cx = Cx {
        doc,
        images: BTreeMap::new(),
        warnings,
        library: library.as_ref(),
        unlinked: BTreeSet::new(),
    };
    let mut pages = Vec::new();
    for info in doc.pages() {
        let page = doc.load_page(info)?;
        let renderer = Renderer::new(&page, res);
        let pg = Pg {
            page: &page,
            renderer: &renderer,
        };
        let children: Vec<Value> = page
            .root_shapes()
            .into_iter()
            .filter_map(|s| cx.node(&pg, s, &Matrix::IDENTITY))
            .collect();
        cx.warnings.extend(renderer.take_warnings());
        pages.push(json!({
            "name": page.name,
            "background": page.background.as_deref().and_then(rgb),
            "children": children,
        }));
    }
    for attr in &cx.unlinked {
        cx.warnings.push(format!(
            "Figma can't link {attr} to a variable: layers keep the value of their {attr} tokens"
        ));
    }
    let mut warnings = std::mem::take(&mut cx.warnings);
    warnings.sort();
    warnings.dedup();
    let images: Map<String, Value> = std::mem::take(&mut cx.images)
        .into_iter()
        .map(|(id, (mime, data))| (id, json!({ "mime": mime, "data": data })))
        .collect();
    Ok(Converted {
        json: json!({
            "format": FORMAT,
            "version": VERSION,
            "name": name,
            "pages": pages,
            "images": images,
            "variables": library.map(|l| l.json),
            "warnings": warnings,
        }),
        warnings,
    })
}

struct Cx<'a> {
    doc: &'a Document,
    library: Option<&'a tokens::Library>,
    /// Token links Figma has no variable binding for, by attribute.
    unlinked: BTreeSet<String>,
    /// Media id -> (mime type, base64 bytes), PNG, JPEG or GIF.
    images: BTreeMap<String, (String, String)>,
    warnings: Vec<String>,
}

struct Pg<'a> {
    page: &'a Page,
    renderer: &'a Renderer<'a>,
}

/// The matrix that maps the shape's own box (origin at its top-left
/// corner, before rotation) to canvas coordinates.
fn absolute(s: &Shape) -> Matrix {
    let sel = s.selrect();
    s.transform_matrix()
        .multiply(&Matrix::translate(sel.x, sel.y))
}

/// Figma's `Transform`: `[[a, c, e], [b, d, f]]`.
fn transform(m: &Matrix) -> Value {
    json!([[r(m.a), r(m.c), r(m.e)], [r(m.b), r(m.d), r(m.f)]])
}

/// Round away float noise so the JSON stays readable.
fn r(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    let v = (v * 1e6).round() / 1e6;
    if v == 0.0 { 0.0 } else { v }
}

impl Cx<'_> {
    fn warn(&mut self, msg: impl Into<String>) {
        self.warnings.push(msg.into());
    }

    /// One layer and its children. `to_local` maps canvas coordinates to
    /// those of the containing Figma frame (or page).
    fn node(&mut self, pg: &Pg, s: &Shape, to_local: &Matrix) -> Option<Value> {
        let kind = match s.kind.as_str() {
            "frame" => "FRAME",
            "group" => "GROUP",
            "rect" | "image" => "RECTANGLE",
            "circle" => "ELLIPSE",
            "path" | "bool" => "VECTOR",
            "text" => "TEXT",
            "svg-raw" => "SVG",
            other => {
                self.warn(format!(
                    "'{}': layers of type {other} are not supported; left out",
                    s.name
                ));
                return None;
            }
        };
        let mut m = Map::new();
        m.insert("type".into(), json!(kind));
        m.insert("id".into(), json!(s.id));
        m.insert("name".into(), json!(s.name));
        if s.hidden {
            m.insert("visible".into(), json!(false));
        }
        if let Some(o) = s.opacity.filter(|o| (*o - 1.0).abs() > 1e-9) {
            m.insert("opacity".into(), json!(r(o)));
        }
        if let Some(b) = blend_mode(s.blend_mode.as_deref()) {
            m.insert("blendMode".into(), json!(b));
        }
        let effects = self.effects(s);
        if !effects.is_empty() {
            m.insert("effects".into(), Value::Array(effects));
        }
        if let Some(r) = &s.shape_ref {
            m.insert("ref".into(), json!(r));
        }

        match kind {
            "GROUP" => {
                let children = self.children(pg, s, to_local);
                if children.is_empty() {
                    return None;
                }
                if s.masked_group {
                    m.insert("isMask".into(), json!(true));
                }
                let links = self.token_links(s, kind);
                if !links.is_empty() {
                    m.insert("tokens".into(), Value::Object(links));
                }
                m.insert("children".into(), Value::Array(children));
                return Some(Value::Object(m));
            }
            "VECTOR" => {
                let d = if s.is_bool() && s.content.is_null() {
                    boolean::bool_path(pg.page, s)
                } else {
                    path::to_svg_d(&s.content)
                };
                let (origin, paths) = self.vector_paths(s, &d, to_local)?;
                m.insert(
                    "relativeTransform".into(),
                    transform(&Matrix::translate(origin.0, origin.1)),
                );
                m.insert("vectorPaths".into(), json!(paths));
            }
            "SVG" => {
                // The drawing already has the layer's opacity and effects.
                for k in ["opacity", "blendMode", "effects"] {
                    m.remove(k);
                }
                let rendered = pg.renderer.render_object(s, None, None);
                let at = to_local.multiply(&Matrix::translate(rendered.x, rendered.y));
                m.insert("relativeTransform".into(), transform(&at));
                m.insert("width".into(), json!(r(rendered.width)));
                m.insert("height".into(), json!(r(rendered.height)));
                m.insert("svg".into(), json!(rendered.svg));
                return Some(Value::Object(m));
            }
            _ => {
                let local = to_local.multiply(&absolute(s));
                let sel = s.selrect();
                m.insert("relativeTransform".into(), transform(&local));
                m.insert("width".into(), json!(r(sel.width.max(0.01))));
                m.insert("height".into(), json!(r(sel.height.max(0.01))));
            }
        }

        if kind == "TEXT" {
            self.text(s, &mut m);
        } else {
            m.insert("fills".into(), Value::Array(self.fills(s)));
        }
        self.strokes(s, kind == "VECTOR", &mut m);

        if matches!(kind, "RECTANGLE" | "FRAME") {
            let radii = [s.r1, s.r2, s.r3, s.r4].map(|v| v.or(s.rx).unwrap_or(0.0));
            if radii.iter().any(|v| *v > 0.0) {
                m.insert("cornerRadii".into(), json!(radii.map(r)));
            }
        }
        let links = self.token_links(s, kind);
        if !links.is_empty() {
            m.insert("tokens".into(), Value::Object(links));
        }
        if kind == "FRAME" {
            m.insert("clipsContent".into(), json!(!s.show_content));
            if let Some(c) = &s.component_id {
                let key = if s.main_instance {
                    "mainOf"
                } else {
                    "instanceOf"
                };
                m.insert(key.into(), json!(c));
            }
            if s.is_variant_container {
                self.warn(format!(
                    "'{}': its variants become separate components in a frame (not a component set)",
                    s.name
                ));
            } else if s.has_layout() {
                self.warn(format!(
                    "'{}': its flex or grid layout becomes fixed positions (every layer keeps its place)",
                    s.name
                ));
            }
            let inner = absolute(s).inverse().unwrap_or(Matrix::IDENTITY);
            let children = self.children(pg, s, &inner);
            m.insert("children".into(), Value::Array(children));
        }
        Some(Value::Object(m))
    }

    /// The shape's links to tokens, as Figma property -> token name, for
    /// tokens that became a variable or a text style.
    fn token_links(&mut self, s: &Shape, kind: &str) -> Map<String, Value> {
        let mut out = Map::new();
        let Some(lib) = self.library else {
            return out;
        };
        let text = kind == "TEXT";
        let solid = |n: usize, gradient: bool| n == 1 && !gradient;
        for (attr, token) in &s.applied_tokens {
            let Some(token) = token.as_str() else {
                continue;
            };
            let field = match attr.as_str() {
                "fill" if text => "fills",
                "fill"
                    if solid(
                        s.fills.len(),
                        s.fills.iter().any(|f| f.fill_color.is_none()),
                    ) =>
                {
                    "fills"
                }
                "strokeColor"
                    if solid(
                        s.strokes.len(),
                        s.strokes.iter().any(|f| f.stroke_color.is_none()),
                    ) =>
                {
                    "strokes"
                }
                "strokeWidth" if s.strokes.len() == 1 => "strokeWeight",
                "r1" if kind != "TEXT" => "topLeftRadius",
                "r2" if kind != "TEXT" => "topRightRadius",
                "r3" if kind != "TEXT" => "bottomRightRadius",
                "r4" if kind != "TEXT" => "bottomLeftRadius",
                "opacity" => "opacity",
                "typography" if text => "textStyle",
                "fontSize" | "fontFamily" | "fontWeight" | "letterSpacing" if text => attr,
                "fill" | "strokeColor" | "strokeWidth" => continue,
                "rotation" | "lineHeight" | "rowGap" | "columnGap" | "p1" | "p2" | "p3" | "p4"
                | "width" | "height" => {
                    self.unlinked.insert(match attr.as_str() {
                        "rotation" => "rotation".into(),
                        "lineHeight" => "line height".into(),
                        "width" | "height" => "size".into(),
                        // Layouts become fixed positions.
                        _ => "gap and padding".into(),
                    });
                    continue;
                }
                other => {
                    self.unlinked.insert(other.to_string());
                    continue;
                }
            };
            let known = if field == "textStyle" {
                lib.styles.contains(token)
            } else {
                lib.variables.contains(token)
            };
            if known {
                out.insert(field.into(), json!(token));
            }
        }
        out
    }

    fn children(&mut self, pg: &Pg, s: &Shape, to_local: &Matrix) -> Vec<Value> {
        pg.page
            .children(&s.id)
            .into_iter()
            .filter_map(|c| self.node(pg, c, to_local))
            .collect()
    }

    /// Figma `vectorPaths` for path data in canvas coordinates: the node's
    /// origin in its frame, and the paths relative to it.
    fn vector_paths(
        &mut self,
        s: &Shape,
        d: &str,
        to_local: &Matrix,
    ) -> Option<((f64, f64), Value)> {
        if d.trim().is_empty() {
            return None;
        }
        let segs = match pathd::parse(d) {
            Ok(segs) => segs,
            Err(e) => {
                self.warn(format!(
                    "'{}': unreadable path data ({e}); left out",
                    s.name
                ));
                return None;
            }
        };
        let segs = pathd::map(&segs, |(x, y)| {
            let p = to_local.apply(Point::new(x, y));
            (p.x, p.y)
        });
        let pts = pathd::sample(&segs);
        let min_x = pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
        let min_y = pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        if !min_x.is_finite() || !min_y.is_finite() {
            return None;
        }
        let segs = pathd::map(&segs, |(x, y)| (x - min_x, y - min_y));
        let evenodd = s.is_bool()
            || s.svg_attrs
                .get("fillRule")
                .and_then(|v| v.as_str())
                .is_some_and(|v| v == "evenodd");
        let paths = json!([{
            "windingRule": if evenodd { "EVENODD" } else { "NONZERO" },
            "data": figma_path_data(&segs),
        }]);
        Some(((min_x, min_y), paths))
    }

    fn fills(&mut self, s: &Shape) -> Vec<Value> {
        let mut fills: Vec<&Fill> = s.fills.iter().collect();
        // Old files keep an image layer's bitmap in `metadata`.
        let legacy;
        if s.kind == "image"
            && let Some(img) = s.metadata.as_ref()
            && fills.iter().all(|f| f.fill_image.is_none())
        {
            legacy = Fill {
                fill_image: Some(img.clone()),
                fill_opacity: Some(1.0),
                ..Default::default()
            };
            fills.push(&legacy);
        }
        // Penpot lists paints top first; Figma bottom first.
        fills
            .into_iter()
            .rev()
            .filter_map(|f| {
                self.paint(
                    &s.name,
                    f.fill_color.as_deref(),
                    f.fill_opacity,
                    f.fill_color_gradient.as_ref(),
                    f.fill_image.as_ref(),
                    f.hidden,
                )
            })
            .collect()
    }

    fn paint(
        &mut self,
        layer: &str,
        color: Option<&str>,
        opacity: Option<f64>,
        gradient: Option<&Gradient>,
        image: Option<&ImageRef>,
        hidden: bool,
    ) -> Option<Value> {
        let opacity = opacity.unwrap_or(1.0);
        let mut p = if let Some(img) = image {
            if !self.add_image(&img.id) {
                self.warn(format!(
                    "'{layer}': image {} is missing from the file",
                    img.id
                ));
                return None;
            }
            if img
                .transform
                .as_ref()
                .is_some_and(|t| t.x != 0.0 || t.y != 0.0 || t.width != 1.0 || t.height != 1.0)
            {
                self.warn(format!("'{layer}': the image's crop is not carried over"));
            }
            json!({
                "type": "IMAGE",
                "image": img.id,
                "scaleMode": if img.keep_aspect_ratio { "FILL" } else { "CROP" },
                "opacity": r(opacity),
            })
        } else if let Some(g) = gradient {
            gradient_paint(g, opacity)
        } else {
            let (c, a) = rgba(color?)?;
            json!({ "type": "SOLID", "color": c, "opacity": r(a * opacity) })
        };
        if hidden {
            p["visible"] = json!(false);
        }
        Some(p)
    }

    /// Put an image into the document's images, as PNG, JPEG or GIF (the
    /// formats Figma takes). Whether it is there.
    fn add_image(&mut self, id: &str) -> bool {
        if self.images.contains_key(id) {
            return true;
        }
        let Some((bytes, mime)) = self.doc.media_bytes(id) else {
            return false;
        };
        let (mime, bytes) = match mime.as_str() {
            "image/png" | "image/jpeg" | "image/gif" => (mime, bytes),
            _ => {
                let Ok(img) = image::load_from_memory(&bytes) else {
                    return false;
                };
                let mut png = Vec::new();
                if img
                    .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                    .is_err()
                {
                    return false;
                }
                ("image/png".to_string(), png)
            }
        };
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        self.images.insert(id.to_string(), (mime, data));
        true
    }

    fn strokes(&mut self, s: &Shape, vector: bool, m: &mut Map<String, Value>) {
        let strokes: Vec<&Stroke> = s.strokes.iter().filter(|st| st.style() != "none").collect();
        let paints: Vec<Value> = strokes
            .iter()
            .rev()
            .filter_map(|st| {
                self.paint(
                    &s.name,
                    st.stroke_color.as_deref(),
                    st.stroke_opacity,
                    st.stroke_color_gradient.as_ref(),
                    st.stroke_image.as_ref(),
                    st.hidden,
                )
            })
            .collect();
        let Some(first) = strokes.iter().find(|st| !st.hidden).or(strokes.first()) else {
            return;
        };
        if strokes
            .iter()
            .any(|st| st.width() != first.width() || st.alignment() != first.alignment())
        {
            self.warn(format!(
                "'{}': Figma gives all strokes of a layer one width and position; the first stroke's are used",
                s.name
            ));
        }
        let width = first.width();
        m.insert("strokes".into(), Value::Array(paints));
        m.insert("strokeWeight".into(), json!(r(width)));
        let open = vector && s.is_path() && path::is_open(&s.content);
        let align = match first.alignment() {
            _ if open => "CENTER",
            "inner" => "INSIDE",
            "outer" => "OUTSIDE",
            _ => "CENTER",
        };
        m.insert("strokeAlign".into(), json!(align));
        let dash: Vec<f64> = match first.style() {
            "dashed" => vec![
                first.stroke_dash.unwrap_or(width + 10.0),
                first.stroke_gap.unwrap_or(width + 10.0),
            ],
            "dotted" => vec![0.0, width + 5.0],
            "mixed" => vec![width + 5.0, width + 5.0, width + 1.0, width + 5.0],
            _ => Vec::new(),
        };
        if !dash.is_empty() {
            m.insert(
                "dashPattern".into(),
                json!(dash.into_iter().map(r).collect::<Vec<_>>()),
            );
        }
        if vector {
            let cap = |c: Option<&str>| match c {
                Some("round") => "ROUND",
                Some("square") => "SQUARE",
                Some("line-arrow") => "ARROW_LINES",
                Some("triangle-arrow") => "ARROW_EQUILATERAL",
                Some("circle-marker") => "CIRCLE_FILLED",
                Some("diamond-marker") => "DIAMOND_FILLED",
                // Figma has no square marker; a square cap is the nearest.
                Some("square-marker") => "SQUARE",
                _ if first.style() == "dotted" => "ROUND",
                _ => "NONE",
            };
            let (start, end) = (
                cap(first.stroke_cap_start.as_deref()),
                cap(first.stroke_cap_end.as_deref()),
            );
            if start != "NONE" || end != "NONE" {
                m.insert("strokeCaps".into(), json!([start, end]));
            }
        }
    }

    fn effects(&mut self, s: &Shape) -> Vec<Value> {
        let mut out: Vec<Value> = s.shadow.iter().map(shadow).collect();
        if let Some(b) = &s.blur
            && b.kind.as_deref().unwrap_or("layer-blur") == "layer-blur"
            && b.value > 0.0
        {
            // Penpot's blur value is the Gaussian's standard deviation;
            // Figma's radius is twice that (its CSS export halves it).
            out.push(json!({
                "type": "LAYER_BLUR",
                "blurType": "NORMAL",
                "radius": r(b.value * 2.0),
                "visible": !b.hidden,
            }));
        }
        out
    }

    fn text(&mut self, s: &Shape, m: &mut Map<String, Value>) {
        let root = &s.content;
        let mut runs: Vec<Value> = Vec::new();
        let mut align = None;
        let paragraphs: Vec<&Value> = kids(root)
            .flat_map(|set| {
                if set.get("type").and_then(|t| t.as_str()) == Some("paragraph-set") {
                    kids(set).collect::<Vec<_>>()
                } else {
                    vec![set]
                }
            })
            .collect();
        for (i, para) in paragraphs.iter().enumerate() {
            if align.is_none() {
                align = lookup(&[para, root], "textAlign")
                    .and_then(|v| v.as_str())
                    .map(str::to_string);
            }
            let leaves: Vec<&Value> = kids(para).filter(|l| l.get("text").is_some()).collect();
            let mut para_runs: Vec<Value> = leaves
                .iter()
                .filter_map(|leaf| {
                    let text = leaf.get("text")?.as_str()?.to_string();
                    if text.is_empty() {
                        return None;
                    }
                    Some(self.run(&s.name, text, &[leaf, para, root]))
                })
                .collect();
            if i + 1 < paragraphs.len() {
                match para_runs.last_mut() {
                    Some(last) => {
                        let t = format!("{}\n", last["text"].as_str().unwrap_or(""));
                        last["text"] = json!(t);
                    }
                    None => para_runs.push(self.run(&s.name, "\n".into(), &[para, root])),
                }
            }
            runs.extend(para_runs);
        }
        let characters: String = runs.iter().filter_map(|r| r["text"].as_str()).collect();
        m.insert("characters".into(), json!(characters));
        m.insert("runs".into(), Value::Array(runs));
        m.insert(
            "textAlignHorizontal".into(),
            json!(match align.as_deref() {
                Some("center") => "CENTER",
                Some("right") => "RIGHT",
                Some("justify") => "JUSTIFIED",
                _ => "LEFT",
            }),
        );
        m.insert(
            "textAlignVertical".into(),
            json!(match root.get("verticalAlign").and_then(|v| v.as_str()) {
                Some("center") => "CENTER",
                Some("bottom") => "BOTTOM",
                _ => "TOP",
            }),
        );
        m.insert(
            "textAutoResize".into(),
            json!(match s.grow_type.as_deref() {
                Some("auto-width") => "WIDTH_AND_HEIGHT",
                Some("auto-height") => "HEIGHT",
                _ => "NONE",
            }),
        );
    }

    /// One styled run of text; `chain` is the leaf, then its ancestors.
    fn run(&mut self, layer: &str, text: String, chain: &[&Value]) -> Value {
        let s = |k: &str| {
            lookup(chain, k).and_then(|v| match v {
                Value::String(s) => Some(s.trim_start_matches(':').to_string()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
        };
        let n = |k: &str| lookup(chain, k).and_then(value_f64);
        let family = s("fontFamily")
            .map(|f| crate::render::primary_family(&f))
            .unwrap_or_else(|| BUILTIN_FAMILY_ID.into());
        let family = if family == BUILTIN_FAMILY_ID {
            "Source Sans Pro".to_string()
        } else {
            family
        };
        let weight = s("fontWeight")
            .and_then(|w| w.parse::<f64>().ok())
            .unwrap_or(400.0);
        let fills: Vec<Fill> = lookup(chain, "fills")
            .and_then(|f| serde_json::from_value(f.clone()).ok())
            .filter(|f: &Vec<Fill>| !f.is_empty())
            .unwrap_or_else(|| {
                vec![Fill {
                    fill_color: Some("#000000".into()),
                    fill_opacity: Some(1.0),
                    ..Default::default()
                }]
            });
        let paints: Vec<Value> = fills
            .iter()
            .rev()
            .filter_map(|f| {
                self.paint(
                    layer,
                    f.fill_color.as_deref(),
                    f.fill_opacity,
                    f.fill_color_gradient.as_ref(),
                    f.fill_image.as_ref(),
                    f.hidden,
                )
            })
            .collect();
        json!({
            "text": text,
            "fontFamily": family,
            "fontWeight": weight,
            "italic": s("fontStyle").as_deref() == Some("italic"),
            "fontSize": r(n("fontSize").filter(|v| *v > 0.0).unwrap_or(14.0)),
            "lineHeight": r(n("lineHeight").filter(|v| *v > 0.0).unwrap_or(1.2)),
            "letterSpacing": r(n("letterSpacing").unwrap_or(0.0)),
            "textCase": text_case(s("textTransform").as_deref()),
            "textDecoration": match s("textDecoration").as_deref() {
                Some("underline") => "UNDERLINE",
                Some("line-through") => "STRIKETHROUGH",
                _ => "NONE",
            },
            "fills": paints,
        })
    }
}

/// Figma's `TextCase` for Penpot's text transform.
fn text_case(transform: Option<&str>) -> &'static str {
    match transform {
        Some("uppercase") => "UPPER",
        Some("lowercase") => "LOWER",
        Some("capitalize") => "TITLE",
        _ => "ORIGINAL",
    }
}

fn kids(v: &Value) -> impl Iterator<Item = &Value> {
    v.get("children")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
}

/// The first non-empty value of `key` along `chain`.
fn lookup<'a>(chain: &[&'a Value], key: &str) -> Option<&'a Value> {
    chain.iter().find_map(|n| {
        n.get(key).filter(|v| match v {
            Value::Null => false,
            Value::String(s) => !s.trim().is_empty(),
            _ => true,
        })
    })
}

/// Path data the way Figma's `vectorPaths` wants it: absolute M, L, C and Z
/// with spaces, and a move after every close that isn't followed by one.
fn figma_path_data(segs: &[Seg]) -> String {
    let p = |v: f64| crate::geom::fmt_num(r(v));
    let mut out: Vec<String> = Vec::new();
    let mut start = (0.0, 0.0);
    let mut closed = false;
    for seg in segs {
        if closed && !matches!(seg, Seg::M(_)) {
            out.push(format!("M {} {}", p(start.0), p(start.1)));
        }
        closed = false;
        match *seg {
            Seg::M(a) => {
                start = a;
                out.push(format!("M {} {}", p(a.0), p(a.1)));
            }
            Seg::L(a) => out.push(format!("L {} {}", p(a.0), p(a.1))),
            Seg::C(a, b, c) => out.push(format!(
                "C {} {} {} {} {} {}",
                p(a.0),
                p(a.1),
                p(b.0),
                p(b.1),
                p(c.0),
                p(c.1)
            )),
            Seg::Z => {
                out.push("Z".into());
                closed = true;
            }
        }
    }
    out.join(" ")
}

/// A colour as Figma's `{r, g, b}` and its alpha (`#RRGGBBAA`, `#RGBA`).
fn rgba(hex: &str) -> Option<(Value, f64)> {
    let h = hex.trim().trim_start_matches('#');
    let h: String = match h.len() {
        3 | 4 => h.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => h.to_string(),
        _ => return None,
    };
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    let (rr, gg, bb) = (byte(0)?, byte(2)?, byte(4)?);
    let a = if h.len() == 8 {
        byte(6)? as f64 / 255.0
    } else {
        1.0
    };
    let c = |v: u8| r(v as f64 / 255.0);
    Some((json!({ "r": c(rr), "g": c(gg), "b": c(bb) }), a))
}

fn rgb(hex: &str) -> Option<Value> {
    rgba(hex).map(|(c, _)| c)
}

/// Figma's `{r, g, b, a}`.
fn rgba_value(hex: &str, opacity: f64) -> Value {
    let (mut c, a) = rgba(hex).unwrap_or((json!({ "r": 0, "g": 0, "b": 0 }), 1.0));
    c["a"] = json!(r(a * opacity));
    c
}

/// A Penpot gradient (in the unit square of the layer's box) as a Figma
/// paint. Figma's `gradientTransform` maps the layer's unit square to the
/// gradient's own space, where a linear gradient runs from (0, 0.5) to
/// (1, 0.5) and a radial one is the circle of radius 0.5 around (0.5, 0.5):
/// the inverse of the matrix that places that space on the layer.
fn gradient_paint(g: &Gradient, opacity: f64) -> Value {
    let (sx, sy) = (g.start_x, g.start_y);
    let (dx, dy) = (g.end_x - sx, g.end_y - sy);
    let radial = g.kind == "radial";
    let place = if radial {
        // Axes: twice the radius along start->end, and `width` times that
        // across it.
        let (ax, ay) = (2.0 * dx, 2.0 * dy);
        let (bx, by) = (-2.0 * dy * g.width, 2.0 * dx * g.width);
        Matrix {
            a: ax,
            b: ay,
            c: bx,
            d: by,
            e: sx - 0.5 * ax - 0.5 * bx,
            f: sy - 0.5 * ay - 0.5 * by,
        }
    } else {
        // Across the gradient, any length will do: the colour doesn't change.
        let (bx, by) = (-dy, dx);
        Matrix {
            a: dx,
            b: dy,
            c: bx,
            d: by,
            e: sx - 0.5 * bx,
            f: sy - 0.5 * by,
        }
    };
    let gt = place.inverse().unwrap_or(Matrix::IDENTITY);
    let stops: Vec<Value> = g
        .stops
        .iter()
        .map(|s| {
            json!({
                "position": r(s.offset.clamp(0.0, 1.0)),
                "color": rgba_value(&s.color, s.opacity.unwrap_or(1.0)),
            })
        })
        .collect();
    json!({
        "type": if radial { "GRADIENT_RADIAL" } else { "GRADIENT_LINEAR" },
        "gradientTransform": transform(&gt),
        "gradientStops": stops,
        "opacity": r(opacity),
    })
}

fn shadow(s: &Shadow) -> Value {
    let (color, opacity) = s
        .color
        .as_ref()
        .map(|c| {
            (
                c.color.clone().unwrap_or_else(|| "#000000".into()),
                c.opacity.unwrap_or(1.0),
            )
        })
        .unwrap_or_else(|| ("#000000".into(), 0.2));
    json!({
        "type": if s.style() == "inner-shadow" { "INNER_SHADOW" } else { "DROP_SHADOW" },
        "color": rgba_value(&color, opacity),
        "offset": { "x": r(s.offset_x), "y": r(s.offset_y) },
        "radius": r(s.blur),
        "spread": r(s.spread),
        "visible": !s.hidden,
        "blendMode": "NORMAL",
    })
}

fn blend_mode(mode: Option<&str>) -> Option<&'static str> {
    Some(match mode? {
        "darken" => "DARKEN",
        "multiply" => "MULTIPLY",
        "color-burn" => "COLOR_BURN",
        "lighten" => "LIGHTEN",
        "screen" => "SCREEN",
        "color-dodge" => "COLOR_DODGE",
        "overlay" => "OVERLAY",
        "soft-light" => "SOFT_LIGHT",
        "hard-light" => "HARD_LIGHT",
        "difference" => "DIFFERENCE",
        "exclusion" => "EXCLUSION",
        "hue" => "HUE",
        "saturation" => "SATURATION",
        "color" => "COLOR",
        "luminosity" => "LUMINOSITY",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kaku::tests_support::{FakeRes, build};

    fn convert_src(src: &str) -> Converted {
        let doc = build(src).unwrap().into_document();
        convert(&doc, "test", &FakeRes).unwrap()
    }

    /// The layer named `name`, anywhere on any page.
    fn layer<'a>(doc: &'a Value, name: &str) -> &'a Value {
        fn walk<'a>(nodes: &'a Value, name: &str) -> Option<&'a Value> {
            nodes.as_array()?.iter().find_map(|n| {
                if n["name"] == name {
                    Some(n)
                } else {
                    walk(&n["children"], name)
                }
            })
        }
        doc["pages"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|p| walk(&p["children"], name))
            .unwrap_or_else(|| panic!("no layer {name}"))
    }

    fn apply(t: &Value, x: f64, y: f64) -> (f64, f64) {
        let m = |r: usize, c: usize| t[r][c].as_f64().unwrap();
        (
            m(0, 0) * x + m(0, 1) * y + m(0, 2),
            m(1, 0) * x + m(1, 1) * y + m(1, 2),
        )
    }

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4
    }

    #[test]
    fn positions_are_relative_to_the_containing_frame() {
        let c = convert_src(
            "board Outer 400x300 100,50\n  board Inner 200x100 40,30\n    group G\n      rect R 10,20 30x40 #F00\n  rect Turned 100,100 40x20 #00F rotate=90\n",
        );
        let doc = &c.json;
        assert_eq!(
            layer(doc, "Outer")["relativeTransform"],
            json!([[1.0, 0.0, 100.0], [0.0, 1.0, 50.0]])
        );
        assert_eq!(
            layer(doc, "Inner")["relativeTransform"],
            json!([[1.0, 0.0, 40.0], [0.0, 1.0, 30.0]])
        );
        // Groups have no geometry; their children are placed in the frame.
        assert!(layer(doc, "G").get("relativeTransform").is_none());
        assert_eq!(
            layer(doc, "R")["relativeTransform"],
            json!([[1.0, 0.0, 10.0], [0.0, 1.0, 20.0]])
        );
        // Turned a quarter clockwise about its centre (120,110): the box's
        // top-left corner ends up at its top-right.
        let t = &layer(doc, "Turned")["relativeTransform"];
        assert!(close(apply(t, 0.0, 0.0), (130.0, 90.0)));
        assert!(close(apply(t, 40.0, 0.0), (130.0, 130.0)));
        assert_eq!(layer(doc, "Turned")["width"], 40.0);
    }

    #[test]
    fn paths_are_in_the_vector_own_coordinates() {
        let c = convert_src("board B 200x200 10,10\n  path P \"M20,30 L60,30 L40,70 Z\" #000\n");
        let p = layer(&c.json, "P");
        assert_eq!(
            p["relativeTransform"],
            json!([[1.0, 0.0, 20.0], [0.0, 1.0, 30.0]])
        );
        assert_eq!(p["vectorPaths"][0]["data"], "M 0 0 L 40 0 L 20 40 Z");
    }

    #[test]
    fn path_data_starts_a_subpath_after_every_close() {
        let segs = pathd::parse("M0,0 L10,0 L10,10 Z L5,5").unwrap();
        assert_eq!(figma_path_data(&segs), "M 0 0 L 10 0 L 10 10 Z M 0 0 L 5 5");
    }

    #[test]
    fn fills_go_bottom_first_and_colours_carry_their_alpha() {
        let c = convert_src("rect R 0,0 10x10 fill=#FF0000 fill=#0000FF80\n");
        let fills = &layer(&c.json, "R")["fills"];
        // The later fill is on top: last in Figma's list.
        assert_eq!(fills[0]["color"], json!({"r": 1.0, "g": 0.0, "b": 0.0}));
        assert_eq!(fills[1]["color"], json!({"r": 0.0, "g": 0.0, "b": 1.0}));
        assert_eq!(fills[1]["opacity"], 0.501961);
    }

    #[test]
    fn gradient_transforms_map_the_box_to_the_gradient() {
        // Figma places a linear gradient's ends at the inverse of its
        // transform applied to (0, 0.5) and (1, 0.5).
        let inverse = |p: &Value| {
            let t = &p["gradientTransform"];
            let m = |r: usize, c: usize| t[r][c].as_f64().unwrap();
            Matrix {
                a: m(0, 0),
                b: m(1, 0),
                c: m(0, 1),
                d: m(1, 1),
                e: m(0, 2),
                f: m(1, 2),
            }
            .inverse()
            .unwrap()
        };
        let g = |kind: &str, end: (f64, f64)| Gradient {
            kind: kind.into(),
            start_x: 0.5,
            start_y: 0.0,
            end_x: end.0,
            end_y: end.1,
            width: 1.0,
            ..Default::default()
        };
        let p = gradient_paint(&g("linear", (0.5, 1.0)), 1.0);
        let inv = inverse(&p);
        let at = |x, y| {
            let q = inv.apply(Point::new(x, y));
            (q.x, q.y)
        };
        assert!(close(at(0.0, 0.5), (0.5, 0.0)));
        assert!(close(at(1.0, 0.5), (0.5, 1.0)));
        // Radial: centre at the start, radius out to the end.
        let p = gradient_paint(&g("radial", (0.5, 0.25)), 1.0);
        let inv = inverse(&p);
        let at = |x, y| {
            let q = inv.apply(Point::new(x, y));
            (q.x, q.y)
        };
        assert!(close(at(0.5, 0.5), (0.5, 0.0)));
        assert!(close(at(1.0, 0.5), (0.5, 0.25)));
    }

    #[test]
    fn text_becomes_styled_runs() {
        let c = convert_src(
            "text T 0,0 \"One **two**\\nThree\" size=20 weight=500 italic upper align=center ls=1 lh=1.5\n",
        );
        let t = layer(&c.json, "T");
        assert_eq!(t["characters"], "One two\nThree");
        assert_eq!(t["textAlignHorizontal"], "CENTER");
        assert_eq!(t["textAutoResize"], "WIDTH_AND_HEIGHT");
        let runs = t["runs"].as_array().unwrap();
        let texts: Vec<&str> = runs.iter().map(|r| r["text"].as_str().unwrap()).collect();
        assert_eq!(texts, ["One ", "two\n", "Three"]);
        assert_eq!(runs[0]["fontFamily"], "Source Sans Pro");
        assert_eq!(runs[0]["fontWeight"], 500.0);
        assert_eq!(runs[1]["fontWeight"], 700.0);
        assert_eq!(runs[0]["italic"], true);
        assert_eq!(runs[0]["textCase"], "UPPER");
        assert_eq!(runs[0]["fontSize"], 20.0);
        assert_eq!(runs[0]["lineHeight"], 1.5);
        assert_eq!(runs[0]["letterSpacing"], 1.0);
    }

    #[test]
    fn components_mark_mains_copies_and_their_layers() {
        let c = convert_src(
            "component Chip 80x30 0,0 #EEE\n  text Label 0,0 80x30 \"Chip\"\nboard B 200x100 0,100\n  use Chip 10,10 name=Mine Label=\"Hi\"\n",
        );
        let main = layer(&c.json, "Chip");
        let copy = layer(&c.json, "Mine");
        let comp = main["mainOf"].as_str().unwrap();
        assert_eq!(copy["instanceOf"], comp);
        assert_eq!(copy["ref"], main["id"]);
        assert_eq!(copy["children"][0]["ref"], main["children"][0]["id"]);
        assert_eq!(copy["children"][0]["characters"], "Hi");
    }

    #[test]
    fn effects_and_strokes() {
        let c = convert_src(
            "rect R 0,0 10x10 #FFF stroke=#000/3/outer dash=dashed shadow=1,2,3,4,#000@0.5 blur=2\nline L 0,0 10,10 start=round end=arrow\n",
        );
        let r = layer(&c.json, "R");
        assert_eq!(r["strokeWeight"], 3.0);
        assert_eq!(r["strokeAlign"], "OUTSIDE");
        assert_eq!(r["dashPattern"], json!([13.0, 13.0]));
        assert_eq!(r["effects"][0]["type"], "DROP_SHADOW");
        assert_eq!(r["effects"][0]["offset"], json!({"x": 1.0, "y": 2.0}));
        assert_eq!(r["effects"][0]["spread"], 4.0);
        assert_eq!(r["effects"][0]["color"]["a"], 0.5);
        assert_eq!(r["effects"][1]["radius"], 4.0);
        let l = layer(&c.json, "L");
        assert_eq!(l["strokeAlign"], "CENTER");
        assert_eq!(l["strokeCaps"], json!(["ROUND", "ARROW_LINES"]));
    }

    #[test]
    fn tokens_become_collections_with_modes_and_aliases() {
        let c = convert_src(
            "tokens Core\n  color color red=#FF0000 blue=#0000FF\n  opacity fade=0.5\n  radius r md=8\n  font-size size body=16\n  typography type.body size={size.body} weight=600\n  color accent={color.red}\ntokens Light\n  color bg={color.red}\ntokens Dark\n  color bg={color.blue}\ntheme Mode/Light sets=Core,Light\ntheme Mode/Dark sets=Core,Dark active\nrect R 0,0 10x10 {bg} r={r.md} opacity={fade}\ntext T 0,20 \"Hi\" typo={type.body} {accent}\n",
        );
        let v = &c.json["variables"];
        let cols = v["collections"].as_array().unwrap();
        assert_eq!(cols.len(), 2);
        assert_eq!(cols[0]["name"], "Core");
        assert_eq!(cols[0]["modes"], json!(["Value"]));
        assert_eq!(cols[1]["name"], "Mode");
        assert_eq!(cols[1]["modes"], json!(["Light", "Dark"]));
        assert_eq!(cols[1]["active"], "Dark");
        let var = |col: usize, token: &str| {
            cols[col]["variables"]
                .as_array()
                .unwrap()
                .iter()
                .find(|x| x["token"] == token)
                .unwrap_or_else(|| panic!("no variable {token}"))
                .clone()
        };
        assert_eq!(var(0, "color.red")["name"], "color/red");
        assert_eq!(
            var(0, "color.red")["values"],
            json!([{"r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0}])
        );
        assert_eq!(var(0, "accent")["values"], json!([{"alias": "color.red"}]));
        // Figma's opacity variables are percentages.
        assert_eq!(var(0, "fade")["values"], json!([50.0]));
        assert_eq!(var(0, "fade")["scopes"], json!(["OPACITY"]));
        assert_eq!(
            var(1, "bg")["values"],
            json!([{"alias": "color.red"}, {"alias": "color.blue"}])
        );
        let style = &v["textStyles"][0];
        assert_eq!(style["name"], "type/body");
        assert_eq!(style["fontWeight"], 600.0);
        assert_eq!(style["bindings"], json!({"fontSize": "size.body"}));

        let rect = layer(&c.json, "R");
        assert_eq!(rect["tokens"]["fills"], "bg");
        assert_eq!(rect["tokens"]["topLeftRadius"], "r.md");
        assert_eq!(rect["tokens"]["opacity"], "fade");
        let text = layer(&c.json, "T");
        assert_eq!(
            text["tokens"],
            json!({"fills": "accent", "textStyle": "type.body"})
        );
    }
}

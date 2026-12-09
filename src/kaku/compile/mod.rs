//! Compiling a .kaku document into Penpot shapes.
//!
//! Everything Penpot stores redundantly (selection rects, corner points,
//! transform matrices, group bounds, ids, parent links) is derived here, so
//! the source only states intent.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use blake2::{Blake2b, Digest, digest::consts::U32};
use serde_json::{Map, Value, json};

use super::notes::{self, Action, Annotation, Annotations, Screen};
use super::parse::{Arg, Doc, Kind, Node, Style};
use super::pathd::{self, P, Seg};
use super::tokens::{self, Resolved, Tokens};
use crate::diag::Diag;
use crate::geom::{Matrix, Point};
use crate::model::Shape;
use crate::render::Resources;
use crate::render::layout;

mod annotate;
mod components;
mod emit;
mod flow;
mod flow_opts;
mod item;
mod options;
mod paint;
#[cfg(test)]
pub(crate) mod tests;
mod text;
mod variant;

pub use text::text_fonts;
pub use variant::Set as VariantSet;

/// A component's variants, as its `variant` lines give them: `None`
/// without variant lines, or when they have errors (which compiling
/// reports).
pub fn component_variants(component: &Node) -> Option<VariantSet> {
    variant::set(component).ok().flatten()
}

use components::{CompMeta, component_names};
use emit::{FileContext, Index, dedup};
use flow::{Align, Flow, Justify, Lay, Mode, Sizing, Track};
use item::{Body, Item};
use options::{BLEND_MODES, allowed_keys, flag_names, parse_num};

pub const ROOT_ID: &str = "00000000-0000-0000-0000-000000000000";
const DEFAULT_FILL: &str = "#B1B2B5";
const DEFAULT_FONT: &str = "sourcesanspro";
/// Gap between boards placed automatically on a page.
const BOARD_GAP: f64 = 100.0;

/// Where a built shape came from.
#[derive(Debug, Clone)]
pub struct Origin {
    /// The drawing's line; for a shape from an imported file, the line of
    /// the `import` that brought it in.
    pub line: usize,
    pub path: String,
    /// For a shape from an imported file: that file and the line in it.
    pub imported: Option<(String, usize)>,
}

impl Origin {
    /// `line N`, or `FILE:N` for a shape from an imported file.
    pub fn place(&self) -> String {
        match &self.imported {
            Some((file, line)) => format!("{file}:{line}"),
            None => format!("line {}", self.line),
        }
    }
}

pub struct BuiltPage {
    pub id: String,
    pub name: String,
    pub background: Option<String>,
    /// Emitted as shapes when they are asked for ([`BuiltPage::shapes`]).
    items: Vec<Item>,
    drawing: Arc<FileContext>,
}

pub struct BuiltMedia {
    pub media: Value,
    pub object: Value,
    pub storage_id: String,
    pub ext: &'static str,
    pub bytes: Vec<u8>,
}

pub struct Built {
    pub file_id: String,
    pub file_name: String,
    pub pages: Vec<BuiltPage>,
    pub media: Vec<BuiltMedia>,
    /// Library entries: components, colours (from `palette`) and
    /// typographies (from text `style`s).
    pub components: Vec<Value>,
    pub colors: Vec<Value>,
    pub typographies: Vec<Value>,
    /// `tokens.json`, when the drawing defines design tokens.
    pub tokens: Option<Value>,
    pub origins: HashMap<String, Origin>,
    /// Hints found while compiling (e.g. a token colour that can't stay
    /// linked), reported by lint.
    pub notes: Vec<Diag>,
    /// What the `note`, `on` and `when` lines say, by shape.
    pub annotations: Annotations,
}

pub struct Ctx<'a> {
    /// Directory image paths are relative to.
    pub base_dir: &'a Path,
    /// File name used when the source has no `file` line.
    pub name: &'a str,
    /// Text measurement (fonts).
    pub res: &'a dyn Resources,
    /// Token themes to apply instead of the drawing's active ones.
    pub themes: &'a [String],
}

fn fnv(seed: u64, s: &str) -> u64 {
    let mut h = seed;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// A stable UUID derived from `seed`, so rebuilding gives the same file.
pub fn make_id(seed: &str) -> String {
    let a = fnv(0xcbf2_9ce4_8422_2325, seed);
    let b = fnv(a ^ 0x9e37_79b9_7f4a_7c15, seed);
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xfff,
        ((b >> 48) & 0x3fff) | 0x8000,
        b & 0xffff_ffff_ffff
    )
}

struct Compiler<'a> {
    doc: &'a Doc,
    ctx: &'a Ctx<'a>,
    errors: Vec<Diag>,
    media: Vec<BuiltMedia>,
    /// content hash -> the media made from that content
    media_ids: HashMap<String, MediaRef>,
    /// Image path -> its media, so an image used many times is read and
    /// hashed once.
    media_paths: HashMap<PathBuf, MediaRef>,
    next_board_x: f64,
    file_id: String,
    /// Component definitions by name, compiled on first use.
    comp_nodes: HashMap<String, &'a Node>,
    /// Components with `variant` lines, by name.
    sets: HashMap<String, variant::Set>,
    /// Compiled mains, by component key (`comp_key`).
    comp_cache: HashMap<String, Option<Item>>,
    /// Component key -> the component's name, and a variant's properties.
    comp_meta: HashMap<String, CompMeta>,
    comp_stack: Vec<String>,
    /// > 0 while compiling a component's main (copies made there are nested).
    in_component: usize,
    /// Text style name -> library typography id.
    typos: HashMap<String, String>,
    /// Design tokens of the active themes.
    tokens: Tokens,
    notes: Vec<Diag>,
    /// Text lines that choose a font (font=, typo=, a typography style) and
    /// those that fall back to the default, for the mixed-font hint.
    font_set: BTreeMap<usize, String>,
    /// Line -> the styles the text uses (none of which sets a font).
    font_default: BTreeMap<usize, Option<String>>,
    /// Text lines with their own `align=`: the alignment and whether the
    /// text is in a layout, while every text made from the line is one line
    /// that sizes to fit (so the alignment does nothing); `None` once one
    /// isn't.
    align_noop: BTreeMap<usize, Option<(String, bool)>>,
    /// Text sizes already measured: every copy of a component, and every
    /// pass of a layout, measures its texts again.
    text_sizes: RefCell<HashMap<TextKey, Option<(f64, f64)>>>,
}

/// An image's media id, width, height and mime type.
type MediaRef = (String, u32, u32, &'static str);

/// What decides a text's size: its content (as JSON), grow type, and box
/// width and height (as bits).
type TextKey = (String, &'static str, u64, u64);

/// A number, and the token it came from.
type NumToken = (f64, Option<String>);

/// Token types that may be applied to a Penpot attribute.
fn token_types_for(attr: &str) -> &'static [&'static str] {
    match attr {
        "fill" | "stroke-color" => &["color"],
        "r1" | "r2" | "r3" | "r4" => &["border-radius", "dimension"],
        "stroke-width" => &["stroke-width", "dimension"],
        "opacity" => &["opacity"],
        "rotation" => &["rotation", "number"],
        "font-size" => &["font-size"],
        "font-family" => &["font-family"],
        "font-weight" => &["font-weight"],
        "line-height" => &["number"],
        "letter-spacing" => &["letter-spacing"],
        "typography" => &["typography"],
        "row-gap" | "column-gap" | "p1" | "p2" | "p3" | "p4" => &["spacing", "dimension"],
        "width" | "height" => &["sizing", "dimension"],
        _ => &[],
    }
}

/// Known names for an "unknown name" error: those like `wanted` first (with
/// its last part in them, `Logo/Full` for `Brand/Logo`, or their last part
/// in it), and at most 20, so a large file's list stays readable.
pub(super) fn known_names(mut names: Vec<&str>, wanted: &str) -> String {
    const MAX: usize = 20;
    let last = |s: &str| {
        s.rsplit(['/', '.'])
            .next()
            .unwrap_or(s)
            .trim()
            .to_lowercase()
    };
    let w = last(wanted);
    let like = |s: &str| {
        let l = last(s);
        l == w
            || (w.len() >= 3 && s.to_lowercase().contains(&w))
            || (l.len() >= 3 && w.contains(&l))
    };
    names.sort();
    names.dedup();
    names.sort_by_key(|s| !like(s));
    let mut out = names[..names.len().min(MAX)].join(", ");
    if names.len() > MAX {
        out.push_str(&format!(", ... and {} more", names.len() - MAX));
    }
    out
}

/// `font-size` -> `fontSize` (Penpot's JSON keys).
fn camel(k: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in k.chars() {
        if c == '-' {
            up = true;
        } else if up {
            out.push(c.to_ascii_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

impl Compiler<'_> {
    fn err(&mut self, line: usize, msg: impl Into<String>) {
        self.errors.push(Diag::error(line, msg));
    }

    fn note(&mut self, line: usize, msg: impl Into<String>) {
        let mut d = Diag::error(line, msg);
        d.level = crate::diag::Level::Hint;
        self.notes.push(d);
    }

    /// The value of token `name`, checked against the attribute it is
    /// applied to.
    fn token(&self, name: &str, attr: &str, line: usize) -> Result<&Resolved, Diag> {
        let allowed = token_types_for(attr);
        match self.tokens.get(name) {
            Some((ty, v)) if allowed.contains(&ty.keyword) => Ok(v),
            Some((ty, _)) => Err(Diag::error(
                line,
                format!(
                    "'{{{name}}}' is a {} token, but this needs {}",
                    ty.keyword,
                    allowed.join(" or ")
                ),
            )),
            None => {
                let mut fitting: Vec<&str> = self
                    .tokens
                    .map
                    .iter()
                    .filter(|(_, (ty, _))| allowed.contains(&ty.keyword))
                    .map(|(k, _)| k.as_str())
                    .collect();
                fitting.sort_unstable();
                let near = tokens::closest(name, fitting.iter().copied());
                let known = if self.tokens.is_empty() {
                    "no tokens defined".to_string()
                } else if fitting.is_empty() {
                    format!("no {} tokens defined", allowed.join(" or "))
                } else if let [rest @ .., last] = near.as_slice() {
                    if rest.is_empty() {
                        format!("did you mean {last}?")
                    } else {
                        format!("did you mean {} or {last}?", rest.join(", "))
                    }
                } else if fitting.len() <= 5 {
                    format!("{} tokens: {}", allowed.join("/"), fitting.join(", "))
                } else {
                    format!(
                        "no {} token is named like it; `kaku token` lists all {}",
                        allowed.join("/"),
                        fitting.len()
                    )
                };
                Err(Diag::error(
                    line,
                    format!("unknown token '{{{name}}}' ({known})"),
                ))
            }
        }
    }

    /// A number or a `{token}` for `attr`: (value, token name).
    fn num_or_token(&self, spec: &str, attr: &str, line: usize) -> Result<Option<NumToken>, Diag> {
        match tokens::reference(spec.trim()) {
            Some(name) => match self.token(name, attr, line)? {
                Resolved::Num(v) => Ok(Some((*v, Some(name.to_string())))),
                _ => Err(Diag::error(line, format!("'{{{name}}}' is not a number"))),
            },
            None => Ok(parse_num(spec).map(|v| (v, None))),
        }
    }

    /// `parent`: the layout of the board the shape is in, if it has one.
    fn node(
        &mut self,
        n: &Node,
        origin: P,
        board: P,
        top: bool,
        parent: Option<Mode>,
    ) -> Vec<Item> {
        if n.kind == Kind::Use {
            return self.use_node(n, origin, parent);
        }
        let mut p = self.props(n, parent.is_some());
        let absolute = p
            .words()
            .iter()
            .chain(&p.style_words)
            .any(|w| w == "absolute");
        let in_flow = parent.is_some() && !absolute;
        if !self.check_arity(&p, &n.name, in_flow) {
            return vec![];
        }
        let flags_allowed = flag_names(n.kind);
        let mut flags = Vec::new();
        let mut colors = Vec::new();
        for w in p.words() {
            if flags_allowed.contains(&w.as_str()) {
                flags.push(w);
            } else {
                colors.push(w);
            }
        }
        let mut style_colors = Vec::new();
        for w in std::mem::take(&mut p.style_words) {
            if flags_allowed.contains(&w.as_str()) {
                flags.push(w);
            } else {
                style_colors.push(w);
            }
        }
        let fill_key = if n.kind == Kind::Text {
            "color"
        } else {
            "fill"
        };
        let mut fill_specs = colors;
        fill_specs.extend(p.all(fill_key));
        if n.kind == Kind::Text {
            fill_specs.extend(p.all("fill"));
        }
        if fill_specs.is_empty() {
            fill_specs = style_colors;
        }

        let points = p.points();
        let sizes = p.sizes();
        let strs = p.strs();
        let at = |pt: P| (origin.0 + pt.0, origin.1 + pt.1);

        let mut item = match n.kind {
            Kind::Use => unreachable!(),
            Kind::Board | Kind::Component => {
                let (lay, lay_tokens) = self.layout_opts(&mut p, n.line, &flags);
                let size = sizes.first().copied();
                let has_lay = lay.is_some();
                let sw = self.sizing(&mut p, n, "w", size.map(|s| s.0), in_flow, has_lay);
                let sh = self.sizing(&mut p, n, "h", size.map(|s| s.1), in_flow, has_lay);
                let (Some((sw, w, wt)), Some((sh, h, ht))) = (sw, sh) else {
                    return vec![];
                };
                let (x, y) = match points.first() {
                    Some(pt) => at(*pt),
                    None if top => (self.next_board_x, 0.0),
                    None => origin,
                };
                let clip = match p.get("clip").as_deref() {
                    None | Some("yes") | Some("true") => true,
                    Some("no") | Some("false") => false,
                    Some(other) => {
                        self.err(n.line, format!("clip must be yes or no, not '{other}'"));
                        true
                    }
                };
                let mode = lay.as_ref().map(|l| l.mode);
                let children = n
                    .children
                    .iter()
                    .flat_map(|c| self.node(c, (x, y), (w, h), false, mode))
                    .collect();
                let mut it = Item::new(n, Body::Board { clip, children });
                (it.x, it.y, it.w, it.h) = (x, y, w, h);
                if let Some(l) = lay.as_ref().filter(|l| l.mode == Mode::Grid) {
                    self.check_cells(&it, l);
                }
                it.lay = lay.map(Box::new);
                (it.flow.w, it.flow.h) = (sw, sh);
                for (attr, t) in lay_tokens
                    .into_iter()
                    .chain([("width", wt), ("height", ht)])
                {
                    if let Some(t) = t {
                        it.tokens.insert(attr.into(), t);
                    }
                }
                // A layout inside another one is laid out with it.
                if parent.is_none() && it.lay.is_some() {
                    flow::refresh(&mut it, self);
                }
                if top {
                    self.next_board_x = self.next_board_x.max(x + it.w + BOARD_GAP);
                }
                if fill_specs.is_empty() {
                    fill_specs.push("#FFFFFF".into());
                }
                it
            }
            Kind::Group => {
                let children: Vec<Item> = n
                    .children
                    .iter()
                    .flat_map(|c| self.node(c, origin, board, false, None))
                    .collect();
                if children.is_empty() {
                    self.err(
                        n.line,
                        format!("group '{}' has no shapes (indent them under it)", n.name),
                    );
                    return vec![];
                }
                Item::new(n, Body::Group { children })
            }
            Kind::Rect | Kind::Ellipse | Kind::Image => {
                let body = if n.kind == Kind::Ellipse {
                    Body::Ellipse
                } else {
                    Body::Rect
                };
                let size = sizes.first().copied();
                let sw = self.sizing(&mut p, n, "w", size.map(|s| s.0), in_flow, false);
                let sh = self.sizing(&mut p, n, "h", size.map(|s| s.1), in_flow, false);
                let (Some((sw, w, wt)), Some((sh, h, ht))) = (sw, sh) else {
                    return vec![];
                };
                let mut it = Item::new(n, body);
                let (x, y) = if in_flow { origin } else { at(points[0]) };
                (it.x, it.y, it.w, it.h) = (x, y, w, h);
                (it.flow.w, it.flow.h) = (sw, sh);
                for (attr, t) in [("width", wt), ("height", ht)] {
                    if let Some(t) = t {
                        it.tokens.insert(attr.into(), t);
                    }
                }
                it
            }
            Kind::Circle => {
                let r = p.nums()[0];
                let (cx, cy) = at(points[0]);
                let mut it = Item::new(n, Body::Ellipse);
                (it.x, it.y, it.w, it.h) = (cx - r, cy - r, 2.0 * r, 2.0 * r);
                it
            }
            Kind::Path => match pathd::parse(&strs[0]) {
                Ok(segs) => Item::new(
                    n,
                    Body::Path(pathd::map(&segs, |q| (q.0 + origin.0, q.1 + origin.1))),
                ),
                Err(e) => {
                    self.err(n.line, e);
                    return vec![];
                }
            },
            Kind::Line => Item::new(
                n,
                Body::Path(vec![Seg::M(at(points[0])), Seg::L(at(points[1]))]),
            ),
            Kind::Poly => {
                let mut segs = vec![Seg::M(at(points[0]))];
                segs.extend(points[1..].iter().map(|pt| Seg::L(at(*pt))));
                segs.push(Seg::Z);
                Item::new(n, Body::Path(segs))
            }
            Kind::Text => {
                let (x, y) = if in_flow { origin } else { at(points[0]) };
                match self.text(
                    n,
                    &mut p,
                    (x, y),
                    sizes.first().copied(),
                    &strs[0],
                    &fill_specs,
                    &flags,
                    in_flow,
                ) {
                    Some(it) => it,
                    None => return vec![],
                }
            }
        };

        // Fills.
        let closed = !matches!(n.kind, Kind::Line | Kind::Path)
            || matches!(&item.body, Body::Path(s) if s.last() == Some(&Seg::Z));
        let strokes = p.all("stroke");
        if n.kind == Kind::Image {
            let fit = p.get("fit").unwrap_or_else(|| "cover".into());
            if !["cover", "contain", "stretch"].contains(&fit.as_str()) {
                self.err(
                    n.line,
                    format!("fit must be cover, contain or stretch, not '{fit}'"),
                );
            }
            item.contain = fit == "contain";
            if !fill_specs.is_empty() {
                self.err(n.line, "image takes no fill colour");
            }
            match self.image_fill(&strs[0], fit != "stretch", n.line) {
                Ok(f) => item.fills.push(f),
                Err(e) => self.errors.push(e),
            }
        } else if n.kind != Kind::Text {
            if n.kind == Kind::Group && !fill_specs.is_empty() {
                self.err(n.line, "group takes no fill (put the colour on its shapes)");
            }
            let mut fills = Vec::new();
            let mut fill_tokens = Vec::new();
            for spec in &fill_specs {
                match self.fill(spec, n.line) {
                    Ok(Some(f)) => {
                        fills.push(f);
                        fill_tokens.push(self.color_token(spec, n.line));
                    }
                    Ok(None) => {
                        fills.clear();
                        fill_tokens.clear();
                    }
                    Err(e) => self.errors.push(e),
                }
            }
            match fill_tokens.as_slice() {
                [Some(t)] => {
                    item.tokens.insert("fill".into(), t.clone());
                }
                many if many.len() > 1 && many.iter().any(Option::is_some) => self.note(
                    n.line,
                    "Penpot links a colour token only to a shape with a single fill: these fills aren't linked",
                ),
                _ => {}
            }
            let defaults_to_fill = matches!(
                n.kind,
                Kind::Rect | Kind::Ellipse | Kind::Circle | Kind::Poly
            );
            if fill_specs.is_empty() && strokes.is_empty() && defaults_to_fill {
                fills.push(json!({"fillColor": DEFAULT_FILL, "fillOpacity": 1}));
            }
            fills.reverse();
            item.fills = fills;
        }

        // Strokes.
        let mut stroke_values = Vec::new();
        for (i, spec) in strokes.iter().enumerate() {
            match self.stroke(spec, closed, n.line) {
                Ok((s, color_token, width_token)) => {
                    stroke_values.push(s);
                    let linked = [("stroke-color", color_token), ("stroke-width", width_token)];
                    for (attr, t) in linked {
                        let Some(t) = t else { continue };
                        if i == 0 && strokes.len() == 1 {
                            item.tokens.insert(attr.into(), t);
                        } else {
                            self.note(
                                n.line,
                                format!("Penpot links {attr} tokens only to a shape with a single stroke: {{{t}}} isn't linked"),
                            );
                        }
                    }
                }
                Err(e) => self.errors.push(e),
            }
        }
        if n.kind == Kind::Line && strokes.is_empty() {
            stroke_values.push(
                json!({"strokeColor": "#000000", "strokeOpacity": 1, "strokeWidth": 1,
                                      "strokeAlignment": "center", "strokeStyle": "solid"}),
            );
        }
        let cap = p.get("cap");
        let start = p.get("start").or(cap.clone());
        let end = p.get("end").or(cap);
        let dash = p.get("dash");
        for s in stroke_values.iter_mut() {
            for (key, v) in [("strokeCapStart", &start), ("strokeCapEnd", &end)] {
                let Some(v) = v else { continue };
                let cap = match v.as_str() {
                    "round" | "square" => Some(v.as_str()),
                    "butt" | "none" => None,
                    "arrow" => Some("line-arrow"),
                    "triangle" => Some("triangle-arrow"),
                    "circle" => Some("circle-marker"),
                    "diamond" => Some("diamond-marker"),
                    "box" => Some("square-marker"),
                    other => {
                        self.errors.push(Diag::error(
                            n.line,
                            format!("cap '{other}' must be round, square, butt, arrow, triangle, circle, diamond or box"),
                        ));
                        None
                    }
                };
                if let Some(c) = cap {
                    s[key] = json!(c);
                }
            }
            if let Some(d) = &dash {
                if ["solid", "dashed", "dotted", "mixed"].contains(&d.as_str()) {
                    s["strokeStyle"] = json!(d);
                } else {
                    self.errors.push(Diag::error(
                        n.line,
                        format!("dash '{d}' must be solid, dashed, dotted or mixed"),
                    ));
                }
            }
        }
        item.strokes = stroke_values;

        // Other look options.
        if let Some(r) = p.get("r") {
            let vals: Result<Option<Vec<NumToken>>, Diag> = r
                .split(',')
                .map(|part| self.num_or_token(part, "r1", n.line))
                .collect();
            match vals {
                Ok(Some(v)) if v.len() == 1 && v[0].0 >= 0.0 => {
                    item.radii = [v[0].0; 4];
                    if let Some(t) = &v[0].1 {
                        for k in ["r1", "r2", "r3", "r4"] {
                            item.tokens.insert(k.into(), t.clone());
                        }
                    }
                }
                Ok(Some(v)) if v.len() == 4 => {
                    for (i, (val, t)) in v.into_iter().enumerate() {
                        item.radii[i] = val;
                        if let Some(t) = t {
                            item.tokens.insert(format!("r{}", i + 1), t);
                        }
                    }
                }
                Err(e) => self.errors.push(e),
                _ => self.err(n.line, format!("r must be N or TL,TR,BR,BL, not '{r}'")),
            }
        }
        if let Some(o) = p.get("opacity") {
            match self.num_or_token(&o, "opacity", n.line) {
                Ok(Some((v, t))) if (0.0..=1.0).contains(&v) => {
                    item.opacity = Some(v);
                    if let Some(t) = t {
                        item.tokens.insert("opacity".into(), t);
                    }
                }
                Err(e) => self.errors.push(e),
                _ => self.err(n.line, format!("opacity must be 0..1, not '{o}'")),
            }
        }
        if let Some(b) = p.get("blend") {
            if BLEND_MODES.contains(&b.as_str()) {
                item.blend = Some(b);
            } else {
                self.err(n.line, format!("unknown blend mode '{b}'"));
            }
        }
        if let Some(b) = p.get("blur") {
            match parse_num(&b).filter(|v| *v >= 0.0) {
                Some(v) => item.blur = Some(v),
                None => self.err(n.line, format!("blur must be a number, not '{b}'")),
            }
        }
        for (key, inner) in [("shadow", false), ("inner-shadow", true)] {
            for spec in p.all(key) {
                match self.shadow(&spec, inner, n.line) {
                    Ok(s) => item.shadows.push(s),
                    Err(e) => self.errors.push(e),
                }
            }
        }
        item.hidden = flags.iter().any(|f| f == "hidden");
        let mut child = self.child_opts(&mut p, n.line, parent, absolute);
        (child.w, child.h) = (item.flow.w, item.flow.h);
        item.flow = child;
        if !matches!(n.kind, Kind::Board | Kind::Component) && flags.iter().any(|f| f == "wrap") {
            self.err(n.line, "'wrap' is for a board or component with layout=row");
        }

        // Geometry operations: rotate, then repeat, then mirror.
        if let Some(r) = p.get("rotate") {
            match self.num_or_token(&r, "rotation", n.line) {
                Ok(Some((deg, t))) => {
                    let c = item.center();
                    item.rotate_about(c, deg);
                    // Paths and groups bake the rotation into their points.
                    if let Some(t) = t
                        && (item.rot - deg).abs() < 1e-9
                    {
                        item.tokens.insert("rotation".into(), t);
                    }
                }
                Err(e) => self.errors.push(e),
                Ok(None) => self.err(n.line, format!("rotate must be degrees, not '{r}'")),
            }
        }
        self.annotate(&mut item, n);
        let mut items = vec![item];
        if let Some(rep) = p.get("repeat") {
            self.repeat(&mut items, &rep, n.line, in_flow);
        }
        for (key, horizontal) in [("mirror", true), ("mirror-y", false)] {
            let Some(v) = p.get(key) else { continue };
            if in_flow {
                self.err(
                    n.line,
                    format!("{key}= doesn't work in a layout (the layout places shapes): add 'absolute' to place it yourself"),
                );
                continue;
            }
            let axis = if v == "center" {
                Some(if horizontal {
                    origin.0 + board.0 / 2.0
                } else {
                    origin.1 + board.1 / 2.0
                })
            } else {
                parse_num(&v).map(|a| a + if horizontal { origin.0 } else { origin.1 })
            };
            let Some(axis) = axis else {
                self.err(
                    n.line,
                    format!("{key} must be a coordinate or 'center', not '{v}'"),
                );
                continue;
            };
            let copies: Vec<Item> = items
                .iter()
                .map(|it| {
                    let mut c = it.clone();
                    c.reflect(axis, horizontal);
                    c.rename(format!("{} (mirrored)", it.name));
                    c
                })
                .collect();
            items.extend(copies);
        }

        let allowed = allowed_keys(n.kind, parent.is_some());
        for o in p.kv.iter().filter(|o| !o.from_style) {
            let k = &o.key;
            if !allowed.contains(&k.as_str()) {
                self.errors.push(Diag::error(
                    n.line,
                    format!(
                        "{} doesn't take '{k}=' (options: {})",
                        n.kind.keyword(),
                        allowed.join(" ")
                    ),
                ));
            } else if !o.used && k != "style" {
                self.errors
                    .push(Diag::error(n.line, format!("'{k}=' has no effect here")));
            }
        }
        items
    }

    fn repeat(&mut self, items: &mut Vec<Item>, rep: &str, line: usize, in_flow: bool) {
        let vals: Option<Vec<f64>> = rep.split(',').map(parse_num).collect();
        match vals.as_deref() {
            Some([count, rest @ ..])
                if *count >= 1.0 && rest.len() <= 2 && count.fract() == 0.0 =>
            {
                let dx = rest.first().copied().unwrap_or(0.0);
                let dy = rest.get(1).copied().unwrap_or(0.0);
                if in_flow && (dx != 0.0 || dy != 0.0) {
                    self.err(
                        line,
                        format!("in a layout, repeat= takes only the count (repeat={count}): the layout places the copies"),
                    );
                }
                let base = items[0].clone();
                for k in 1..(*count as usize) {
                    let mut c = base.clone();
                    c.translate(dx * k as f64, dy * k as f64);
                    c.rename(format!("{} {}", base.name, k + 1));
                    items.push(c);
                }
            }
            _ => self.err(
                line,
                format!("repeat must be COUNT,DX,DY (e.g. repeat=3,40,0), not '{rep}'"),
            ),
        }
    }
}

impl flow::Measure for Compiler<'_> {
    fn text_height(&self, content: &Value, w: f64) -> f64 {
        self.measure_text(w, 0.0, "auto-height", content)
            .map(|s| s.1)
            .unwrap_or(0.0)
    }
}

/// Compile a drawing. Findings and origins in imported files point at them
/// (see [`super::Sources::relocate`]).
pub fn compile(doc: &Doc, ctx: &Ctx) -> Result<Built, Vec<Diag>> {
    let mut out = build(doc, ctx);
    let sources = &doc.sources;
    match &mut out {
        Ok(built) => {
            sources.relocate_all(&mut built.notes);
            let a = &mut built.annotations;
            for n in a.shapes.values_mut().chain(a.pages.values_mut()).flatten() {
                if let Some((file, line, via)) = sources.locate(n.line) {
                    n.imported = Some((file.to_string(), line));
                    n.line = via;
                }
            }
            for o in built.origins.values_mut() {
                if let Some((file, line, via)) = sources.locate(o.line) {
                    o.imported = Some((file.to_string(), line));
                    o.line = via;
                }
            }
        }
        Err(errors) => sources.relocate_all(errors),
    }
    out
}

fn build(doc: &Doc, ctx: &Ctx) -> Result<Built, Vec<Diag>> {
    let file_name = doc
        .file_name
        .clone()
        .unwrap_or_else(|| ctx.name.to_string());
    let file_id = make_id(&format!("file|{file_name}"));
    let mut c = Compiler {
        doc,
        ctx,
        errors: Vec::new(),
        media: Vec::new(),
        media_ids: HashMap::new(),
        media_paths: HashMap::new(),
        next_board_x: 0.0,
        file_id: file_id.clone(),
        comp_nodes: HashMap::new(),
        sets: HashMap::new(),
        comp_cache: HashMap::new(),
        comp_meta: HashMap::new(),
        comp_stack: Vec::new(),
        in_component: 0,
        typos: HashMap::new(),
        tokens: Tokens::default(),
        notes: Vec::new(),
        font_set: BTreeMap::new(),
        font_default: BTreeMap::new(),
        align_noop: BTreeMap::new(),
        text_sizes: RefCell::default(),
    };
    let (resolved, token_errors) = tokens::resolve(&doc.token_sets, &doc.themes, ctx.themes);
    c.tokens = resolved;
    c.errors.extend(token_errors);
    for page in &doc.pages {
        for n in page.nodes.iter().filter(|n| n.kind == Kind::Component) {
            if c.comp_nodes.insert(n.name.clone(), n).is_some() {
                c.err(n.line, format!("component '{}' is defined twice", n.name));
            }
            match variant::set(n) {
                Ok(Some(set)) => {
                    c.sets.insert(n.name.clone(), set);
                }
                Ok(None) => {}
                Err(errs) => c.errors.extend(errs),
            }
        }
    }
    let typographies = c.build_typographies();
    let mut palette: Vec<(&String, &(String, usize))> = doc.palette.iter().collect();
    palette.sort_by_key(|(_, (_, line))| *line);
    for (name, (value, line)) in palette {
        if !value.starts_with('#') {
            c.err(
                *line,
                format!("palette colour '{name}' must be #hex (optionally @opacity)"),
            );
        } else if let Err(e) = c.color(value, *line) {
            c.errors.push(e);
        }
    }

    let mut colors = Vec::new();
    let mut entries: Vec<(&String, &(String, usize))> = doc.palette.iter().collect();
    entries.sort_by_key(|(_, (_, line))| *line);
    for (name, (value, line)) in entries {
        if let Ok(col) = c.color(value, *line) {
            let (path, short, _) = component_names(name);
            colors.push(
                json!({"id": c.lib_color_id(name), "name": short, "path": path,
                               "color": col.hex.to_ascii_lowercase(), "opacity": col.opacity}),
            );
        }
    }
    let mut origins = HashMap::new();
    let mut main_ids = HashMap::new();
    let mut refs = Vec::new();
    let mut components = Vec::new();
    let mut pages = Vec::new();
    let mut annotations = Annotations::default();
    for (index, page) in doc.pages.iter().enumerate() {
        c.next_board_x = 0.0;
        let mut items: Vec<Item> = page
            .nodes
            .iter()
            .flat_map(|n| {
                if n.kind == Kind::Component {
                    c.place_component(n)
                } else {
                    c.node(n, (0.0, 0.0), (0.0, 0.0), true, None)
                }
            })
            .collect();
        for it in &items {
            c.check_fills(it);
        }
        let background = match &page.background {
            Some(bg) => match c.color(bg, page.line) {
                Ok(col) => Some(col.hex),
                Err(e) => {
                    c.errors.push(e);
                    None
                }
            },
            None => None,
        };
        let page_id = make_id(&format!("{file_id}|page|{index}|{}", page.name));
        let mut indexer = Index {
            page_id: &page_id,
            file_id: &file_id,
            origins: &mut origins,
            main_ids: &mut main_ids,
            refs: &mut refs,
            components: &mut components,
            comp_meta: &c.comp_meta,
            annotations: &mut annotations.shapes,
        };
        for (i, it) in items.iter_mut().enumerate() {
            indexer.item(it, ROOT_ID, i, "");
        }
        for it in &items {
            if matches!(it.body, Body::Board { .. }) && !it.link.main && !it.variant_container {
                let start = page
                    .nodes
                    .iter()
                    .find(|n| n.line == it.line && n.kind == Kind::Board)
                    .and_then(|n| n.start.clone());
                annotations.screens.push(Screen {
                    id: it.id.clone(),
                    name: it.name.clone(),
                    page: page.name.clone(),
                    line: it.line,
                    start,
                });
            }
        }
        if !page.notes.is_empty() {
            annotations
                .pages
                .insert(page_id.clone(), page.notes.clone());
        }
        pages.push((page_id, page.name.clone(), background, items));
    }
    c.resolve_targets(&mut annotations);
    if !c.errors.is_empty() {
        return Err(dedup(c.errors));
    }
    // Every copy points at a shape of its main, which may be on any page.
    for key in refs {
        if !main_ids.contains_key(&key) {
            c.err(0, format!("internal error: no main shape for {key}"));
        }
    }
    if !c.errors.is_empty() {
        return Err(dedup(c.errors));
    }
    let drawing = Arc::new(FileContext {
        file_id: file_id.clone(),
        main_ids,
        comp_meta: std::mem::take(&mut c.comp_meta),
    });
    let pages = pages
        .into_iter()
        .map(|(id, name, background, items)| BuiltPage {
            id,
            name,
            background,
            items,
            drawing: Arc::clone(&drawing),
        })
        .collect();
    for (line, noop) in std::mem::take(&mut c.align_noop) {
        let Some((align, in_flow)) = noop else {
            continue;
        };
        let fix = if in_flow {
            "Give it w=fill to align it across its layout, or w=N"
        } else {
            "Give it w=N or WxH to align it in that width"
        };
        let mut d = Diag::error(
            line,
            format!(
                "align={align} does nothing here: a text without a box is as wide as its line. {fix}"
            ),
        );
        d.level = crate::diag::Level::Warning;
        c.notes.push(d);
    }
    if let Some((&first, family)) = c.font_set.iter().next() {
        let family = family.clone();
        for (line, styles) in std::mem::take(&mut c.font_default) {
            // A warning, not a hint: the mix shows in every render.
            let fix = match styles {
                Some(s) if s.contains(',') => format!(
                    "none of its styles ({s}) sets a font: add font= or typo= (with a font) to one of them"
                ),
                Some(s) => format!(
                    "its style '{s}' sets no font: add font= or typo= (with a font) to that style"
                ),
                None => "add font=, typo= (with a font) or a style that sets one".to_string(),
            };
            let mut d = Diag::error(
                line,
                format!(
                    "no font is set, so this text uses the default Source Sans Pro, \
                     while other texts set one ('{family}' on {}); {fix}",
                    doc.sources.place(first)
                ),
            );
            d.level = crate::diag::Level::Warning;
            c.notes.push(d);
        }
    }
    let tokens = tokens::to_json(&file_id, &doc.token_sets, &doc.themes, &c.tokens);
    Ok(Built {
        file_id,
        file_name,
        pages,
        media: c.media,
        components,
        colors,
        typographies,
        tokens,
        origins,
        notes: c.notes,
        annotations,
    })
}

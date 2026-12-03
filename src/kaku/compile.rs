//! Compiling a .kaku document into Penpot shapes.
//!
//! Everything Penpot stores redundantly (selection rects, corner points,
//! transform matrices, group bounds, ids, parent links) is derived here, so
//! the source only states intent.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::path::Path;

use blake2::{Blake2b, Digest, digest::consts::U32};
use serde_json::{Map, Value, json};

use super::parse::{Arg, Doc, Kind, Node, Style};
use super::pathd::{self, P, Seg};
use super::tokens::{self, Resolved, Tokens};
use crate::diag::Diag;
use crate::geom::{Matrix, Point};
use crate::model::Shape;
use crate::render::Resources;
use crate::render::layout;

#[path = "flow.rs"]
mod flow;
#[path = "variant.rs"]
mod variant;
use flow::{Align, Flow, Justify, Lay, Mode, Sizing, Track};

pub const ROOT_ID: &str = "00000000-0000-0000-0000-000000000000";
const DEFAULT_FILL: &str = "#B1B2B5";
const DEFAULT_FONT: &str = "sourcesanspro";
/// Gap between boards placed automatically on a page.
const BOARD_GAP: f64 = 100.0;

/// Where a built shape came from.
#[derive(Debug, Clone)]
pub struct Origin {
    pub line: usize,
    pub path: String,
}

pub struct BuiltPage {
    pub id: String,
    pub name: String,
    pub background: Option<String>,
    pub shapes: Vec<Value>,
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

// ---------------------------------------------------------------- ids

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

// ---------------------------------------------------------------- items

/// How a shape takes part in components.
#[derive(Debug, Clone, Default)]
struct Link {
    /// Head of a main or of a copy of this component.
    comp: Option<String>,
    /// Top-most head: not nested inside another main or copy.
    root: bool,
    /// Head of the component's main.
    main: bool,
    /// Inside the main of a component, at this child-index path (what
    /// copies point to).
    src: Option<(String, Vec<usize>)>,
    /// In a copy: the counterpart in the main it was copied from.
    shape_ref: Option<(String, Vec<usize>)>,
    /// Attribute groups a copy overrides.
    touched: Vec<&'static str>,
}

impl Link {
    fn touch(&mut self, group: &'static str) {
        if !self.touched.contains(&group) {
            self.touched.push(group);
        }
    }
}

/// Splits `Button/Primary` into Penpot's (path, name, full name).
fn component_names(raw: &str) -> (String, String, String) {
    let parts: Vec<&str> = raw
        .split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let name = parts.last().copied().unwrap_or(raw).to_string();
    let path = parts[..parts.len().saturating_sub(1)].join(" / ");
    (path, name, parts.join(" / "))
}

fn path_key(p: &[usize]) -> String {
    p.iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(".")
}

#[derive(Debug, Clone)]
enum Body {
    Board { clip: bool, children: Vec<Item> },
    Group { children: Vec<Item> },
    Rect,
    Ellipse,
    Path(Vec<Seg>),
    Text { content: Value, grow: &'static str },
}

/// A shape in absolute page coordinates, before ids are assigned.
#[derive(Debug, Clone)]
struct Item {
    name: String,
    line: usize,
    body: Body,
    /// Unrotated box (rects, ellipses, texts, boards).
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    rot: f64,
    radii: [f64; 4],
    /// Penpot order: top-most first.
    fills: Vec<Value>,
    strokes: Vec<Value>,
    shadows: Vec<Value>,
    blur: Option<f64>,
    opacity: Option<f64>,
    blend: Option<String>,
    hidden: bool,
    link: Link,
    /// Design tokens applied to this shape: Penpot attribute -> token name.
    tokens: BTreeMap<String, String>,
    /// A board's layout (`layout=`).
    lay: Option<Box<Lay>>,
    /// How the shape takes part in its board's layout, and how a board
    /// with a layout sizes itself.
    flow: Flow,
    /// The board that holds a component's variants.
    variant_container: bool,
}

fn rotate_point(p: P, c: P, deg: f64) -> P {
    let q = Matrix::rotate(deg).apply(Point::new(p.0 - c.0, p.1 - c.1));
    (q.x + c.0, q.y + c.1)
}

fn flip_gradients(values: &mut [Value], horizontal: bool) {
    let (a, b) = if horizontal {
        ("startX", "endX")
    } else {
        ("startY", "endY")
    };
    for v in values {
        for key in ["fillColorGradient", "strokeColorGradient"] {
            if let Some(g) = v.get_mut(key) {
                for k in [a, b] {
                    if let Some(n) = g.get(k).and_then(|n| n.as_f64()) {
                        g[k] = json!(1.0 - n);
                    }
                }
            }
        }
    }
}

impl Item {
    fn new(n: &Node, body: Body) -> Item {
        Item {
            name: n.name.clone(),
            line: n.line,
            body,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            rot: 0.0,
            radii: [0.0; 4],
            fills: Vec::new(),
            strokes: Vec::new(),
            shadows: Vec::new(),
            blur: None,
            opacity: None,
            blend: None,
            hidden: false,
            link: Link::default(),
            tokens: BTreeMap::new(),
            lay: None,
            flow: Flow::default(),
            variant_container: false,
        }
    }

    fn children_mut(&mut self) -> Option<&mut Vec<Item>> {
        match &mut self.body {
            Body::Board { children, .. } | Body::Group { children } => Some(children),
            _ => None,
        }
    }

    fn translate(&mut self, dx: f64, dy: f64) {
        if let Body::Path(segs) = &mut self.body {
            *segs = pathd::map(segs, |p| (p.0 + dx, p.1 + dy));
        }
        if let Some(ch) = self.children_mut() {
            ch.iter_mut().for_each(|c| c.translate(dx, dy));
        }
        self.x += dx;
        self.y += dy;
    }

    /// Mirror across the vertical line x=axis (horizontal) or horizontal line y=axis.
    fn reflect(&mut self, axis: f64, horizontal: bool) {
        let f = |p: P| {
            if horizontal {
                (2.0 * axis - p.0, p.1)
            } else {
                (p.0, 2.0 * axis - p.1)
            }
        };
        if let Body::Path(segs) = &mut self.body {
            *segs = pathd::map(segs, f);
        }
        if let Some(ch) = self.children_mut() {
            ch.iter_mut().for_each(|c| c.reflect(axis, horizontal));
        }
        let r = self.radii;
        if horizontal {
            self.x = 2.0 * axis - self.x - self.w;
            self.radii = [r[1], r[0], r[3], r[2]];
        } else {
            self.y = 2.0 * axis - self.y - self.h;
            self.radii = [r[3], r[2], r[1], r[0]];
        }
        self.rot = -self.rot;
        flip_gradients(&mut self.fills, horizontal);
        flip_gradients(&mut self.strokes, horizontal);
    }

    fn rotate_about(&mut self, c: P, deg: f64) {
        match &mut self.body {
            Body::Path(segs) => *segs = pathd::map(segs, |p| rotate_point(p, c, deg)),
            Body::Group { children } => children.iter_mut().for_each(|ch| ch.rotate_about(c, deg)),
            _ => {
                let center = rotate_point((self.x + self.w / 2.0, self.y + self.h / 2.0), c, deg);
                self.x = center.0 - self.w / 2.0;
                self.y = center.1 - self.h / 2.0;
                self.rot += deg;
            }
        }
    }

    fn box_corners(&self) -> [P; 4] {
        let c = (self.x + self.w / 2.0, self.y + self.h / 2.0);
        [
            (self.x, self.y),
            (self.x + self.w, self.y),
            (self.x + self.w, self.y + self.h),
            (self.x, self.y + self.h),
        ]
        .map(|p| rotate_point(p, c, self.rot))
    }

    fn extent_points(&self) -> Vec<P> {
        match &self.body {
            Body::Path(segs) => pathd::sample(segs),
            Body::Group { children } => children.iter().flat_map(|c| c.extent_points()).collect(),
            _ => self.box_corners().to_vec(),
        }
    }

    /// Axis-aligned bounds (x, y, w, h).
    fn bounds(&self) -> (f64, f64, f64, f64) {
        let pts = self.extent_points();
        if pts.is_empty() {
            return (self.x, self.y, 0.0, 0.0);
        }
        let (mut x1, mut y1, mut x2, mut y2) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (x, y) in pts {
            x1 = x1.min(x);
            y1 = y1.min(y);
            x2 = x2.max(x);
            y2 = y2.max(y);
        }
        (x1, y1, x2 - x1, y2 - y1)
    }

    fn center(&self) -> P {
        let (x, y, w, h) = self.bounds();
        (x + w / 2.0, y + h / 2.0)
    }

    fn rename(&mut self, name: String) {
        self.name = name;
    }

    fn children(&self) -> &[Item] {
        match &self.body {
            Body::Board { children, .. } | Body::Group { children } => children,
            _ => &[],
        }
    }

    /// Mark every shape as part of component `comp`'s main.
    fn mark_src(&mut self, comp: &str, path: &mut Vec<usize>) {
        self.link.src = Some((comp.to_string(), path.clone()));
        if let Some(ch) = self.children_mut() {
            for (i, c) in ch.iter_mut().enumerate() {
                path.push(i);
                c.mark_src(comp, path);
                path.pop();
            }
        }
    }

    /// Turn a copy of `comp`'s main into a copy pointing at it. Nested
    /// copies keep their component but now point into this main.
    fn relink(&mut self, comp: &str, path: &mut Vec<usize>) {
        self.link.shape_ref = Some((comp.to_string(), path.clone()));
        self.link.src = None;
        self.link.main = false;
        self.link.root = false;
        self.link.touched.clear();
        if let Some(ch) = self.children_mut() {
            for (i, c) in ch.iter_mut().enumerate() {
                path.push(i);
                c.relink(comp, path);
                path.pop();
            }
        }
    }

    /// First shape below this one with that name (depth first).
    /// The shape a `Child` or `Child/Grandchild` override names.
    fn find_mut(&mut self, target: &str) -> Option<&mut Item> {
        let mut path = Vec::new();
        let mut at: &Item = self;
        for part in target.split('/') {
            let p = at.find_path(part)?;
            for &i in &p {
                at = &at.children()[i];
            }
            path.extend(p);
        }
        let mut cur = self;
        for i in path {
            cur = &mut cur.children_mut()?[i];
        }
        Some(cur)
    }

    /// Child-index path to the first shape below with that name: direct
    /// children first, then deeper.
    fn find_path(&self, name: &str) -> Option<Vec<usize>> {
        let ch = self.children();
        if let Some(i) = ch.iter().position(|c| c.name == name) {
            return Some(vec![i]);
        }
        ch.iter().enumerate().find_map(|(i, c)| {
            let mut p = c.find_path(name)?;
            p.insert(0, i);
            Some(p)
        })
    }

    fn descendant_names(&self, out: &mut Vec<String>) {
        for c in self.children() {
            out.push(c.name.clone());
            c.descendant_names(out);
        }
    }
}

// ---------------------------------------------------------------- options

struct Props {
    line: usize,
    kind: Kind,
    args: Vec<Arg>,
    style_words: Vec<String>,
    kv: Vec<Opt>,
}

struct Opt {
    key: String,
    value: String,
    used: bool,
    /// Came from a `style`, so options the shape kind can't use are ignored.
    from_style: bool,
}

impl Props {
    fn get(&mut self, k: &str) -> Option<String> {
        let mut out = None;
        for e in &mut self.kv {
            if e.key == k {
                e.used = true;
                out = Some(e.value.clone());
            }
        }
        out
    }

    fn all(&mut self, k: &str) -> Vec<String> {
        let mut out = Vec::new();
        for e in &mut self.kv {
            if e.key == k {
                e.used = true;
                out.push(e.value.clone());
            }
        }
        out
    }

    fn points(&self) -> Vec<P> {
        self.args
            .iter()
            .filter_map(|a| match a {
                Arg::Point(x, y) => Some((*x, *y)),
                _ => None,
            })
            .collect()
    }
    fn sizes(&self) -> Vec<P> {
        self.args
            .iter()
            .filter_map(|a| match a {
                Arg::Size(w, h) => Some((*w, *h)),
                _ => None,
            })
            .collect()
    }
    fn nums(&self) -> Vec<f64> {
        self.args
            .iter()
            .filter_map(|a| match a {
                Arg::Num(v) => Some(*v),
                _ => None,
            })
            .collect()
    }
    fn strs(&self) -> Vec<String> {
        self.args
            .iter()
            .filter_map(|a| match a {
                Arg::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect()
    }
    fn words(&self) -> Vec<String> {
        self.args
            .iter()
            .filter_map(|a| match a {
                Arg::Word(s) => Some(s.clone()),
                _ => None,
            })
            .collect()
    }
}

fn usage(kind: Kind) -> &'static str {
    match kind {
        Kind::Board => "board NAME WxH [X,Y] [fill] [options]",
        Kind::Group => "group NAME [options]",
        Kind::Rect => "rect NAME X,Y WxH [fill] [options]",
        Kind::Ellipse => "ellipse NAME X,Y WxH [fill] [options]",
        Kind::Circle => "circle NAME CX,CY R [fill] [options]",
        Kind::Path => "path NAME \"svg path data\" [fill] [options]",
        Kind::Line => "line NAME X1,Y1 X2,Y2 [options]",
        Kind::Poly => "poly NAME X,Y X,Y X,Y ... [fill] [options]",
        Kind::Text => "text NAME X,Y [WxH] \"content\" [colour] [options]",
        Kind::Image => "image NAME X,Y WxH \"file.png\" [options]",
        Kind::Component => "component NAME WxH [X,Y] [fill] [options]",
        Kind::Use => {
            "use COMPONENT X,Y [Child=\"text\"|colour|\"image.png\"] [Child.color=C] [hide=A,B] [name=\"Layer\"] [repeat=N,DX,DY] (in a layout: no X,Y; w=fill)"
        }
    }
}

const COMMON_KEYS: &[&str] = &[
    "fill",
    "stroke",
    "cap",
    "start",
    "end",
    "dash",
    "opacity",
    "blend",
    "blur",
    "shadow",
    "inner-shadow",
    "rotate",
    "mirror",
    "mirror-y",
    "repeat",
    "style",
];

/// Options of a board or component that lays out its children.
const LAYOUT_KEYS: &[&str] = &[
    "layout",
    "gap",
    "padding",
    "align-items",
    "justify-content",
    "justify-items",
    "cols",
    "rows",
];

/// Options of a shape in a board's layout.
const CHILD_KEYS: &[&str] = &["align-self", "justify-self", "col", "row", "span"];

fn allowed_keys(kind: Kind, in_layout: bool) -> Vec<&'static str> {
    let mut keys: Vec<&str> = match kind {
        Kind::Group => vec![
            "opacity",
            "blend",
            "blur",
            "shadow",
            "inner-shadow",
            "rotate",
            "mirror",
            "mirror-y",
            "repeat",
            "style",
        ],
        Kind::Use => vec![],
        Kind::Board | Kind::Component => vec![
            "fill",
            "stroke",
            "dash",
            "opacity",
            "blend",
            "blur",
            "shadow",
            "inner-shadow",
            "style",
            "r",
            "clip",
            "w",
            "h",
        ],
        _ => COMMON_KEYS.to_vec(),
    };
    if matches!(kind, Kind::Board | Kind::Component) {
        keys.extend(LAYOUT_KEYS);
    }
    if matches!(kind, Kind::Rect | Kind::Ellipse | Kind::Image) {
        keys.extend(["w", "h"]);
    }
    if in_layout {
        keys.extend(CHILD_KEYS);
    }
    match kind {
        Kind::Rect | Kind::Image => keys.push("r"),
        Kind::Text => keys.extend([
            "size", "font", "weight", "lh", "ls", "typo", "align", "valign", "w", "color",
        ]),
        _ => {}
    }
    if kind == Kind::Image {
        keys.push("fit");
    }
    keys
}

fn flag_names(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Text => &[
            "hidden",
            "italic",
            "underline",
            "strike",
            "upper",
            "lower",
            "capitalize",
            "absolute",
        ],
        Kind::Board | Kind::Component => &["hidden", "absolute", "wrap"],
        _ => &["hidden", "absolute"],
    }
}

const BLEND_MODES: &[&str] = &[
    "normal",
    "multiply",
    "screen",
    "overlay",
    "darken",
    "lighten",
    "color-dodge",
    "color-burn",
    "hard-light",
    "soft-light",
    "difference",
    "exclusion",
    "hue",
    "saturation",
    "color",
    "luminosity",
];

fn parse_num(s: &str) -> Option<f64> {
    let v: f64 = s.trim().parse().ok()?;
    v.is_finite().then_some(v)
}

fn weight_value(s: &str) -> Option<String> {
    let w = match s.to_ascii_lowercase().as_str() {
        "thin" => 100,
        "extralight" | "extra-light" => 200,
        "light" => 300,
        "regular" | "normal" => 400,
        "medium" => 500,
        "semibold" | "semi-bold" => 600,
        "bold" => 700,
        "extrabold" | "extra-bold" => 800,
        "black" => 900,
        other => {
            let n: u32 = other.parse().ok()?;
            if !(1..=1000).contains(&n) {
                return None;
            }
            n
        }
    };
    Some(w.to_string())
}

fn font_ids(family: &str) -> (String, String) {
    let lower = family.to_ascii_lowercase();
    if lower == DEFAULT_FONT || lower == "source sans pro" {
        return (DEFAULT_FONT.into(), DEFAULT_FONT.into());
    }
    let slug: String = lower
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    (format!("gfont-{slug}"), family.to_string())
}

fn variant_id(weight: &str, italic: bool) -> String {
    match (weight, italic) {
        ("400", false) => "regular".to_string(),
        ("400", true) => "italic".to_string(),
        (w, false) => w.to_string(),
        (w, true) => format!("{w}italic"),
    }
}

/// The runs of one paragraph: `**bold**` parts get weight 700.
fn text_runs(line: &str, attrs: &Value) -> Vec<Value> {
    let parts: Vec<&str> = line.split("**").collect();
    let mut out = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        let mut leaf = attrs.clone();
        if i % 2 == 1 {
            let italic = attrs["fontStyle"] == "italic";
            leaf["fontWeight"] = json!("700");
            leaf["fontVariantId"] = json!(variant_id("700", italic));
            if let Some(m) = leaf.as_object_mut() {
                m.remove("typographyRefId");
                m.remove("typographyRefFile");
            }
        }
        leaf["text"] = json!(part);
        out.push(leaf);
    }
    if out.is_empty() {
        let mut leaf = attrs.clone();
        leaf["text"] = json!("");
        out.push(leaf);
    }
    out
}

/// Set the fill of every paragraph and run of a text's content.
fn recolor(v: &mut Value, fill: &Value) {
    if v.get("fills").is_some() {
        v["fills"] = json!([fill]);
    }
    if let Some(ch) = v.get_mut("children").and_then(|c| c.as_array_mut()) {
        for c in ch {
            recolor(c, fill);
        }
    }
}

fn hex_color(s: &str) -> Option<(String, f64)> {
    let h = s.strip_prefix('#')?;
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let full: String = match h.len() {
        3 | 4 => h.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => h.to_string(),
        _ => return None,
    };
    let alpha = if full.len() == 8 {
        u8::from_str_radix(&full[6..8], 16).ok()? as f64 / 255.0
    } else {
        1.0
    };
    Some((format!("#{}", full[..6].to_ascii_uppercase()), alpha))
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn matrix_json(m: &Matrix) -> Value {
    json!({"a": m.a, "b": m.b, "c": m.c, "d": m.d, "e": m.e, "f": m.f})
}

fn geom_json(m: &mut Map<String, Value>, x: f64, y: f64, w: f64, h: f64, rot: f64) {
    let c = (x + w / 2.0, y + h / 2.0);
    let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|p| rotate_point(p, c, rot));
    let rot = rot.rem_euclid(360.0);
    m.insert("x".into(), json!(x));
    m.insert("y".into(), json!(y));
    m.insert("width".into(), json!(w));
    m.insert("height".into(), json!(h));
    m.insert("rotation".into(), json!(rot));
    m.insert(
        "selrect".into(),
        json!({"x": x, "y": y, "width": w, "height": h, "x1": x, "y1": y, "x2": x + w, "y2": y + h}),
    );
    m.insert(
        "points".into(),
        Value::Array(
            corners
                .iter()
                .map(|p| json!({"x": p.0, "y": p.1}))
                .collect(),
        ),
    );
    m.insert("transform".into(), matrix_json(&Matrix::rotate(rot)));
    m.insert(
        "transformInverse".into(),
        matrix_json(&Matrix::rotate(-rot)),
    );
}

// ---------------------------------------------------------------- compiler

struct Compiler<'a> {
    doc: &'a Doc,
    ctx: &'a Ctx<'a>,
    errors: Vec<Diag>,
    media: Vec<BuiltMedia>,
    /// content hash -> (media id, width, height, mime)
    media_ids: HashMap<String, (String, u32, u32, &'static str)>,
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
}

/// What the library entry of a compiled component says.
#[derive(Debug, Clone)]
struct CompMeta {
    name: String,
    /// A variant's property names and values.
    variant: Option<Vec<(String, String)>>,
}

struct Color {
    hex: String,
    opacity: f64,
    /// Palette name, when the colour is a library colour used as is.
    lib: Option<String>,
}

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

/// Style options that make a style a library typography.
const TYPO_KEYS: &[&str] = &["size", "font", "weight", "lh", "ls"];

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
                let mut near: Vec<&str> = self
                    .tokens
                    .map
                    .iter()
                    .filter(|(_, (ty, _))| allowed.contains(&ty.keyword))
                    .map(|(k, _)| k.as_str())
                    .collect();
                near.sort();
                let known = if self.tokens.is_empty() {
                    "no tokens defined".to_string()
                } else if near.is_empty() {
                    format!("no {} tokens defined", allowed.join(" or "))
                } else {
                    format!("{} tokens: {}", allowed.join("/"), near.join(", "))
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

    /// The token a colour spec links to: `{name}` as is. Explains why
    /// `{name}@0.5` can't stay linked, and points at tokens a literal
    /// colour matches.
    fn color_token(&mut self, spec: &str, line: usize) -> Option<String> {
        if let Some(name) = tokens::reference(spec) {
            return Some(name.to_string());
        }
        let base = spec.split('@').next().unwrap_or(spec);
        if let Some(name) = tokens::reference(base) {
            self.note(
                line,
                format!("'{spec}' isn't linked to token {{{name}}}: Penpot applies a token colour with its own opacity (define a token with alpha, e.g. #RRGGBB80)"),
            );
        } else if base.starts_with('#')
            && let Ok(c) = self.color(spec, line)
        {
            let names = self.tokens.colors_matching(&c.hex, c.opacity);
            if let Some(first) = names.first() {
                self.note(
                    line,
                    format!(
                        "'{spec}' is the value of token {{{first}}}: write {{{first}}} to link it"
                    ),
                );
            }
        }
        None
    }

    fn color(&self, spec: &str, line: usize) -> Result<Color, Diag> {
        let (base, op) = match spec.split_once('@') {
            Some((b, o)) => {
                let o = o.trim_end_matches('%');
                let mut v = parse_num(o).ok_or_else(|| {
                    Diag::error(line, format!("bad opacity in '{spec}' (use e.g. #000@0.2)"))
                })?;
                if spec.ends_with('%') {
                    v /= 100.0;
                }
                if !(0.0..=1.0).contains(&v) {
                    return Err(Diag::error(
                        line,
                        format!("opacity in '{spec}' must be 0..1"),
                    ));
                }
                (b, v)
            }
            None => (spec, 1.0),
        };
        if let Some(name) = tokens::reference(base) {
            return match self.token(name, "fill", line)? {
                Resolved::Color(hex, a) => Ok(Color {
                    hex: hex.clone(),
                    opacity: a * op,
                    lib: None,
                }),
                _ => Err(Diag::error(line, format!("'{{{name}}}' is not a colour"))),
            };
        }
        if base.starts_with('#') {
            return match hex_color(base) {
                Some((hex, a)) => Ok(Color {
                    hex,
                    opacity: a * op,
                    lib: None,
                }),
                None => Err(Diag::error(
                    line,
                    format!("bad colour '{base}' (use #RGB, #RRGGBB or #RRGGBBAA)"),
                )),
            };
        }
        if let Some((value, _)) = self.doc.palette.get(base) {
            let inner = self.color(value, line)?;
            return Ok(Color {
                hex: inner.hex,
                opacity: inner.opacity * op,
                lib: (!spec.contains('@')).then(|| base.to_string()),
            });
        }
        match base {
            "white" => Ok(Color {
                hex: "#FFFFFF".into(),
                opacity: op,
                lib: None,
            }),
            "black" => Ok(Color {
                hex: "#000000".into(),
                opacity: op,
                lib: None,
            }),
            _ => {
                // A token name written without braces.
                let mut tokens: Vec<&str> = self
                    .tokens
                    .map
                    .iter()
                    .filter(|(k, (ty, _))| {
                        ty.keyword == "color"
                            && (k.as_str() == base || k.ends_with(&format!(".{base}")))
                    })
                    .map(|(k, _)| k.as_str())
                    .collect();
                tokens.sort();
                if let Some(t) = tokens.first() {
                    return Err(Diag::error(
                        line,
                        format!("unknown colour or word '{base}': to use the token, write {{{t}}}"),
                    ));
                }
                let mut names: Vec<&str> = self.doc.palette.keys().map(String::as_str).collect();
                names.sort();
                let known = if names.is_empty() {
                    "no palette defined".to_string()
                } else {
                    format!("palette has: {}", names.join(", "))
                };
                Err(Diag::error(
                    line,
                    format!("unknown colour or word '{base}' ({known})"),
                ))
            }
        }
    }

    fn gradient(&self, spec: &str, line: usize) -> Result<Value, Diag> {
        let radial = spec.starts_with("radial(");
        let inner = &spec[spec.find('(').unwrap() + 1..spec.len() - 1];
        let mut parts: Vec<&str> = inner
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let mut angle = 180.0;
        if !radial
            && let Some(a) = parts
                .last()
                .and_then(|s| parse_num(s.trim_end_matches("deg")))
        {
            angle = a;
            parts.pop();
        }
        if parts.len() < 2 {
            return Err(Diag::error(
                line,
                format!("gradient '{spec}' needs at least two colours, e.g. linear(#fff,#000,90)"),
            ));
        }
        let n = parts.len();
        let mut stops = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            let c = self.color(p, line)?;
            stops.push(
                json!({"color": c.hex, "opacity": c.opacity, "offset": i as f64 / (n - 1) as f64}),
            );
        }
        let g = if radial {
            json!({"type": "radial", "startX": 0.5, "startY": 0.5, "endX": 0.5, "endY": 1.0, "width": 1.0, "stops": stops})
        } else {
            // CSS angle: 0 = to top, 90 = to right, 180 = to bottom.
            let (s, c) = angle.to_radians().sin_cos();
            let (vx, vy) = (s / 2.0, -c / 2.0);
            json!({"type": "linear", "startX": 0.5 - vx, "startY": 0.5 - vy, "endX": 0.5 + vx,
                   "endY": 0.5 + vy, "width": 1.0, "stops": stops})
        };
        Ok(json!({"fillOpacity": 1, "fillColorGradient": g}))
    }

    /// `None` for `none`.
    fn fill(&self, spec: &str, line: usize) -> Result<Option<Value>, Diag> {
        if spec == "none" {
            return Ok(None);
        }
        if (spec.starts_with("linear(") || spec.starts_with("radial(")) && spec.ends_with(')') {
            return self.gradient(spec, line).map(Some);
        }
        let c = self.color(spec, line)?;
        Ok(Some(self.color_fill(&c)))
    }

    fn lib_color_id(&self, name: &str) -> String {
        make_id(&format!("{}|color|{name}", self.file_id))
    }

    /// A solid fill, linked to the library colour it came from.
    fn color_fill(&self, c: &Color) -> Value {
        let mut f = json!({"fillColor": c.hex, "fillOpacity": c.opacity});
        if let Some(l) = &c.lib {
            f["fillColorRefId"] = json!(self.lib_color_id(l));
            f["fillColorRefFile"] = json!(self.file_id);
        }
        f
    }

    /// A stroke, and the tokens its colour and width link to.
    fn stroke(
        &mut self,
        spec: &str,
        closed: bool,
        line: usize,
    ) -> Result<(Value, Option<String>, Option<String>), Diag> {
        let mut parts = spec.split('/');
        let color_spec = parts.next().unwrap_or("");
        let color = self.color(color_spec, line)?;
        let color_token = self.color_token(color_spec, line);
        let (width, width_token) = match parts.next() {
            Some(w) => self
                .num_or_token(w, "stroke-width", line)?
                .filter(|(w, _)| *w >= 0.0)
                .ok_or_else(|| {
                    Diag::error(
                        line,
                        format!("bad stroke width in '{spec}' (use colour/width, e.g. #000/2)"),
                    )
                })?,
            None => (1.0, None),
        };
        let align = match parts.next() {
            Some(a @ ("inner" | "outer" | "center")) => a,
            Some(other) => {
                return Err(Diag::error(
                    line,
                    format!("stroke alignment '{other}' must be inner, outer or center"),
                ));
            }
            None if closed => "inner",
            None => "center",
        };
        if parts.next().is_some() {
            return Err(Diag::error(
                line,
                format!("too many parts in stroke '{spec}'"),
            ));
        }
        let mut s = json!({"strokeColor": color.hex, "strokeOpacity": color.opacity, "strokeWidth": width,
                           "strokeAlignment": align, "strokeStyle": "solid"});
        if let Some(l) = &color.lib {
            s["strokeColorRefId"] = json!(self.lib_color_id(l));
            s["strokeColorRefFile"] = json!(self.file_id);
        }
        Ok((s, color_token, width_token))
    }

    fn shadow(&self, spec: &str, inner: bool, line: usize) -> Result<Value, Diag> {
        let parts: Vec<&str> = spec.split(',').map(str::trim).collect();
        let mut nums = Vec::new();
        let mut rest = Vec::new();
        for p in &parts {
            match parse_num(p) {
                Some(v) if rest.is_empty() && nums.len() < 4 => nums.push(v),
                _ => rest.push(*p),
            }
        }
        if nums.len() < 2 || rest.len() > 1 {
            return Err(Diag::error(
                line,
                format!(
                    "bad shadow '{spec}' (use X,Y,BLUR[,SPREAD][,COLOUR], e.g. 0,4,12,#000@0.2)"
                ),
            ));
        }
        let color = match rest.first() {
            Some(c) => self.color(c, line)?,
            None => Color {
                hex: "#000000".into(),
                opacity: 0.2,
                lib: None,
            },
        };
        Ok(json!({
            "style": if inner { "inner-shadow" } else { "drop-shadow" },
            "offsetX": nums[0], "offsetY": nums[1],
            "blur": nums.get(2).copied().unwrap_or(0.0),
            "spread": nums.get(3).copied().unwrap_or(0.0),
            "hidden": false,
            "color": {"color": color.hex, "opacity": color.opacity},
        }))
    }

    fn props(&mut self, n: &Node, in_layout: bool) -> Props {
        let own_keys: Vec<&str> = n.props.iter().map(|(k, _)| k.as_str()).collect();
        let mut kv: Vec<Opt> = Vec::new();
        let mut style_words = Vec::new();
        if let Some((_, names)) = n.props.iter().rev().find(|(k, _)| k == "style") {
            for name in names.split(',') {
                match self.doc.styles.get(name) {
                    Some(Style { args, props }) => {
                        for (k, v) in props {
                            if !own_keys.contains(&k.as_str())
                                && allowed_keys(n.kind, in_layout).contains(&k.as_str())
                            {
                                kv.push(Opt {
                                    key: k.clone(),
                                    value: v.clone(),
                                    used: false,
                                    from_style: true,
                                });
                            }
                        }
                        for a in args {
                            match a {
                                Arg::Word(w) => style_words.push(w.clone()),
                                _ => self.err(
                                    n.line,
                                    format!(
                                        "style '{name}' may only hold colours, flags and options"
                                    ),
                                ),
                            }
                        }
                    }
                    None => self.err(n.line, format!("unknown style '{name}'")),
                }
            }
        }
        kv.extend(n.props.iter().map(|(k, v)| Opt {
            key: k.clone(),
            value: v.clone(),
            used: false,
            from_style: false,
        }));
        Props {
            line: n.line,
            kind: n.kind,
            args: n.args.clone(),
            style_words,
            kv,
        }
    }

    /// `in_flow`: the shape is placed by its board's layout, so it has no X,Y.
    fn check_arity(&mut self, p: &Props, name: &str, in_flow: bool) -> bool {
        let (np, ns, nn, nstr) = (
            p.points().len(),
            p.sizes().len(),
            p.nums().len(),
            p.strs().len(),
        );
        let placed = matches!(
            p.kind,
            Kind::Board | Kind::Component | Kind::Rect | Kind::Ellipse | Kind::Text | Kind::Image
        );
        if in_flow && placed && np > 0 {
            self.err(
                p.line,
                format!(
                    "'{name}' is in its board's layout, which places it: remove X,Y, or add 'absolute' to place it yourself"
                ),
            );
            return false;
        }
        let pos = if in_flow { 0 } else { 1 };
        let ok = match p.kind {
            Kind::Board | Kind::Component => np <= 1 && ns <= 1 && nn == 0 && nstr == 0,
            Kind::Use => np == 1 && ns == 0 && nn == 0 && nstr == 0,
            Kind::Group => np == 0 && ns == 0 && nn == 0 && nstr == 0,
            Kind::Rect | Kind::Ellipse => np == pos && ns <= 1 && nn == 0 && nstr == 0,
            Kind::Circle => np == 1 && ns == 0 && nn == 1 && nstr == 0,
            Kind::Path => np == 0 && ns == 0 && nn == 0 && nstr == 1,
            Kind::Line => np == 2 && ns == 0 && nn == 0 && nstr == 0,
            Kind::Poly => np >= 3 && ns == 0 && nn == 0 && nstr == 0,
            Kind::Text => np == pos && ns <= 1 && nn == 0 && nstr == 1,
            Kind::Image => np == pos && ns <= 1 && nn == 0 && nstr == 1,
        };
        if !ok {
            let mut msg = format!("usage: {}", usage(p.kind));
            if nn > 0 && ns == 0 {
                let n = p.nums()[0];
                match p.kind {
                    Kind::Text => msg.push_str(&format!(
                        " (a bare number is not a size: use w={n} to wrap at that width, or {n}xH for a fixed box)"
                    )),
                    Kind::Board | Kind::Component | Kind::Rect | Kind::Ellipse | Kind::Image => msg
                        .push_str(&format!(" (a bare number is not a size: write it as {n}xH)")),
                    _ => {}
                }
            }
            self.err(p.line, msg);
        }
        ok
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
            if fit != "cover" && fit != "stretch" {
                self.err(n.line, format!("fit must be cover or stretch, not '{fit}'"));
            }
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

    /// A board's `layout=` and the options that go with it, and the tokens
    /// its gaps and padding link to.
    fn layout_opts(
        &mut self,
        p: &mut Props,
        line: usize,
        flags: &[String],
    ) -> (Option<Lay>, Vec<(&'static str, Option<String>)>) {
        let mut toks = Vec::new();
        let wrap = flags.iter().any(|f| f == "wrap");
        let mode = match p.get("layout").as_deref() {
            None => {
                let set: Vec<String> = LAYOUT_KEYS[1..]
                    .iter()
                    .filter(|k| p.get(k).is_some())
                    .map(|k| format!("{k}="))
                    .chain(wrap.then(|| "wrap".to_string()))
                    .collect();
                if !set.is_empty() {
                    self.err(
                        line,
                        format!("{} needs layout=row, column or grid", set.join(" ")),
                    );
                }
                return (None, toks);
            }
            Some("row") => Mode::Row,
            Some("column") => Mode::Column,
            Some("grid") => Mode::Grid,
            Some(other) => {
                self.err(
                    line,
                    format!("layout must be row, column or grid, not '{other}'"),
                );
                return (None, toks);
            }
        };
        let mut l = Lay::new(mode);
        l.wrap = wrap;
        if wrap && mode != Mode::Row {
            self.err(line, "'wrap' works with layout=row");
        }
        // Numbers or {tokens}: (value, token) each.
        let lengths = |this: &mut Self, spec: &str, attr: &str| -> Option<Vec<NumToken>> {
            let mut out = Vec::new();
            for part in spec.split(',') {
                match this.num_or_token(part, attr, line) {
                    Ok(Some((v, t))) if v >= 0.0 => out.push((v, t)),
                    Err(e) => {
                        this.errors.push(e);
                        return None;
                    }
                    _ => return None,
                }
            }
            Some(out)
        };
        if let Some(g) = p.get("gap") {
            match lengths(self, &g, "row-gap").as_deref() {
                Some([(v, t)]) => {
                    (l.row_gap, l.col_gap) = (*v, *v);
                    toks.push(("row-gap", t.clone()));
                    toks.push(("column-gap", t.clone()));
                }
                Some([(r, rt), (c, ct)]) => {
                    (l.row_gap, l.col_gap) = (*r, *c);
                    toks.push(("row-gap", rt.clone()));
                    toks.push(("column-gap", ct.clone()));
                }
                _ => self.err(
                    line,
                    format!("gap must be N or ROW,COLUMN (numbers or tokens), not '{g}'"),
                ),
            }
        }
        if let Some(pad) = p.get("padding") {
            // CSS order; each value goes to these sides (top, right, bottom, left).
            let sides: &[&[usize]] = match pad.split(',').count() {
                1 => &[&[0, 1, 2, 3]],
                2 => &[&[0, 2], &[1, 3]],
                3 => &[&[0], &[1, 3], &[2]],
                _ => &[&[0], &[1], &[2], &[3]],
            };
            match lengths(self, &pad, "p1") {
                Some(vals) if vals.len() <= 4 => {
                    for ((v, t), sides) in vals.into_iter().zip(sides) {
                        for &side in *sides {
                            l.pad[side] = v;
                            toks.push((["p1", "p2", "p3", "p4"][side], t.clone()));
                        }
                    }
                }
                _ => self.err(
                    line,
                    format!("padding must be 1 to 4 numbers or tokens (top, right, bottom, left as in CSS), not '{pad}'"),
                ),
            }
        }
        if let Some(a) = p.get("align-items") {
            match Align::parse(&a) {
                Some(v) => l.align_items = v,
                None => self.err(
                    line,
                    format!("align-items must be start, center or end, not '{a}' (to stretch a shape, give it w=fill or h=fill)"),
                ),
            }
        }
        if let Some(j) = p.get("justify-content") {
            match Justify::parse(&j) {
                _ if mode == Mode::Grid => self.err(
                    line,
                    "justify-content is for layout=row or column; a grid's columns share its width (use fr columns, or justify-items to place shapes in their cells)",
                ),
                Some(v) => l.justify_content = v,
                None => self.err(
                    line,
                    format!("justify-content must be start, center, end, space-between, space-around or space-evenly, not '{j}'"),
                ),
            }
        }
        if let Some(j) = p.get("justify-items") {
            match Align::parse(&j) {
                _ if mode != Mode::Grid => self.err(
                    line,
                    "justify-items is for layout=grid (in a row or column, use justify-content)",
                ),
                Some(v) => l.justify_items = v,
                None => self.err(
                    line,
                    format!("justify-items must be start, center or end, not '{j}'"),
                ),
            }
        }
        for key in ["cols", "rows"] {
            let Some(spec) = p.get(key) else { continue };
            if mode != Mode::Grid {
                self.err(line, format!("{key}= is for layout=grid"));
                continue;
            }
            let list = match spec.trim().parse::<usize>() {
                Ok(n) if n >= 1 && !spec.contains(',') => Some(vec![Track::Flex(1.0); n]),
                _ => spec
                    .split(',')
                    .map(|t| Track::parse(t.trim().trim_end_matches("px")))
                    .collect(),
            };
            match list {
                Some(list) if key == "cols" => l.cols = list,
                Some(list) => l.rows = list,
                None => self.err(
                    line,
                    format!("{key} must be a count (e.g. {key}=3) or a list of sizes like 1fr,2fr,240,auto,25%, not '{spec}'"),
                ),
            }
        }
        (Some(l), toks)
    }

    /// The `w=` or `h=` of a shape: (sizing, size, token). `base` is the
    /// size from WxH. Reports what is missing or wrong.
    fn sizing(
        &mut self,
        p: &mut Props,
        n: &Node,
        key: &str,
        base: Option<f64>,
        in_flow: bool,
        has_lay: bool,
    ) -> Option<(Sizing, f64, Option<String>)> {
        let kind = n.kind.keyword();
        let attr = if key == "w" { "width" } else { "height" };
        match p.get(key).as_deref() {
            None => match base {
                Some(b) => Some((Sizing::Fix, b, None)),
                None => {
                    self.err(
                        n.line,
                        format!("{kind} '{}' needs a size: WxH, or w= and h=", n.name),
                    );
                    None
                }
            },
            Some("fill") if in_flow => Some((Sizing::Fill, base.unwrap_or(0.0), None)),
            Some("fill") => {
                self.err(
                    n.line,
                    format!("{key}=fill only works for a shape in a board with layout= (and not 'absolute')"),
                );
                None
            }
            Some("hug") if has_lay => Some((Sizing::Hug, 0.0, None)),
            Some("hug") => {
                self.err(
                    n.line,
                    format!("{key}=hug sizes a board to the shapes its layout places: give this {kind} layout=, or a size"),
                );
                None
            }
            Some(v) => match self.num_or_token(v, attr, n.line) {
                Ok(Some((v, t))) if v >= 0.0 => Some((Sizing::Fix, v, t)),
                Err(e) => {
                    self.errors.push(e);
                    None
                }
                _ => {
                    self.err(
                        n.line,
                        format!("{key} must be a number, a token, fill or hug, not '{v}'"),
                    );
                    None
                }
            },
        }
    }

    /// How a shape sits in its board's layout: 'absolute' and the options
    /// align-self= justify-self= col= row= span=.
    fn child_opts(
        &mut self,
        p: &mut Props,
        line: usize,
        parent: Option<Mode>,
        absolute: bool,
    ) -> Flow {
        let mut f = Flow {
            absolute,
            ..Flow::default()
        };
        if absolute && parent.is_none() {
            self.err(
                line,
                "'absolute' is for a shape in a board with layout= (shapes elsewhere are always placed with X,Y)",
            );
        }
        let opts: Vec<(&str, String)> = CHILD_KEYS
            .iter()
            .filter_map(|k| p.get(k).map(|v| (*k, v)))
            .collect();
        for (k, v) in opts {
            self.child_opt(&mut f, k, &v, line, parent);
        }
        f
    }

    fn child_opt(&mut self, f: &mut Flow, key: &str, v: &str, line: usize, parent: Option<Mode>) {
        let Some(mode) = parent else {
            self.err(
                line,
                format!("{key}= is for a shape in a board with layout="),
            );
            return;
        };
        let grid_only = matches!(key, "justify-self" | "col" | "row" | "span");
        if grid_only && mode != Mode::Grid {
            self.err(
                line,
                format!("{key}= is for a shape in a board with layout=grid"),
            );
            return;
        }
        let count = |s: &str| s.trim().parse::<usize>().ok().filter(|n| *n >= 1);
        match key {
            "align-self" | "justify-self" => match Align::parse(v) {
                Some(a) if key == "align-self" => f.align_self = Some(a),
                Some(a) => f.justify_self = Some(a),
                None => self.err(
                    line,
                    format!("{key} must be start, center or end, not '{v}'"),
                ),
            },
            "col" | "row" => match count(v) {
                Some(n) if key == "col" => f.col = Some(n),
                Some(n) => f.row = Some(n),
                None => self.err(
                    line,
                    format!(
                        "{key} must be a number from 1 (the first {}), not '{v}'",
                        if key == "col" { "column" } else { "row" }
                    ),
                ),
            },
            _ => {
                let (c, r) = v.split_once('x').unwrap_or((v, "1"));
                match (count(c), count(r)) {
                    (Some(c), Some(r)) => f.span = (c, r),
                    _ => self.err(
                        line,
                        format!("span must be COLUMNS or COLUMNSxROWS (e.g. span=2 or span=2x2), not '{v}'"),
                    ),
                }
            }
        }
    }

    /// col= and span= must fit in the grid's columns.
    fn check_cells(&mut self, board: &Item, l: &Lay) {
        let ncols = l.cols.len().max(1);
        for c in board.children() {
            let span = c.flow.span.0.max(1);
            let last = c.flow.col.unwrap_or(1) + span - 1;
            if last > ncols {
                let what = match c.flow.col {
                    Some(col) if span > 1 => format!("col={col} span={span} ends in column {last}"),
                    Some(col) => format!("col={col}"),
                    None => format!("span={span}"),
                };
                self.err(
                    c.line,
                    format!(
                        "{what}, but grid '{}' has {ncols} column{} (cols=)",
                        board.name,
                        if ncols == 1 { "" } else { "s" }
                    ),
                );
            }
        }
    }

    /// Warn about `fill` shapes their layout gave no space: in a board
    /// that hugs its content, a shape that fills counts as nothing.
    fn check_fills(&mut self, it: &Item) {
        for (sizing, size, key, attr) in [
            (it.flow.w, it.w, "w", "width"),
            (it.flow.h, it.h, "h", "height"),
        ] {
            if sizing == Sizing::Fill && size < 1.0 {
                let mut d = Diag::error(
                    it.line,
                    format!(
                        "'{}' has {key}=fill, but its layout leaves it no space (a board that hugs its {attr} has none to give): give the board a {attr}, or '{}' a size",
                        it.name, it.name
                    ),
                );
                d.level = crate::diag::Level::Warning;
                if !self
                    .notes
                    .iter()
                    .any(|n| n.line == d.line && n.msg == d.msg)
                {
                    self.notes.push(d);
                }
            }
        }
        for c in it.children() {
            self.check_fills(c);
        }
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

    // ------------------------------------------------------------ components

    /// A component whose variant lines have errors (reported once, on them).
    fn broken_set(&self, name: &str) -> bool {
        self.comp_nodes
            .get(name)
            .is_some_and(|n| !n.variants.is_empty())
            && !self.sets.contains_key(name)
    }

    /// The key a compiled component is known by: its name, and for a
    /// variant its property values.
    fn comp_key(&self, name: &str, variant: Option<usize>) -> String {
        match (variant, self.sets.get(name)) {
            (Some(i), Some(set)) => format!("{name}|{}", set.values[i].join("|")),
            _ => name.to_string(),
        }
    }

    /// The main of component `name` (for a component with variants, of
    /// variant `variant`, by default the first), compiled at the origin
    /// (cached).
    fn component(&mut self, name: &str, variant: Option<usize>, line: usize) -> Option<Item> {
        if self.broken_set(name) {
            return None;
        }
        let variant = self.sets.contains_key(name).then(|| variant.unwrap_or(0));
        let key = self.comp_key(name, variant);
        if let Some(c) = self.comp_cache.get(&key) {
            return c.clone();
        }
        if self.comp_stack.iter().any(|c| c == name) {
            self.err(
                line,
                format!(
                    "component '{name}' contains a copy of itself ({} -> {name})",
                    self.comp_stack.join(" -> ")
                ),
            );
            return None;
        }
        let Some(node) = self.comp_nodes.get(name).copied() else {
            let mut names: Vec<&str> = self.comp_nodes.keys().map(String::as_str).collect();
            names.sort();
            let known = if names.is_empty() {
                "no components defined".to_string()
            } else {
                format!("components: {}", names.join(", "))
            };
            self.err(line, format!("unknown component '{name}' ({known})"));
            return None;
        };
        let mut tmp = match variant {
            Some(i) => {
                let (n, errs) = variant::apply(node, i, &self.sets[name]);
                self.errors.extend(errs);
                n
            }
            None => node.clone(),
        };
        tmp.args.retain(|a| !matches!(a, Arg::Point(..)));
        self.comp_stack.push(name.to_string());
        self.in_component += 1;
        let items = self.node(&tmp, (0.0, 0.0), (0.0, 0.0), false, None);
        self.in_component -= 1;
        self.comp_stack.pop();
        let main = items.into_iter().next().map(|mut it| {
            it.name = component_names(name).2;
            it.mark_src(&key, &mut Vec::new());
            it.link.comp = Some(key.clone());
            it.link.root = true;
            it.link.main = true;
            it
        });
        let props = variant.map(|i| {
            let set = &self.sets[name];
            set.props
                .iter()
                .cloned()
                .zip(set.values[i].iter().cloned())
                .collect()
        });
        self.comp_meta.insert(
            key.clone(),
            CompMeta {
                name: name.to_string(),
                variant: props,
            },
        );
        self.comp_cache.insert(key, main.clone());
        main
    }

    /// A top-level `component` line: its main, placed on the page. The
    /// mains of a component's variants go in a board that holds them in a
    /// row, as in Penpot.
    fn place_component(&mut self, n: &Node) -> Vec<Item> {
        let at = n.args.iter().find_map(|a| match a {
            Arg::Point(x, y) => Some((*x, *y)),
            _ => None,
        });
        let mut it = match self.sets.get(&n.name).map(|s| s.values.len()) {
            None => match self.component(&n.name, None, n.line) {
                Some(it) => it,
                None => return vec![],
            },
            Some(count) => {
                let mains: Vec<Item> = (0..count)
                    .filter_map(|i| self.component(&n.name, Some(i), n.line))
                    .collect();
                if mains.len() != count {
                    return vec![];
                }
                let mut c = Item::new(
                    n,
                    Body::Board {
                        clip: true,
                        children: mains,
                    },
                );
                c.name = component_names(&n.name).2;
                let mut lay = Lay::new(Mode::Row);
                lay.col_gap = 20.0;
                lay.pad = [30.0; 4];
                c.lay = Some(Box::new(lay));
                (c.flow.w, c.flow.h) = (Sizing::Hug, Sizing::Hug);
                c.radii = [20.0; 4];
                c.strokes = vec![
                    json!({"strokeColor": "#bb97d8", "strokeOpacity": 1, "strokeWidth": 2,
                                        "strokeAlignment": "inner", "strokeStyle": "solid"}),
                ];
                c.variant_container = true;
                flow::refresh(&mut c, self);
                c
            }
        };
        let (x, y) = at.unwrap_or((self.next_board_x, 0.0));
        self.next_board_x = self.next_board_x.max(x + it.w + BOARD_GAP);
        it.translate(x - it.x, y - it.y);
        vec![it]
    }

    fn use_node(&mut self, n: &Node, origin: P, parent: Option<Mode>) -> Vec<Item> {
        let line = n.line;
        let (mut point, mut absolute, mut hidden, mut bad) = (None, false, false, false);
        for a in &n.args {
            match a {
                Arg::Point(x, y) if point.is_none() => point = Some((*x, *y)),
                Arg::Word(w) if w == "absolute" => absolute = true,
                Arg::Word(w) if w == "hidden" => hidden = true,
                _ => bad = true,
            }
        }
        if bad {
            self.err(line, format!("usage: {}", usage(Kind::Use)));
            return vec![];
        }
        let in_flow = parent.is_some() && !absolute;
        let at = match (point, in_flow) {
            (Some((x, y)), false) => (origin.0 + x, origin.1 + y),
            (None, true) => origin,
            (Some(_), true) => {
                self.err(
                    line,
                    format!(
                        "this copy of '{}' is in its board's layout, which places it: remove X,Y, or add 'absolute' to place it yourself",
                        n.name
                    ),
                );
                return vec![];
            }
            (None, false) => {
                self.err(line, format!("usage: {}", usage(Kind::Use)));
                return vec![];
            }
        };
        if self.broken_set(&n.name) {
            return vec![];
        }
        // A component with variants: its properties pick one.
        let set = self.sets.get(&n.name).cloned();
        let is_prop = |k: &str| set.as_ref().is_some_and(|s| s.props.iter().any(|p| p == k));
        let variant = match &set {
            Some(s) => {
                let given: Vec<(String, String)> = n
                    .props
                    .iter()
                    .filter(|(k, _)| is_prop(k))
                    .cloned()
                    .collect();
                match s.choose(&given) {
                    Ok(i) => Some(i),
                    Err(e) => {
                        self.err(line, format!("component '{}': {e}", n.name));
                        return vec![];
                    }
                }
            }
            None => None,
        };
        let Some(mut it) = self.component(&n.name, variant, line) else {
            return vec![];
        };
        let key = self.comp_key(&n.name, variant);
        it.relink(&key, &mut Vec::new());
        it.link.comp = Some(key);
        it.link.root = self.in_component == 0;
        if hidden {
            it.hidden = true;
            it.link.touch("visibility-group");
        }
        it.translate(at.0 - it.x, at.1 - it.y);
        let mut flow = Flow {
            w: it.flow.w,
            h: it.flow.h,
            absolute,
            ..Flow::default()
        };
        if absolute && parent.is_none() {
            self.err(
                line,
                "'absolute' is for a shape in a board with layout= (shapes elsewhere are always placed with X,Y)",
            );
        }
        let mut repeat = None;
        for (k, v) in &n.props {
            match k.as_str() {
                "name" => it.name = v.clone(),
                "repeat" => repeat = Some(v.clone()),
                "w" | "h" => {
                    let has_lay = it.lay.is_some();
                    let (size, sizing) = if k == "w" {
                        (&mut it.w, &mut flow.w)
                    } else {
                        (&mut it.h, &mut flow.h)
                    };
                    match v.as_str() {
                        "fill" if in_flow => *sizing = Sizing::Fill,
                        "hug" if has_lay => *sizing = Sizing::Hug,
                        "fill" | "hug" => self.err(
                            line,
                            if v == "fill" {
                                format!("{k}=fill only works for a copy in a board with layout= (and not 'absolute')")
                            } else {
                                format!("{k}=hug needs a component with layout=")
                            },
                        ),
                        _ => {
                            let attr = if k == "w" { "width" } else { "height" };
                            match self.num_or_token(v, attr, line) {
                                Ok(Some((val, t))) if val >= 0.0 => {
                                    *size = val;
                                    *sizing = Sizing::Fix;
                                    if let Some(t) = t {
                                        it.tokens.insert(attr.into(), t);
                                    }
                                }
                                Err(e) => self.errors.push(e),
                                _ => self.err(
                                    line,
                                    format!("{k} must be a number, a token, fill or hug, not '{v}'"),
                                ),
                            }
                        }
                    }
                }
                key if CHILD_KEYS.contains(&key) => {
                    self.child_opt(&mut flow, key, v, line, parent);
                }
                key if is_prop(key) => {}
                "hide" => {
                    for target in v.split(',').map(str::trim) {
                        match it.find_mut(target) {
                            Some(c) => {
                                c.hidden = true;
                                c.link.touch("visibility-group");
                            }
                            None => self.no_child(&it, &n.name, target, line),
                        }
                    }
                }
                _ => self.override_child(&mut it, &n.name, k, v, line),
            }
        }
        // How the copy sits in its layout is its own, not its component's.
        for (changed, group) in [
            (flow.w != it.flow.w, "layout-item-h-sizing"),
            (flow.h != it.flow.h, "layout-item-v-sizing"),
            (flow.absolute, "layout-item-absolute"),
            (flow.align_self.is_some(), "layout-item-align-self"),
        ] {
            if changed {
                it.link.touch(group);
            }
        }
        it.flow = flow;
        // Overrides and hidden shapes change what layouts inside the copy
        // place; a copy in a layout is laid out with it.
        if parent.is_none() {
            flow::refresh(&mut it, self);
        }
        let mut items = vec![it];
        if let Some(r) = repeat {
            self.repeat(&mut items, &r, line, in_flow);
        }
        items
    }

    fn no_child(&mut self, it: &Item, comp: &str, target: &str, line: usize) {
        let mut names = Vec::new();
        it.descendant_names(&mut names);
        names.dedup();
        let props = match self.sets.get(comp) {
            Some(set) => format!("; its variants' properties: {}", set.props.join(", ")),
            None => String::new(),
        };
        self.err(
            line,
            format!(
                "component '{comp}' has no shape named '{target}' (it has: {}{props})",
                names.join(", ")
            ),
        );
    }

    fn override_child(&mut self, it: &mut Item, comp: &str, key: &str, value: &str, line: usize) {
        let (target, attr) = key.split_once('.').unwrap_or((key, ""));
        if it.find_mut(target).is_none() {
            self.no_child(it, comp, target, line);
            return;
        }
        let c = it.find_mut(target).unwrap();
        let is_text = matches!(c.body, Body::Text { .. });
        let is_image = c.fills.iter().any(|f| f.get("fillImage").is_some());
        match attr {
            "" if is_text => self.set_text(c, value),
            "color" if is_text => match self.color(value, line) {
                Ok(col) => {
                    let fill = self.color_fill(&col);
                    if let Body::Text { content, .. } = &mut c.body {
                        recolor(content, &fill);
                    }
                    match self.color_token(value, line) {
                        Some(t) => c.tokens.insert("fill".into(), t),
                        None => c.tokens.remove("fill"),
                    };
                    c.link.touch("content-group");
                }
                Err(e) => self.errors.push(e),
            },
            "" if is_image => {
                let keep = c.fills.iter().find_map(|f| f["fillImage"]["keepAspectRatio"].as_bool());
                match self.image_fill(value, keep.unwrap_or(true), line) {
                    Ok(f) => {
                        c.fills = vec![f];
                        c.link.touch("fill-group");
                    }
                    Err(e) => self.errors.push(e),
                }
            }
            "" | "fill" if !is_text => match self.fill(value, line) {
                Ok(f) => {
                    c.fills = f.into_iter().collect();
                    match self.color_token(value, line) {
                        Some(t) => c.tokens.insert("fill".into(), t),
                        None => c.tokens.remove("fill"),
                    };
                    c.link.touch("fill-group");
                }
                Err(e) => self.errors.push(e),
            },
            _ => self.err(
                line,
                format!(
                    "'{key}=' can't be changed: use {target}=\"text\" for a text, {target}.color=C for its colour, {target}=colour or {target}=\"image.png\" for a shape"
                ),
            ),
        }
    }

    fn set_text(&mut self, c: &mut Item, value: &str) {
        let Body::Text { content, grow } = &mut c.body else {
            return;
        };
        let para = content["children"][0]["children"][0].clone();
        let mut attrs = para.clone();
        if let Some(m) = attrs.as_object_mut() {
            for k in ["type", "key", "children"] {
                m.remove(k);
            }
        }
        let paragraphs: Vec<Value> = value
            .split('\n')
            .enumerate()
            .map(|(i, t)| {
                let mut p = para.clone();
                p["children"] = Value::Array(text_runs(t, &attrs));
                p["key"] = json!(format!("p{i}"));
                p
            })
            .collect();
        content["children"][0]["children"] = Value::Array(paragraphs);
        let (grow, content) = (*grow, content.clone());
        c.link.touch("content-group");
        if grow != "fixed"
            && let Some((w, h)) = self.measure_text(c.x, c.y, c.w, c.h, grow, &content)
        {
            if (w - c.w).abs() > 0.01 || (h - c.h).abs() > 0.01 {
                c.link.touch("geometry-group");
            }
            (c.w, c.h) = (w, h);
        }
    }

    /// Size of a text box after layout (auto-width and auto-height grow).
    #[allow(clippy::too_many_arguments)]
    fn measure_text(
        &self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        grow: &str,
        content: &Value,
    ) -> Option<(f64, f64)> {
        let probe_w = if grow == "auto-width" { 1.0e6 } else { w };
        let probe = json!({"id": "probe", "type": "text", "x": x, "y": y, "width": probe_w, "height": h,
                           "growType": grow, "content": content});
        let shape = Shape::from_json(probe).ok()?;
        let m = layout::measure(&shape, self.ctx.res);
        Some(match grow {
            "auto-width" => (round2(m.width.ceil()), round2(m.height)),
            "auto-height" => (w, round2(m.height)),
            _ => (w, h),
        })
    }

    // ------------------------------------------------------------ library

    /// Library typographies from text styles (styles with font options).
    fn build_typographies(&mut self) -> Vec<Value> {
        let mut names: Vec<&String> = self.doc.styles.keys().collect();
        names.sort();
        let mut out = Vec::new();
        for name in names {
            let st = &self.doc.styles[name];
            let get = |k: &str| {
                st.props
                    .iter()
                    .rev()
                    .find(|(key, _)| key == k)
                    .map(|(_, v)| v.clone())
            };
            if !TYPO_KEYS.iter().any(|k| get(k).is_some()) {
                continue;
            }
            // Styles using design tokens get their type from the tokens.
            if get("typo").is_some()
                || TYPO_KEYS
                    .iter()
                    .any(|k| get(k).is_some_and(|v| v.starts_with('{')))
            {
                continue;
            }
            let words: Vec<&str> = st
                .args
                .iter()
                .filter_map(|a| match a {
                    Arg::Word(w) => Some(w.as_str()),
                    _ => None,
                })
                .collect();
            let italic = words.contains(&"italic");
            let weight = get("weight")
                .and_then(|w| weight_value(&w))
                .unwrap_or_else(|| "400".into());
            let (font_id, family) = font_ids(&get("font").unwrap_or_else(|| DEFAULT_FONT.into()));
            let transform = if words.contains(&"upper") {
                "uppercase"
            } else if words.contains(&"lower") {
                "lowercase"
            } else if words.contains(&"capitalize") {
                "capitalize"
            } else {
                "none"
            };
            let id = make_id(&format!("{}|typography|{name}", self.file_id));
            let (path, short, _) = component_names(name);
            out.push(json!({
                "id": id, "name": short, "path": path,
                "fontId": font_id, "fontFamily": family,
                "fontVariantId": variant_id(&weight, italic),
                "fontSize": get("size").unwrap_or_else(|| "14".into()),
                "fontWeight": weight,
                "fontStyle": if italic { "italic" } else { "normal" },
                "lineHeight": get("lh").unwrap_or_else(|| "1.2".into()),
                "letterSpacing": get("ls").unwrap_or_else(|| "0".into()),
                "textTransform": transform,
            }));
            self.typos.insert(name.clone(), id);
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        n: &Node,
        p: &mut Props,
        (x, y): P,
        size: Option<P>,
        content: &str,
        colors: &[String],
        flags: &[String],
        in_flow: bool,
    ) -> Option<Item> {
        let line = n.line;
        let mut toks: BTreeMap<String, String> = BTreeMap::new();
        let typo = match p.get("typo") {
            Some(spec) => {
                let Some(name) = tokens::reference(&spec) else {
                    self.err(line, format!("typo= takes a typography token, e.g. typo={{typography.h2}}, not '{spec}'"));
                    return None;
                };
                match self.token(name, "typography", line) {
                    Ok(Resolved::Typo(t)) => {
                        let t = t.clone();
                        toks.insert("typography".into(), name.to_string());
                        t
                    }
                    Ok(_) => tokens::Typo::default(),
                    Err(e) => {
                        self.errors.push(e);
                        return None;
                    }
                }
            }
            None => tokens::Typo::default(),
        };
        // A text option's value: its own, or a {token} (also recorded).
        let mut text_token =
            |this: &mut Self, spec: &str, attr: &str| -> Result<Option<Resolved>, ()> {
                let Some(name) = tokens::reference(spec) else {
                    return Ok(None);
                };
                match this.token(name, attr, line) {
                    Ok(v) => {
                        let v = v.clone();
                        toks.insert(attr.into(), name.to_string());
                        Ok(Some(v))
                    }
                    Err(e) => {
                        this.errors.push(e);
                        Err(())
                    }
                }
            };
        let font_size = match p.get("size") {
            Some(s) => match text_token(self, &s, "font-size") {
                Ok(Some(Resolved::Num(v))) if v > 0.0 => v,
                Err(()) => return None,
                _ => match parse_num(&s).filter(|v| *v > 0.0) {
                    Some(v) => v,
                    None => {
                        self.err(line, format!("size must be a positive number, not '{s}'"));
                        return None;
                    }
                },
            },
            None => typo.size.unwrap_or(14.0),
        };
        let family = match p.get("font") {
            Some(f) => match text_token(self, &f, "font-family") {
                Ok(Some(Resolved::Text(v))) => v,
                Err(()) => return None,
                _ => f,
            },
            None => typo.font.clone().unwrap_or_else(|| DEFAULT_FONT.into()),
        };
        if p.get("font").is_some() || typo.font.is_some() {
            self.font_set.insert(line, family.clone());
        } else {
            let styles = n
                .props
                .iter()
                .rev()
                .find(|(k, _)| k == "style")
                .map(|(_, v)| v.clone());
            self.font_default.insert(line, styles);
        }
        let weight = match p.get("weight") {
            Some(w) => match text_token(self, &w, "font-weight") {
                Ok(Some(Resolved::Text(v))) => v,
                Err(()) => return None,
                _ => match weight_value(&w) {
                    Some(v) => v,
                    None => {
                        self.err(
                            line,
                            format!("weight must be 100..900 or a name like bold, not '{w}'"),
                        );
                        return None;
                    }
                },
            },
            None => typo.weight.clone().unwrap_or_else(|| "400".into()),
        };
        let italic = flags.iter().any(|f| f == "italic");
        let mut num_opt =
            |this: &mut Self, p: &mut Props, k: &str, attr: &str, default: f64| -> f64 {
                match p.get(k) {
                    Some(s) => match text_token(this, &s, attr) {
                        Ok(Some(Resolved::Num(v))) => v,
                        Err(()) => default,
                        _ => parse_num(&s).unwrap_or_else(|| {
                            this.err(line, format!("{k} must be a number, not '{s}'"));
                            default
                        }),
                    },
                    None => default,
                }
            };
        let lh = num_opt(self, p, "lh", "line-height", typo.lh.unwrap_or(1.2));
        let ls = num_opt(self, p, "ls", "letter-spacing", typo.ls.unwrap_or(0.0));
        // Changing part of a typography unlinks it in Penpot; the parts that
        // stay as they are keep their own tokens.
        if toks.contains_key("typography") {
            let differs = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() > 1e-9);
            let overridden: Vec<&str> = [
                ("font-size", differs(typo.size, font_size)),
                (
                    "font-family",
                    typo.font.as_ref().is_some_and(|f| *f != family),
                ),
                (
                    "font-weight",
                    typo.weight.as_ref().is_some_and(|w| *w != weight),
                ),
                ("line-height", differs(typo.lh, lh)),
                ("letter-spacing", differs(typo.ls, ls)),
            ]
            .into_iter()
            .filter(|(_, o)| *o)
            .map(|(a, _)| a)
            .collect();
            if !overridden.is_empty() {
                toks.remove("typography");
                for (attr, t) in &typo.refs {
                    if !overridden.contains(&attr.as_str()) {
                        toks.entry(attr.clone()).or_insert_with(|| t.clone());
                    }
                }
            }
        }
        let align = p.get("align").unwrap_or_else(|| "left".into());
        if !["left", "center", "right", "justify"].contains(&align.as_str()) {
            self.err(
                line,
                format!("align must be left, center, right or justify, not '{align}'"),
            );
        }
        let valign = p.get("valign");
        if let Some(v) = &valign
            && !["top", "center", "bottom"].contains(&v.as_str())
        {
            self.err(
                line,
                format!("valign must be top, center or bottom, not '{v}'"),
            );
        }
        let transform = if flags.iter().any(|f| f == "upper") {
            "uppercase"
        } else if flags.iter().any(|f| f == "lower") {
            "lowercase"
        } else if flags.iter().any(|f| f == "capitalize") {
            "capitalize"
        } else {
            match typo.case.as_deref() {
                Some("uppercase") => "uppercase",
                Some("lowercase") => "lowercase",
                Some("capitalize") => "capitalize",
                _ => "none",
            }
        };
        let decoration = if flags.iter().any(|f| f == "underline") {
            "underline"
        } else if flags.iter().any(|f| f == "strike") {
            "line-through"
        } else {
            match typo.decoration.as_deref() {
                Some("underline") => "underline",
                Some("strike-through") => "line-through",
                _ => "none",
            }
        };
        let color = match colors.last() {
            Some(c) => match self.color(c, line) {
                Ok(col) => {
                    if let Some(t) = self.color_token(c, line) {
                        toks.insert("fill".into(), t);
                    }
                    col
                }
                Err(e) => {
                    self.errors.push(e);
                    return None;
                }
            },
            None => Color {
                hex: "#000000".into(),
                opacity: 1.0,
                lib: None,
            },
        };

        let (font_id, font_family) = font_ids(&family);
        let variant = variant_id(&weight, italic);
        let mut attrs = json!({
            "fontId": font_id, "fontFamily": font_family, "fontVariantId": variant,
            "fontSize": crate::geom::fmt_num(font_size), "fontWeight": weight,
            "fontStyle": if italic { "italic" } else { "normal" },
            "lineHeight": crate::geom::fmt_num(lh), "letterSpacing": crate::geom::fmt_num(ls),
            "textTransform": transform, "textDecoration": decoration, "textDirection": "ltr",
            "textAlign": align,
            "fills": [self.color_fill(&color)],
        });
        // Linked to a library typography when a text style sets the font
        // and the line doesn't change it.
        let lib_typo = n
            .props
            .iter()
            .rev()
            .find(|(k, _)| k == "style")
            .and_then(|(_, names)| names.split(',').find_map(|s| self.typos.get(s).cloned()));
        let own_font = n.props.iter().any(|(k, _)| TYPO_KEYS.contains(&k.as_str()))
            || toks.keys().any(|k| k != "fill");
        if let Some(id) = lib_typo.filter(|_| !own_font) {
            attrs["typographyRefId"] = json!(id);
            attrs["typographyRefFile"] = json!(self.file_id);
        }
        let paragraphs: Vec<Value> = content
            .split('\n')
            .enumerate()
            .map(|(i, text)| {
                let mut para = attrs.clone();
                para["type"] = json!("paragraph");
                para["key"] = json!(format!("p{i}"));
                para["children"] = Value::Array(text_runs(text, &attrs));
                para
            })
            .collect();
        let mut root = json!({"type": "root", "children": [{"type": "paragraph-set", "children": paragraphs}]});
        if let Some(v) = &valign {
            root["verticalAlign"] = json!(v);
        }

        let fixed_w = p.get("w");
        let (grow, w, h) = match (size, fixed_w.clone()) {
            (Some(_), Some(_)) => {
                self.err(
                    line,
                    "give either WxH (fixed box) or w= (auto height), not both",
                );
                return None;
            }
            (Some((w, h)), None) => ("fixed", w, h),
            (None, Some(w)) if w == "hug" => ("auto-width", 1.0e6, 0.0),
            (None, Some(w)) if w == "fill" => {
                if !in_flow {
                    self.err(
                        line,
                        "w=fill only works for a shape in a board with layout= (and not 'absolute')",
                    );
                    return None;
                }
                // As wide as it is unwrapped, until the layout says otherwise.
                let (mw, _) = self.measure_text(x, y, 1.0e6, 0.0, "auto-width", &root)?;
                ("auto-height", mw.max(1.0), 0.0)
            }
            (None, Some(w)) => match parse_num(&w).filter(|v| *v > 0.0) {
                Some(w) => ("auto-height", w, 0.0),
                None => {
                    self.err(
                        line,
                        format!("w must be a positive number, fill or hug, not '{w}'"),
                    );
                    return None;
                }
            },
            (None, None) => ("auto-width", 1.0e6, 0.0),
        };
        let (w, h) = self.measure_text(x, y, w, h, grow, &root)?;
        let mut it = Item::new(
            n,
            Body::Text {
                content: root,
                grow,
            },
        );
        (it.x, it.y, it.w, it.h) = (x, y, w, h);
        it.tokens = toks;
        (it.flow.w, it.flow.h) = match grow {
            "auto-width" => (Sizing::Hug, Sizing::Hug),
            "auto-height" if fixed_w.as_deref() == Some("fill") => (Sizing::Fill, Sizing::Hug),
            "auto-height" => (Sizing::Fix, Sizing::Hug),
            _ => (Sizing::Fix, Sizing::Fix),
        };
        Some(it)
    }

    fn image_fill(&mut self, src: &str, keep_ratio: bool, line: usize) -> Result<Value, Diag> {
        let path = self.ctx.base_dir.join(src);
        let bytes = std::fs::read(&path).map_err(|e| {
            Diag::error(line, format!("cannot read image '{}': {e}", path.display()))
        })?;
        let hash = hex(&Blake2b::<U32>::digest(&bytes));
        let (id, w, h, mime) = match self.media_ids.get(&hash) {
            Some(m) => m.clone(),
            None => {
                let reader = image::ImageReader::new(Cursor::new(&bytes))
                    .with_guessed_format()
                    .map_err(|e| Diag::error(line, format!("cannot read image '{src}': {e}")))?;
                let (mime, ext) = match reader.format() {
                    Some(image::ImageFormat::Png) => ("image/png", "png"),
                    Some(image::ImageFormat::Jpeg) => ("image/jpeg", "jpg"),
                    Some(image::ImageFormat::WebP) => ("image/webp", "webp"),
                    _ => {
                        return Err(Diag::error(
                            line,
                            format!("'{src}' is not a PNG, JPEG or WebP image"),
                        ));
                    }
                };
                let (w, h) = reader
                    .into_dimensions()
                    .map_err(|e| Diag::error(line, format!("cannot read image '{src}': {e}")))?;
                let media_id = make_id(&format!("media|{hash}"));
                let storage_id = make_id(&format!("storage|{hash}"));
                let name = Path::new(src)
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "image".into());
                self.media.push(BuiltMedia {
                    media: json!({"id": media_id, "name": name, "width": w, "height": h, "mtype": mime,
                                  "mediaId": storage_id, "isLocal": true}),
                    object: json!({"id": storage_id, "size": bytes.len(), "contentType": mime,
                                   "bucket": "file-media-object", "hash": format!("blake2b:{hash}")}),
                    storage_id,
                    ext,
                    bytes,
                });
                let entry = (media_id, w, h, mime);
                self.media_ids.insert(hash, entry.clone());
                entry
            }
        };
        let name = Path::new(src)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        Ok(
            json!({"fillOpacity": 1, "fillImage": {"id": id, "width": w, "height": h, "mtype": mime,
                                                  "name": name, "keepAspectRatio": keep_ratio}}),
        )
    }
}

impl flow::Measure for Compiler<'_> {
    fn text_height(&self, content: &Value, w: f64) -> f64 {
        self.measure_text(0.0, 0.0, w, 0.0, "auto-height", content)
            .map(|s| s.1)
            .unwrap_or(0.0)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ---------------------------------------------------------------- emission

struct Emitter<'a> {
    page_id: String,
    file_id: &'a str,
    shapes: Vec<Value>,
    origins: &'a mut HashMap<String, Origin>,
    /// "component|path" -> id of that shape in the component's main.
    main_ids: &'a mut HashMap<String, String>,
    components: &'a mut Vec<Value>,
    comp_meta: &'a HashMap<String, CompMeta>,
}

/// The errors without repeats: a component's line compiles once for every
/// variant.
fn dedup(errors: Vec<Diag>) -> Vec<Diag> {
    let mut seen = HashSet::new();
    errors
        .into_iter()
        .filter(|e| seen.insert((e.line, e.msg.clone())))
        .collect()
}

fn component_id(file_id: &str, name: &str) -> String {
    make_id(&format!("{file_id}|component|{name}"))
}

impl Emitter<'_> {
    /// `parent_lay`: the layout of the board `it` is in.
    fn emit(
        &mut self,
        it: &Item,
        parent: &str,
        frame: &str,
        index: usize,
        prefix: &str,
        parent_lay: Option<&Lay>,
    ) -> String {
        let id = make_id(&format!("{}|{parent}|{index}|{}", self.page_id, it.name));
        let path = if prefix.is_empty() {
            it.name.clone()
        } else {
            format!("{prefix}/{}", it.name)
        };
        self.origins.insert(
            id.clone(),
            Origin {
                line: it.line,
                path: path.clone(),
            },
        );
        let slot = self.shapes.len();
        self.shapes.push(Value::Null);

        let mut m = Map::new();
        m.insert("id".into(), json!(id));
        m.insert("name".into(), json!(it.name));
        let kind = match &it.body {
            Body::Board { .. } => "frame",
            Body::Group { .. } => "group",
            Body::Rect => "rect",
            Body::Ellipse => "circle",
            Body::Path(_) => "path",
            Body::Text { .. } => "text",
        };
        m.insert("type".into(), json!(kind));
        match &it.body {
            Body::Path(segs) => {
                let (x, y, w, h) = it.bounds();
                geom_json(&mut m, x, y, w.max(0.01), h.max(0.01), 0.0);
                m.insert("content".into(), json!(pathd::to_d(segs)));
            }
            Body::Group { .. } => {
                let (x, y, w, h) = it.bounds();
                geom_json(&mut m, x, y, w.max(0.01), h.max(0.01), 0.0);
            }
            _ => geom_json(&mut m, it.x, it.y, it.w, it.h, it.rot),
        }
        m.insert("parentId".into(), json!(parent));
        m.insert("frameId".into(), json!(frame));
        m.insert("pageId".into(), json!(self.page_id));
        m.insert("flipX".into(), Value::Null);
        m.insert("flipY".into(), Value::Null);
        m.insert("proportionLock".into(), json!(false));
        m.insert("proportion".into(), json!(1));
        m.insert("fills".into(), Value::Array(it.fills.clone()));
        m.insert("strokes".into(), Value::Array(it.strokes.clone()));
        if matches!(it.body, Body::Rect | Body::Board { .. }) {
            for (k, r) in ["r1", "r2", "r3", "r4"].iter().zip(it.radii) {
                m.insert((*k).into(), json!(r));
            }
        }
        if let Some(o) = it.opacity {
            m.insert("opacity".into(), json!(o));
        }
        if let Some(b) = &it.blend {
            m.insert("blendMode".into(), json!(b));
        }
        if it.hidden {
            m.insert("hidden".into(), json!(true));
        }
        if !it.shadows.is_empty() {
            let shadows: Vec<Value> = it
                .shadows
                .iter()
                .enumerate()
                .map(|(k, s)| {
                    let mut s = s.clone();
                    s["id"] = json!(make_id(&format!("{id}|shadow|{k}")));
                    s
                })
                .collect();
            m.insert("shadow".into(), Value::Array(shadows));
        }
        if let Some(b) = it.blur {
            m.insert(
                "blur".into(),
                json!({"id": make_id(&format!("{id}|blur")), "type": "layer-blur", "value": b, "hidden": false}),
            );
        }
        let l = &it.link;
        if let Some(c) = &l.comp {
            m.insert("componentId".into(), json!(component_id(self.file_id, c)));
            m.insert("componentFile".into(), json!(self.file_id));
        }
        if l.root {
            m.insert("componentRoot".into(), json!(true));
        }
        if l.main
            && let Some(c) = &l.comp
        {
            m.insert("mainInstance".into(), json!(true));
            let meta = self.comp_meta.get(c);
            let (path, name, _) = component_names(meta.map_or(c.as_str(), |m| m.name.as_str()));
            let mut rec = json!({
                "id": component_id(self.file_id, c), "name": name, "path": path,
                "mainInstanceId": id, "mainInstancePage": self.page_id,
            });
            if let Some(props) = meta.and_then(|m| m.variant.as_ref()) {
                // A variant: its set is the board it is in.
                m.insert("variantId".into(), json!(parent));
                let values: Vec<&str> = props.iter().map(|(_, v)| v.as_str()).collect();
                m.insert("variantName".into(), json!(values.join(", ")));
                rec["variantId"] = json!(parent);
                rec["variantProperties"] = props
                    .iter()
                    .map(|(k, v)| json!({"name": k, "value": v}))
                    .collect();
            }
            self.components.push(rec);
        }
        if it.variant_container {
            m.insert("isVariantContainer".into(), json!(true));
        }
        if let Some((c, p)) = &l.shape_ref {
            m.insert(
                "shapeRef".into(),
                json!(format!("@ref:{c}|{}", path_key(p))),
            );
        }
        if !l.touched.is_empty() {
            m.insert("touched".into(), json!(l.touched));
        }
        if !it.tokens.is_empty() {
            let applied: Map<String, Value> = it
                .tokens
                .iter()
                .map(|(k, v)| (camel(k), json!(v)))
                .collect();
            m.insert("appliedTokens".into(), Value::Object(applied));
        }
        if let Some((c, p)) = &l.src {
            self.main_ids
                .insert(format!("{c}|{}", path_key(p)), id.clone());
        }
        if let Some(lay) = &it.lay {
            for (k, v) in lay.penpot() {
                m.insert(k.into(), v);
            }
        }
        if parent_lay.is_some() || it.lay.is_some() {
            let (hs, vs) = match &it.body {
                Body::Text { grow, .. } => match *grow {
                    "auto-width" => (Sizing::Hug, Sizing::Hug),
                    "auto-height" => (it.flow.w, Sizing::Hug),
                    _ => (it.flow.w, it.flow.h),
                },
                _ => (it.flow.w, it.flow.h),
            };
            m.insert("layoutItemHSizing".into(), json!(hs.penpot()));
            m.insert("layoutItemVSizing".into(), json!(vs.penpot()));
        }
        if let Some(pl) = parent_lay {
            if it.flow.absolute {
                m.insert("layoutItemAbsolute".into(), json!(true));
            }
            if pl.mode != Mode::Grid
                && let Some(a) = it.flow.align_self
            {
                m.insert("layoutItemAlignSelf".into(), json!(a.penpot()));
            }
        }
        match &it.body {
            Body::Board { clip, children } => {
                m.insert("hideFillOnExport".into(), json!(false));
                if !clip {
                    m.insert("showContent".into(), json!(true));
                }
                let lay = it.lay.as_deref();
                let mut ids: Vec<String> = children
                    .iter()
                    .enumerate()
                    .map(|(i, c)| self.emit(c, &id, &id, i, &path, lay))
                    .collect();
                if let Some(lay) = lay {
                    if lay.mode == Mode::Grid {
                        let placed: Vec<(&Flow, String)> = children
                            .iter()
                            .zip(&ids)
                            .map(|(c, cid)| (&c.flow, cid.clone()))
                            .collect();
                        let cell_id = |r: usize, c: usize| make_id(&format!("{id}|cell|{r}|{c}"));
                        m.insert(
                            "layoutGridCells".into(),
                            flow::penpot_cells(lay, &placed, &cell_id),
                        );
                    }
                    // Penpot lays children out from the top layer down.
                    ids.reverse();
                }
                m.insert("shapes".into(), json!(ids));
            }
            Body::Group { children } => {
                let ids: Vec<Value> = children
                    .iter()
                    .enumerate()
                    .map(|(i, c)| json!(self.emit(c, &id, frame, i, &path, None)))
                    .collect();
                m.insert("shapes".into(), Value::Array(ids));
            }
            Body::Text { content, grow } => {
                m.insert("growType".into(), json!(grow));
                m.insert("content".into(), content.clone());
            }
            _ => {}
        }
        self.shapes[slot] = Value::Object(m);
        id
    }
}

fn root_frame(page_id: &str, children: Vec<Value>) -> Value {
    let mut m = Map::new();
    m.insert("id".into(), json!(ROOT_ID));
    m.insert("name".into(), json!("Root Frame"));
    m.insert("type".into(), json!("frame"));
    geom_json(&mut m, 0.0, 0.0, 0.01, 0.01, 0.0);
    for (k, v) in [
        ("parentId", json!(ROOT_ID)),
        ("frameId", json!(ROOT_ID)),
        ("pageId", json!(page_id)),
        ("flipX", Value::Null),
        ("flipY", Value::Null),
        ("hideFillOnExport", json!(false)),
        ("proportionLock", json!(false)),
        ("proportion", json!(1)),
        ("r1", json!(0)),
        ("r2", json!(0)),
        ("r3", json!(0)),
        ("r4", json!(0)),
        ("fills", json!([{"fillColor": "#FFFFFF", "fillOpacity": 1}])),
        ("strokes", json!([])),
        ("shapes", Value::Array(children)),
    ] {
        m.insert(k.into(), v);
    }
    Value::Object(m)
}

pub fn compile(doc: &Doc, ctx: &Ctx) -> Result<Built, Vec<Diag>> {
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
    let mut components = Vec::new();
    let mut pages = Vec::new();
    for (index, page) in doc.pages.iter().enumerate() {
        c.next_board_x = 0.0;
        let items: Vec<Item> = page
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
        let mut em = Emitter {
            page_id: page_id.clone(),
            file_id: &file_id,
            shapes: Vec::new(),
            origins: &mut origins,
            main_ids: &mut main_ids,
            components: &mut components,
            comp_meta: &c.comp_meta,
        };
        let top: Vec<Value> = items
            .iter()
            .enumerate()
            .map(|(i, it)| json!(em.emit(it, ROOT_ID, ROOT_ID, i, "", None)))
            .collect();
        let mut shapes = vec![root_frame(&page_id, top)];
        shapes.extend(em.shapes);
        pages.push(BuiltPage {
            id: page_id,
            name: page.name.clone(),
            background,
            shapes,
        });
    }
    if !c.errors.is_empty() {
        return Err(dedup(c.errors));
    }
    // Copies point at their main's shapes, whose ids are known only now.
    for page in &mut pages {
        for s in &mut page.shapes {
            let Some(key) = s
                .get("shapeRef")
                .and_then(|v| v.as_str())
                .and_then(|r| r.strip_prefix("@ref:"))
                .map(str::to_string)
            else {
                continue;
            };
            match main_ids.get(&key) {
                Some(id) => s["shapeRef"] = json!(id),
                None => c.err(0, format!("internal error: no main shape for {key}")),
            }
        }
    }
    if !c.errors.is_empty() {
        return Err(dedup(c.errors));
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
                     while other texts set one ('{family}' on line {first}); {fix}"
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
    })
}

/// Fonts used by the document's texts, so they can be loaded before compiling.
pub fn text_fonts(doc: &Doc, themes: &[String]) -> (Vec<(String, String, String)>, Vec<String>) {
    fn lookup<'a>(doc: &'a Doc, n: &'a Node, key: &str) -> Option<&'a str> {
        if let Some((_, v)) = n.props.iter().rev().find(|(k, _)| k == key) {
            return Some(v);
        }
        let (_, styles) = n.props.iter().rev().find(|(k, _)| k == "style")?;
        styles
            .split(',')
            .filter_map(|s| doc.styles.get(s))
            .flat_map(|s| s.props.iter().rev())
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    fn has_word(doc: &Doc, n: &Node, w: &str) -> bool {
        let own = n.args.iter().any(|a| matches!(a, Arg::Word(x) if x == w));
        let styled = lookup(doc, n, "style").is_some_and(|names| {
            names
                .split(',')
                .filter_map(|s| doc.styles.get(s))
                .any(|s| s.args.iter().any(|a| matches!(a, Arg::Word(x) if x == w)))
        });
        own || styled
    }
    fn walk(
        doc: &Doc,
        tk: &Tokens,
        n: &Node,
        fonts: &mut Vec<(String, String, String)>,
        texts: &mut Vec<String>,
    ) {
        if n.kind == Kind::Text {
            let token_text = |v: &str| match tokens::reference(v).and_then(|r| tk.get(r)) {
                Some((_, Resolved::Text(t))) => Some(t.clone()),
                _ => None,
            };
            let typo = match lookup(doc, n, "typo")
                .and_then(tokens::reference)
                .and_then(|r| tk.get(r))
            {
                Some((_, Resolved::Typo(t))) => t.clone(),
                _ => tokens::Typo::default(),
            };
            let family = match lookup(doc, n, "font") {
                Some(f) => token_text(f).unwrap_or_else(|| f.to_string()),
                None => typo.font.clone().unwrap_or_else(|| DEFAULT_FONT.into()),
            };
            let weight = match lookup(doc, n, "weight") {
                Some(w) => token_text(w).or_else(|| weight_value(w)),
                None => typo.weight.clone(),
            }
            .unwrap_or_else(|| "400".into());
            let style = if has_word(doc, n, "italic") {
                "italic"
            } else {
                "normal"
            };
            fonts.push((family, weight, style.into()));
            texts.extend(n.args.iter().filter_map(|a| match a {
                Arg::Str(s) => Some(s.clone()),
                _ => None,
            }));
        }
        if n.kind == Kind::Use {
            texts.extend(n.props.iter().map(|(_, v)| v.clone()));
        }
        for c in &n.children {
            walk(doc, tk, c, fonts, texts);
        }
    }
    let (tk, _) = tokens::resolve(&doc.token_sets, &doc.themes, themes);
    let mut fonts = Vec::new();
    let mut texts = Vec::new();
    for page in &doc.pages {
        for n in &page.nodes {
            walk(doc, &tk, n, &mut fonts, &mut texts);
            // A variant can change a text's style or font.
            if let Ok(Some(set)) = variant::set(n) {
                for i in 0..set.values.len() {
                    walk(
                        doc,
                        &tk,
                        &variant::apply(n, i, &set).0,
                        &mut fonts,
                        &mut texts,
                    );
                }
            }
        }
    }
    // `**bold**` runs need the bold face of every family in use.
    if texts.iter().any(|t| t.contains("**")) {
        let families: Vec<(String, String)> = fonts
            .iter()
            .map(|(f, _, s)| (f.clone(), s.clone()))
            .collect();
        for (f, st) in families {
            fonts.push((f, "700".into(), st));
        }
    }
    fonts.sort();
    fonts.dedup();
    (fonts, texts)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::kaku::parse;

    /// Monospace-ish metrics: every character is half the font size wide.
    pub struct FakeRes;
    impl Resources for FakeRes {
        fn image_data_uri(&self, _: &str) -> Option<String> {
            None
        }
        fn font_family(&self, family: &str, _: &str, _: &str) -> String {
            family.to_string()
        }
        fn measure_text(&self, _: &str, _: &str, _: &str, size: f64, text: &str) -> f64 {
            size * 0.5 * text.chars().count() as f64
        }
        fn font_metrics(&self, _: &str, _: &str, _: &str) -> (f64, f64) {
            (0.8, 0.2)
        }
    }

    pub fn build(src: &str) -> Result<Built, Vec<Diag>> {
        let doc = parse(src)?;
        compile(
            &doc,
            &Ctx {
                base_dir: Path::new("."),
                name: "test",
                res: &FakeRes,
                themes: &[],
            },
        )
    }

    fn shape<'a>(b: &'a Built, name: &str) -> &'a Value {
        b.pages[0]
            .shapes
            .iter()
            .find(|s| s["name"] == name)
            .unwrap_or_else(|| panic!("no shape {name}"))
    }

    #[test]
    fn board_relative_coordinates_mirror_and_repeat() {
        let b = build(
            "palette metal=#3B3B45\nboard Pot 400x400 100,50\n  group G\n    rect Handle 52,196 50x20 metal r=1,2,3,4 mirror=center\n  path S \"M10,10 L20,20\" stroke=#000/2 repeat=3,40,0\n",
        )
        .unwrap();
        let h = shape(&b, "Handle");
        assert_eq!(h["x"], 152.0);
        assert_eq!(h["y"], 246.0);
        let m = shape(&b, "Handle (mirrored)");
        assert_eq!(m["x"], 100.0 + 400.0 - 52.0 - 50.0);
        assert_eq!((m["r1"].clone(), m["r2"].clone()), (json!(2.0), json!(1.0)));
        let g = shape(&b, "G");
        assert_eq!(g["selrect"]["x1"], 152.0);
        assert_eq!(g["selrect"]["x2"], 100.0 + 400.0 - 52.0);
        assert_eq!(shape(&b, "S 3")["content"], "M190,60L200,70");
        // Parent links: the handle's parent is the group, its frame the board.
        let board = shape(&b, "Pot");
        assert_eq!(h["parentId"], g["id"]);
        assert_eq!(h["frameId"], board["id"]);
        assert_eq!(board["parentId"], ROOT_ID);
    }

    #[test]
    fn bare_size_numbers_and_mixed_fonts_are_explained() {
        let Err(e) = build("board B 300x100\n  text T 10,10 150 \"Hi\"\n") else {
            panic!()
        };
        assert!(e[0].msg.contains("use w=150 to wrap"), "{}", e[0].msg);
        let Err(e) = build("board B 300x100\n  rect R 10,10 50 #000\n") else {
            panic!()
        };
        assert!(e[0].msg.contains("write it as 50xH"), "{}", e[0].msg);

        let b = build("style s font=Inter\nboard B 300x100\n  text A 10,10 \"A\" font=Inter\n  text B 10,40 \"B\"\n  text C 10,70 \"C\" style=s\n").unwrap();
        let w: Vec<_> = b
            .notes
            .iter()
            .filter(|d| d.msg.contains("no font is set"))
            .collect();
        assert_eq!(w.len(), 1);
        assert_eq!(
            (w[0].line, w[0].level),
            (Some(4), crate::diag::Level::Warning)
        );
        // All texts on the default font: nothing to say.
        let b = build("board B 300x100\n  text A 10,10 \"A\"\n  text B 10,40 \"B\"\n").unwrap();
        assert!(b.notes.is_empty());

        // A literal equal to a token is only worth linking when the token
        // has that value in every theme.
        let src = "tokens Core\n  color color red=#D02425\ntokens Light\n  color color ink=#111111\ntokens Dark\n  color color ink=#EEEEEE\ntheme Light sets=Core,Light\ntheme Dark sets=Core,Dark\nboard B 100x100\n  rect R 10,10 20x20 #111111\n  rect S 40,10 20x20 #D02425\n";
        let b = build(src).unwrap();
        let hints: Vec<&str> = b.notes.iter().map(|d| d.msg.as_str()).collect();
        assert_eq!(hints.len(), 1, "{hints:?}");
        assert!(hints[0].contains("{color.red}"));
        // A token name written without braces.
        let Err(e) = build(
            "tokens Core\n  color color bottle=#4C8C6B\nboard B 100x100\n  rect R 10,10 20x20 bottle\n",
        ) else {
            panic!()
        };
        assert!(
            e[0].msg.contains("to use the token, write {color.bottle}"),
            "{}",
            e[0].msg
        );
    }

    #[test]
    fn rotation_sets_transform_and_points() {
        let b = build("board B 100x100\n  rect R 40,40 20x10 #000 rotate=90\n").unwrap();
        let r = shape(&b, "R");
        assert_eq!(r["rotation"], 90.0);
        assert!((r["transform"]["b"].as_f64().unwrap() - 1.0).abs() < 1e-9);
        // Rotated 90° about its centre (50,45): the top-left corner lands at (55,35).
        let p0 = &r["points"][0];
        assert!((p0["x"].as_f64().unwrap() - 55.0).abs() < 1e-9);
        assert!((p0["y"].as_f64().unwrap() - 35.0).abs() < 1e-9);
    }

    #[test]
    fn text_sizes_itself() {
        let b = build("board B 300x100\n  text T 10,10 \"Hello\" size=20 lh=1.5\n  text W 10,50 w=40 \"aaaa bbbb\" size=10\n").unwrap();
        let t = shape(&b, "T");
        assert_eq!(t["growType"], "auto-width");
        assert_eq!(t["width"], 50.0);
        assert_eq!(t["height"], 30.0);
        let w = shape(&b, "W");
        assert_eq!(w["growType"], "auto-height");
        assert_eq!(w["height"], 24.0); // two lines of 10 * 1.2
        let leaf = &t["content"]["children"][0]["children"][0]["children"][0];
        assert_eq!(leaf["text"], "Hello");
        assert_eq!(leaf["fontId"], "sourcesanspro");
    }

    #[test]
    fn styles_palette_and_gradients() {
        let b = build(
            "palette a=#112233@0.5\nstyle s a stroke=#fff/2\nboard B 10x10\n  rect R 0,0 5x5 style=s\n  rect G 0,0 5x5 linear(#000,#fff,90)\n",
        )
        .unwrap();
        let r = shape(&b, "R");
        assert_eq!(r["fills"][0]["fillColor"], "#112233");
        assert_eq!(r["fills"][0]["fillOpacity"], 0.5);
        assert_eq!(r["strokes"][0]["strokeAlignment"], "inner");
        let g = &shape(&b, "G")["fills"][0]["fillColorGradient"];
        assert!((g["startX"].as_f64().unwrap() - 0.0).abs() < 1e-9);
        assert!((g["endX"].as_f64().unwrap() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn errors_point_at_lines() {
        let errs = build("board B 10x10\n  rect R 0,0 5x5 nope\n  ellipse E 0,0 5x5 r=3\n")
            .err()
            .unwrap();
        let lines: Vec<usize> = errs.iter().filter_map(|e| e.line).collect();
        assert_eq!(lines, vec![2, 3]);
    }

    #[test]
    fn components_mains_copies_and_overrides() {
        let src = "palette red=#D02425\nstyle label size=14 weight=700 font=Montserrat white align=center valign=center\n\
component Button 120x40 red r=20\n  text Label 0,0 120x40 \"Zum Casino\" style=label\n\
component Card 300x100 #FFFFFF\n  text Title 16,16 \"Name\" size=18\n  use Button 160,30\n\
board Page 800x400\n  use Card 20,20 Title=\"SlotLords\" Label=\"Zum Bonus\"\n  use Button 20,200 Label.color=#000000 repeat=2,140,0\n";
        let b = build(src).unwrap();
        let shapes = &b.pages[0].shapes;
        let by_id = |id: &Value| shapes.iter().find(|s| &s["id"] == id).unwrap();
        // Two components, each with a main.
        assert_eq!(b.components.len(), 2);
        let card_comp = b.components.iter().find(|c| c["name"] == "Card").unwrap();
        let card_main = by_id(&card_comp["mainInstanceId"]);
        assert_eq!(card_main["mainInstance"], true);
        assert_eq!(card_main["componentRoot"], true);
        assert!(card_main.get("shapeRef").is_none());
        // The Button inside Card's main is a nested copy of Button's main.
        let nested = by_id(&card_main["shapes"][1]);
        assert_eq!(
            nested["componentId"],
            b.components.iter().find(|c| c["name"] == "Button").unwrap()["id"]
        );
        assert!(nested.get("componentRoot").is_none());
        let button_main =
            by_id(&b.components.iter().find(|c| c["name"] == "Button").unwrap()["mainInstanceId"]);
        assert_eq!(nested["shapeRef"], button_main["id"]);
        // A copy of Card on the page: root copy pointing at Card's main.
        let copy = shapes
            .iter()
            .find(|s| s["name"] == "Card" && s.get("mainInstance").is_none())
            .unwrap();
        assert_eq!(copy["componentRoot"], true);
        assert_eq!(copy["shapeRef"], card_main["id"]);
        let page = shapes.iter().find(|s| s["name"] == "Page").unwrap();
        assert_eq!(
            copy["x"].as_f64().unwrap(),
            page["x"].as_f64().unwrap() + 20.0
        );
        let title = by_id(&copy["shapes"][0]);
        assert_eq!(title["shapeRef"], card_main["shapes"][0]);
        assert_eq!(title["touched"], json!(["content-group", "geometry-group"]));
        assert_eq!(
            title["content"]["children"][0]["children"][0]["children"][0]["text"],
            "SlotLords"
        );
        // Its nested Button points at the Button inside Card's main.
        let copy_button = by_id(&copy["shapes"][1]);
        assert_eq!(copy_button["shapeRef"], nested["id"]);
        let label = by_id(&copy_button["shapes"][0]);
        assert_eq!(
            label["content"]["children"][0]["children"][0]["children"][0]["text"],
            "Zum Bonus"
        );
        // Library: colour and typography, linked from the shapes.
        assert_eq!(b.colors[0]["name"], "red");
        assert_eq!(button_main["fills"][0]["fillColorRefId"], b.colors[0]["id"]);
        assert_eq!(b.typographies[0]["name"], "label");
        let leaf = &by_id(&button_main["shapes"][0])["content"]["children"][0]["children"][0]["children"]
            [0];
        assert_eq!(leaf["typographyRefId"], b.typographies[0]["id"]);
        // Overrides that name a missing child are errors.
        let errs =
            build("component C 10x10\n  rect R 0,0 5x5\nboard B 100x100\n  use C 0,0 Nope=#fff\n")
                .err()
                .unwrap();
        assert!(
            errs[0].msg.contains("has no shape named 'Nope'"),
            "{errs:?}"
        );
    }

    #[test]
    fn design_tokens_resolve_link_and_export() {
        let src = "tokens Base
  color color red=#D02425 ink=#222222
  radius radius md=12
  font-size font.size base=16 h2=\"{font.size.base} * 2\"
  font-family font.family heading=Montserrat
  typography typography.h2 font={font.family.heading} size={font.size.h2} weight=bold lh=1.2
tokens Light
  color color bg=#FFFFFF
tokens Dark
  color color bg=#0B1921
theme Light sets=Base,Light
theme Dark sets=Base,Dark
style h2 typo={typography.h2} {color.ink}
component Button 100x40 {color.red} r={radius.md}
  text Label 0,0 100x40 \"Go\" white
board B 400x300 {color.bg}
  rect Card 10,10 100x50 {color.red} stroke={color.ink}/1 r=0,0,{radius.md},{radius.md}
  rect Faded 10,70 100x50 {color.red}@0.5
  rect Literal 10,130 100x50 #D02425
  text Title 150,10 \"Hello\" style=h2
  use Button 150,100 Label.color={color.ink}
";
        let b = build(src).unwrap();
        let card = shape(&b, "Card");
        assert_eq!(card["appliedTokens"]["fill"], "color.red");
        assert_eq!(card["appliedTokens"]["strokeColor"], "color.ink");
        assert_eq!(card["appliedTokens"]["r3"], "radius.md");
        assert!(card["appliedTokens"].get("r1").is_none());
        assert_eq!(card["r3"], 12.0);
        assert_eq!(card["fills"][0]["fillColor"], "#D02425");
        assert!(shape(&b, "Faded").get("appliedTokens").is_none());
        assert!(shape(&b, "B")["appliedTokens"]["fill"] == "color.bg");
        let title = shape(&b, "Title");
        assert_eq!(title["appliedTokens"]["typography"], "typography.h2");
        assert_eq!(title["appliedTokens"]["fill"], "color.ink");
        let leaf = &title["content"]["children"][0]["children"][0]["children"][0];
        assert_eq!(leaf["fontSize"], "32");
        assert_eq!(leaf["fontWeight"], "700");
        assert_eq!(leaf["fontFamily"], "Montserrat");
        assert!(leaf.get("typographyRefId").is_none());
        // Overriding a part unlinks the typography, keeping the other parts' tokens.
        let b2 = build(&format!(
            "{src}  text Big 150,200 \"Big\" style=h2 size=40\n"
        ))
        .unwrap();
        let big = shape(&b2, "Big");
        assert!(
            big["appliedTokens"].get("typography").is_none(),
            "{}",
            big["appliedTokens"]
        );
        assert_eq!(big["appliedTokens"]["fontFamily"], "font.family.heading");
        assert!(big["appliedTokens"].get("fontSize").is_none());
        // The copy's label is recoloured with a token, the main's isn't.
        let labels: Vec<&Value> = b.pages[0]
            .shapes
            .iter()
            .filter(|s| s["name"] == "Label")
            .collect();
        assert_eq!(labels.len(), 2);
        assert!(
            labels
                .iter()
                .any(|l| l["appliedTokens"]["fill"] == "color.ink")
        );
        assert!(labels.iter().any(|l| l.get("appliedTokens").is_none()));
        // Hints: the faded fill can't stay linked; the literal matches a token.
        let notes: Vec<&str> = b.notes.iter().map(|d| d.msg.as_str()).collect();
        assert!(
            notes
                .iter()
                .any(|m| m.contains("isn't linked to token {color.red}")),
            "{notes:?}"
        );
        assert!(
            notes
                .iter()
                .any(|m| m.contains("'#D02425' is the value of token {color.red}")),
            "{notes:?}"
        );
        let json = b.tokens.as_ref().unwrap();
        assert_eq!(
            json["Base"]["typography"]["h2"]["$value"]["fontFamilies"],
            json!(["{font.family.heading}"])
        );
        assert_eq!(
            json["Base"]["font"]["family"]["heading"]["$value"],
            json!(["Montserrat"])
        );
        assert_eq!(json["$metadata"]["activeThemes"], json!(["/Light"]));
        assert_eq!(
            json["$metadata"]["tokenSetOrder"],
            json!(["Base", "Light", "Dark"])
        );

        // Another theme: values follow it.
        let doc = parse(src).unwrap();
        let dark = compile(
            &doc,
            &Ctx {
                base_dir: Path::new("."),
                name: "test",
                res: &FakeRes,
                themes: &["Dark".into()],
            },
        )
        .unwrap();
        assert_eq!(shape(&dark, "B")["fills"][0]["fillColor"], "#0B1921");
        assert_eq!(
            dark.tokens.unwrap()["$metadata"]["activeThemes"],
            json!(["/Dark"])
        );

        // Mistakes.
        let errs = |s: &str| -> Vec<String> {
            build(s)
                .err()
                .unwrap_or_default()
                .into_iter()
                .map(|d| format!("{}: {}", d.line.unwrap_or(0), d.msg))
                .collect()
        };
        let e = errs(
            "tokens T\n  color c=#fff\n  radius r=4\nboard B 10x10 {c}\n  rect R 0,0 5x5 {r}\n  rect S 0,0 5x5 {nope}\n  rect Q 0,0 5x5 #000 r={c}\n",
        );
        assert!(
            e.iter()
                .any(|m| m.starts_with("5: '{r}' is a border-radius token, but this needs color")),
            "{e:?}"
        );
        assert!(
            e.iter()
                .any(|m| m.starts_with("6: unknown token '{nope}' (color tokens: c)")),
            "{e:?}"
        );
        assert!(
            e.iter().any(|m| m.starts_with(
                "7: '{c}' is a color token, but this needs border-radius or dimension"
            )),
            "{e:?}"
        );
        let e = errs("tokens T\n  colour c=#fff\nboard B 10x10\n");
        assert!(
            e.iter()
                .any(|m| m.starts_with("2: unknown token type 'colour'")),
            "{e:?}"
        );
    }

    fn num(v: &Value, k: &str) -> f64 {
        v[k].as_f64()
            .unwrap_or_else(|| panic!("no number {k} in {v}"))
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn flex_rows_share_space_and_align() {
        let b = build(
            "board B 300x100 layout=row gap=10 padding=20 align-items=center\n  rect A 50x20 #000\n  rect F h=40 w=fill #000\n  rect C 30x60 #000\nboard J 300x50 layout=row justify-content=space-between\n  rect J1 50x50\n  rect J2 50x50\n  rect J3 50x50\n",
        )
        .unwrap();
        let xy = |n: &str| (num(shape(&b, n), "x"), num(shape(&b, n), "y"));
        assert_eq!(xy("A"), (20.0, 40.0));
        assert_eq!(xy("F"), (80.0, 30.0));
        assert_eq!(num(shape(&b, "F"), "width"), 160.0);
        assert_eq!(xy("C"), (250.0, 20.0));
        // J sits 100 to the right of B.
        assert_eq!(["J1", "J2", "J3"].map(|n| xy(n).0), [400.0, 525.0, 650.0]);
        let board = shape(&b, "B");
        assert_eq!(board["layout"], "flex");
        assert_eq!(board["layoutFlexDir"], "row");
        assert_eq!(board["layoutAlignItems"], "center");
        assert_eq!(board["layoutPadding"]["p4"], 20.0);
        assert_eq!(shape(&b, "F")["layoutItemHSizing"], "fill");
        assert_eq!(shape(&b, "A")["layoutItemHSizing"], "fix");
        // Penpot lists a layout's children from the top layer down.
        assert_eq!(board["shapes"][0], shape(&b, "C")["id"]);
    }

    #[test]
    fn columns_hug_their_content_and_texts_wrap_to_fill() {
        let b = build(
            "board Card w=100 h=hug layout=column gap=4 padding=10\n  text T \"aaaa bbbb cccc\" w=fill\n  rect R w=fill h=5\n",
        )
        .unwrap();
        let t = shape(&b, "T");
        let r = shape(&b, "R");
        assert_eq!(num(t, "width"), 80.0);
        assert_eq!(t["growType"], "auto-height");
        assert!(close(num(t, "height"), 33.6), "two lines: {}", t["height"]);
        assert_eq!(num(r, "width"), 80.0);
        assert!(close(num(r, "y"), 10.0 + 33.6 + 4.0));
        let card = shape(&b, "Card");
        assert!(close(num(card, "height"), 10.0 + 33.6 + 4.0 + 5.0 + 10.0));
        assert_eq!(card["layoutItemVSizing"], "auto");
        assert_eq!(t["layoutItemVSizing"], "auto");
    }

    #[test]
    fn grids_place_spans_and_cells() {
        let b = build(
            "board G 320x200 layout=grid cols=3 gap=10\n  rect A w=fill h=20\n  rect B w=fill h=20 span=2\n  rect C 10x10 col=3 row=2 justify-self=end\n  rect D w=fill h=30\n",
        )
        .unwrap();
        let bx = |n: &str| {
            let s = shape(&b, n);
            [num(s, "x"), num(s, "y"), num(s, "width"), num(s, "height")]
        };
        assert_eq!(bx("A"), [0.0, 0.0, 100.0, 20.0]);
        assert_eq!(bx("B"), [110.0, 0.0, 210.0, 20.0]);
        assert_eq!(bx("C"), [310.0, 30.0, 10.0, 10.0]);
        assert_eq!(bx("D"), [0.0, 30.0, 100.0, 30.0]);
        let g = shape(&b, "G");
        assert_eq!(g["layout"], "grid");
        assert_eq!(g["layoutGridColumns"].as_array().unwrap().len(), 3);
        assert_eq!(
            g["layoutGridColumns"][0],
            json!({"type": "flex", "value": 1.0})
        );
        assert_eq!(g["layoutGridRows"].as_array().unwrap().len(), 2);
        let cells = g["layoutGridCells"].as_object().unwrap();
        // A, B (two columns), C, D and the free cell in row 2.
        assert_eq!(cells.len(), 5);
        let cell_of = |n: &str| {
            let id = &shape(&b, n)["id"];
            cells
                .values()
                .find(|c| c["shapes"].as_array().unwrap().contains(id))
                .unwrap()
                .clone()
        };
        assert_eq!(cell_of("B")["columnSpan"], 2);
        assert_eq!(cell_of("C")["position"], "manual");
        assert_eq!(cell_of("C")["justifySelf"], "end");
        assert_eq!(
            (cell_of("D")["row"].clone(), cell_of("D")["column"].clone()),
            (json!(2), json!(1))
        );
        assert_eq!(g["shapes"][0], shape(&b, "D")["id"]);
    }

    #[test]
    fn copies_in_layouts_fill_reflow_and_hide() {
        let b = build(
            "component Card w=100 h=hug layout=column padding=10 gap=5\n  text Title \"aa\" w=fill\n  rect Badge 0,0 10x10 absolute\n  rect Line w=fill h=2\nboard Page 400x300 layout=row gap=20 padding=20\n  use Card w=fill name=One\n  use Card name=Two Title=\"aaaa aaaa aaaa aaaa\" hide=Line\n",
        )
        .unwrap();
        let main = shape(&b, "Card");
        assert!(close(num(main, "height"), 10.0 + 16.8 + 5.0 + 2.0 + 10.0));
        let one = shape(&b, "One");
        let two = shape(&b, "Two");
        // Page sits 100 to the right of the component's main (0..100).
        assert_eq!((num(one, "x"), num(one, "width")), (220.0, 240.0));
        assert_eq!((num(two, "x"), num(two, "width")), (480.0, 100.0));
        // The longer title wraps to two lines; the hidden line takes no space.
        assert!(
            close(num(two, "height"), 10.0 + 33.6 + 10.0),
            "{}",
            two["height"]
        );
        assert_eq!(one["layoutItemHSizing"], "fill");
        assert!(
            one["touched"]
                .as_array()
                .unwrap()
                .contains(&json!("layout-item-h-sizing"))
        );
        // The title of the wide copy is as wide as it.
        let titles: Vec<f64> = b.pages[0]
            .shapes
            .iter()
            .filter(|s| s["name"] == "Title")
            .map(|s| num(s, "width"))
            .collect();
        assert!(titles.contains(&220.0), "{titles:?}");
        // The absolute badge stays where the component put it.
        let badges: Vec<f64> = b.pages[0]
            .shapes
            .iter()
            .filter(|s| s["name"] == "Badge")
            .map(|s| num(s, "x"))
            .collect();
        assert!(
            badges.contains(&220.0) && badges.contains(&480.0),
            "{badges:?}"
        );
    }

    #[test]
    fn layout_gaps_and_padding_link_tokens() {
        let b = build(
            "tokens T\n  spacing s md=12\nboard B w=hug h=hug layout=row gap={s.md} padding={s.md},4\n  rect A 10x10\n  rect C 10x10\n",
        )
        .unwrap();
        let board = shape(&b, "B");
        assert_eq!((num(board, "width"), num(board, "height")), (40.0, 34.0));
        let t = &board["appliedTokens"];
        assert_eq!(
            (t["rowGap"].clone(), t["columnGap"].clone()),
            (json!("s.md"), json!("s.md"))
        );
        assert_eq!(
            (t["p1"].clone(), t["p3"].clone()),
            (json!("s.md"), json!("s.md"))
        );
        assert!(t.get("p2").is_none());
        assert_eq!(board["layoutItemHSizing"], "auto");
    }

    #[test]
    fn layout_mistakes_are_explained() {
        let errs = |src: &str| -> String {
            build(src)
                .err()
                .unwrap_or_default()
                .into_iter()
                .map(|d| d.msg)
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert!(errs("board B 100x100 layout=row\n  rect R 10,10 5x5\n").contains("remove X,Y"));
        assert!(
            errs("component C 10x10\nboard B 100x100 layout=row\n  use C 10,10\n")
                .contains("remove X,Y")
        );
        assert!(errs("board B 100x100\n  rect R 0,0 w=fill h=5\n").contains("w=fill only works"));
        assert!(
            errs("board B 100x100 layout=column wrap\n").contains("'wrap' works with layout=row")
        );
        assert!(errs("board B 100x100 gap=4\n").contains("gap= needs layout="));
        assert!(
            errs("board B 100x100 layout=row\n  rect R 5x5 col=2\n")
                .contains("for a shape in a board with layout=grid")
        );
        assert!(
            errs("board B 100x100 layout=grid cols=2\n  rect R 5x5 span=3\n")
                .contains("span=3, but grid 'B' has 2 columns")
        );
        assert!(errs("board B layout=row\n").contains("needs a size"));
        // 'absolute' keeps X,Y.
        let b = build("board B 100x100 layout=row\n  rect R 10,10 5x5 absolute\n").unwrap();
        assert_eq!(num(shape(&b, "R"), "x"), 10.0);
        assert_eq!(shape(&b, "R")["layoutItemAbsolute"], true);
    }

    #[test]
    fn variants_make_one_component_set() {
        let b = build(
            "component Card w=100 h=40 #FFFFFF layout=row padding=10\n  variant Size=S\n  variant Size=L w=200 #000000 Label.size=20\n  text Label \"Hi\" size=10\nboard Page 0,200 400x200\n  use Card 0,0 name=Small\n  use Card 0,50 name=Large Size=L\n",
        )
        .unwrap();
        let shapes = &b.pages[0].shapes;
        let sets: Vec<&Value> = shapes
            .iter()
            .filter(|s| s["isVariantContainer"] == true)
            .collect();
        assert_eq!(sets.len(), 1);
        let set = sets[0];
        assert_eq!(set["name"], "Card");
        assert_eq!(set["layout"], "flex");
        assert_eq!(set["strokes"][0]["strokeColor"], "#bb97d8");
        assert!(set.get("componentId").is_none());
        // The mains side by side: 30 padding, 20 apart, hugged.
        assert_eq!((num(set, "width"), num(set, "height")), (380.0, 100.0));
        let mains: Vec<&Value> = shapes
            .iter()
            .filter(|s| s["variantId"] == set["id"])
            .collect();
        assert_eq!(mains.len(), 2);
        assert_eq!(mains[0]["name"], "Card");
        let main_of = |v: &str| *mains.iter().find(|m| m["variantName"] == v).unwrap();
        assert_eq!(num(main_of("S"), "width"), 100.0);
        assert_eq!(num(main_of("L"), "width"), 200.0);
        assert_eq!(num(main_of("L"), "x"), 30.0 + 100.0 + 20.0);
        assert_eq!(b.components.len(), 2);
        for c in &b.components {
            assert_eq!(c["name"], "Card");
            assert_eq!(c["variantId"], set["id"]);
        }
        let record = |v: &str| {
            b.components
                .iter()
                .find(|c| c["variantProperties"] == json!([{"name": "Size", "value": v}]))
                .unwrap()
        };
        // Copies are copies of the variant they ask for, the first by default.
        let (small, large) = (shape(&b, "Small"), shape(&b, "Large"));
        assert_eq!(small["componentId"], record("S")["id"]);
        assert_eq!(large["componentId"], record("L")["id"]);
        assert_eq!(large["shapeRef"], main_of("L")["id"]);
        assert_eq!(num(large, "width"), 200.0);
        assert_eq!(large["fills"][0]["fillColor"], "#000000");
        assert!(large.get("touched").is_none());
    }

    #[test]
    fn variant_lines_change_layouts_and_every_shape_named() {
        let b = build(
            "component Item w=100 h=hug layout=column padding=5 gap=5\n  variant Shape=Tall\n  variant Shape=Row layout=row\n  rect A w=20 h=20\n  rect B w=20 h=20\ncomponent List w=300 h=hug layout=grid cols=3 gap=10\n  variant View=Grid\n  variant View=List layout=column Card.Shape=Row hide=Card/B\n  use Item name=Card w=fill\n  use Item name=Card w=fill\nboard Page 400x400 layout=column\n  use List w=fill View=List name=Products\n  use Item hidden name=Spare\n",
        )
        .unwrap();
        let shapes = &b.pages[0].shapes;
        let list = shape(&b, "Products");
        let cards: Vec<&Value> = shapes
            .iter()
            .filter(|s| s["parentId"] == list["id"])
            .collect();
        assert_eq!(cards.len(), 2);
        for card in &cards {
            // Every Card is a Row, as wide as the list, its B hidden.
            assert_eq!(card["layoutFlexDir"], "row");
            assert_eq!(num(card, "width"), 400.0);
            assert_eq!(num(card, "height"), 30.0);
            let b_shape = shapes
                .iter()
                .find(|s| s["parentId"] == card["id"] && s["name"] == "B")
                .unwrap();
            assert_eq!(b_shape["hidden"], true);
        }
        assert_eq!(num(list, "height"), 30.0 + 10.0 + 30.0);
        assert_eq!(list["layoutFlexDir"], "column");
        assert!(list.get("layoutGridColumns").is_none());
        // A copy can be hidden, and takes no room in the layout.
        let spare = shape(&b, "Spare");
        assert_eq!(spare["hidden"], true);
        assert_eq!(num(spare, "y"), num(list, "y"));
    }

    #[test]
    fn variants_show_what_the_component_hides() {
        let b = build(
            "component Bar w=200 h=hug layout=row gap=10\n  variant Device=Desktop\n  variant Device=Mobile show=Menu,Btn/Icon hide=Links\n  rect Links w=50 h=20\n  rect Menu w=20 h=20 hidden\n  use Btn name=Btn hide=Icon\ncomponent Btn w=hug h=hug layout=row\n  rect Icon w=10 h=10\n  rect Label w=30 h=10\nboard Page 400x400 layout=column\n  use Bar name=Wide\n  use Bar name=Narrow Device=Mobile\n",
        )
        .unwrap();
        let shapes = &b.pages[0].shapes;
        let child = |parent: &Value, name: &str| -> Value {
            shapes
                .iter()
                .find(|s| s["parentId"] == parent["id"] && s["name"] == name)
                .unwrap()
                .clone()
        };
        let hidden = |s: &Value| s["hidden"] == true;
        let wide = shape(&b, "Wide");
        assert!(!hidden(&child(wide, "Links")));
        assert!(hidden(&child(wide, "Menu")));
        assert!(hidden(&child(&child(wide, "Btn"), "Icon")));
        let narrow = shape(&b, "Narrow");
        assert!(hidden(&child(narrow, "Links")));
        assert!(!hidden(&child(narrow, "Menu")));
        assert!(!hidden(&child(&child(narrow, "Btn"), "Icon")));
    }

    #[test]
    fn variant_mistakes_are_explained() {
        let errs = |src: &str| -> Vec<String> {
            build(src)
                .err()
                .unwrap_or_default()
                .into_iter()
                .map(|d| d.msg)
                .collect()
        };
        let base = "component C w=50 h=20\n  variant Size=M\n";
        let has = |src: String, want: &str| {
            let e = errs(&src);
            assert!(e.iter().any(|m| m.contains(want)), "{want}: {e:?}");
        };
        has(
            format!("{base}  variant Size=M\n"),
            "two variants have the same values",
        );
        has(
            format!("{base}  variant Tone=Red\n"),
            "gives no value for property 'Size'",
        );
        has(
            format!("{base}  variant w=10\n"),
            "a variant needs a property value",
        );
        has(
            format!("{base}  variant Size=L 10,10\n"),
            "takes no position or size",
        );
        has(
            format!("{base}  variant Size=L Nope.fill=red\n"),
            "has no shape named 'Nope'",
        );
        has(
            format!("{base}board B 100x100\n  use C 0,0 Size=XL\n"),
            "no variant has Size=XL (variants: Size=M)",
        );
        has(
            format!("{base}board B 100x100\n  use C 0,0 Tone=Red\n"),
            "its variants' properties: Size",
        );
        has(
            format!("{base}  variant Size=L show=R\n  rect R 0,0 5x5\n"),
            "show=R: 'R' isn't hidden in 'C'",
        );
        has(
            format!(
                "{base}  variant Size=L show=D/R\n  use D 0,0 name=D\ncomponent D 10x10\n  rect R 0,0 5x5 hidden\n"
            ),
            "show=D/R: 'R' isn't hidden by hide= on the copy 'D'",
        );
        has("variant Size=M\n".into(), "variant");
        has("board B 10x10\n  variant Size=M\n".into(), "variant");
        // A broken set says so once, on its lines, not on every copy.
        let e = errs(&format!(
            "{base}  variant Size=M\nboard B 100x100\n  use C 0,0 Size=M\n"
        ));
        assert_eq!(e.len(), 1, "{e:?}");
        // A mistake inside a component is reported once, not per variant.
        let e = errs("component C w=50 h=20\n  variant Size=M\n  variant Size=L\n  rect R 0,0 5\n");
        assert_eq!(e.len(), 1, "{e:?}");
    }

    #[test]
    fn ids_are_stable() {
        let src = "board B 10x10\n  rect R 0,0 5x5\n";
        let a = build(src).unwrap();
        let b = build(src).unwrap();
        assert_eq!(shape(&a, "R")["id"], shape(&b, "R")["id"]);
    }
}

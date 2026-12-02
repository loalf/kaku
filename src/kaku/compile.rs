//! Compiling a .kaku document into Penpot shapes.
//!
//! Everything Penpot stores redundantly (selection rects, corner points,
//! transform matrices, group bounds, ids, parent links) is derived here, so
//! the source only states intent.

use std::collections::{BTreeMap, HashMap};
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
            "use COMPONENT X,Y [Child=\"text\"|colour|\"image.png\"] [Child.color=C] [hide=A,B] [name=\"Layer\"] [repeat=N,DX,DY]"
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

fn allowed_keys(kind: Kind) -> Vec<&'static str> {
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
        ],
        _ => COMMON_KEYS.to_vec(),
    };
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
        ],
        _ => &["hidden"],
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
    comp_cache: HashMap<String, Option<Item>>,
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

    fn props(&mut self, n: &Node) -> Props {
        let own_keys: Vec<&str> = n.props.iter().map(|(k, _)| k.as_str()).collect();
        let mut kv: Vec<Opt> = Vec::new();
        let mut style_words = Vec::new();
        if let Some((_, names)) = n.props.iter().rev().find(|(k, _)| k == "style") {
            for name in names.split(',') {
                match self.doc.styles.get(name) {
                    Some(Style { args, props }) => {
                        for (k, v) in props {
                            if !own_keys.contains(&k.as_str())
                                && allowed_keys(n.kind).contains(&k.as_str())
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

    fn check_arity(&mut self, p: &Props) -> bool {
        let (np, ns, nn, nstr) = (
            p.points().len(),
            p.sizes().len(),
            p.nums().len(),
            p.strs().len(),
        );
        let ok = match p.kind {
            Kind::Board | Kind::Component => np <= 1 && ns == 1 && nn == 0 && nstr == 0,
            Kind::Use => np == 1 && ns == 0 && nn == 0 && nstr == 0,
            Kind::Group => np == 0 && ns == 0 && nn == 0 && nstr == 0,
            Kind::Rect | Kind::Ellipse => np == 1 && ns == 1 && nn == 0 && nstr == 0,
            Kind::Circle => np == 1 && ns == 0 && nn == 1 && nstr == 0,
            Kind::Path => np == 0 && ns == 0 && nn == 0 && nstr == 1,
            Kind::Line => np == 2 && ns == 0 && nn == 0 && nstr == 0,
            Kind::Poly => np >= 3 && ns == 0 && nn == 0 && nstr == 0,
            Kind::Text => np == 1 && ns <= 1 && nn == 0 && nstr == 1,
            Kind::Image => np == 1 && ns == 1 && nn == 0 && nstr == 1,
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

    fn node(&mut self, n: &Node, origin: P, board: P, top: bool) -> Vec<Item> {
        if n.kind == Kind::Use {
            return self.use_node(n, origin);
        }
        let mut p = self.props(n);
        if !self.check_arity(&p) {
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
                let (w, h) = sizes[0];
                let (x, y) = match points.first() {
                    Some(pt) => at(*pt),
                    None if top => (self.next_board_x, 0.0),
                    None => origin,
                };
                if top {
                    self.next_board_x = self.next_board_x.max(x + w + BOARD_GAP);
                }
                let clip = match p.get("clip").as_deref() {
                    None | Some("yes") | Some("true") => true,
                    Some("no") | Some("false") => false,
                    Some(other) => {
                        self.err(n.line, format!("clip must be yes or no, not '{other}'"));
                        true
                    }
                };
                let children = n
                    .children
                    .iter()
                    .flat_map(|c| self.node(c, (x, y), (w, h), false))
                    .collect();
                let mut it = Item::new(n, Body::Board { clip, children });
                (it.x, it.y, it.w, it.h) = (x, y, w, h);
                if fill_specs.is_empty() {
                    fill_specs.push("#FFFFFF".into());
                }
                it
            }
            Kind::Group => {
                let children: Vec<Item> = n
                    .children
                    .iter()
                    .flat_map(|c| self.node(c, origin, board, false))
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
                let mut it = Item::new(n, body);
                let (x, y) = at(points[0]);
                (it.x, it.y, it.w, it.h) = (x, y, sizes[0].0, sizes[0].1);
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
                let (x, y) = at(points[0]);
                match self.text(
                    n,
                    &mut p,
                    x,
                    y,
                    sizes.first().copied(),
                    &strs[0],
                    &fill_specs,
                    &flags,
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
            self.repeat(&mut items, &rep, n.line);
        }
        for (key, horizontal) in [("mirror", true), ("mirror-y", false)] {
            let Some(v) = p.get(key) else { continue };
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

        let allowed = allowed_keys(n.kind);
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

    fn repeat(&mut self, items: &mut Vec<Item>, rep: &str, line: usize) {
        let vals: Option<Vec<f64>> = rep.split(',').map(parse_num).collect();
        match vals.as_deref() {
            Some([count, rest @ ..])
                if *count >= 1.0 && rest.len() <= 2 && count.fract() == 0.0 =>
            {
                let dx = rest.first().copied().unwrap_or(0.0);
                let dy = rest.get(1).copied().unwrap_or(0.0);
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

    /// The main of component `name`, compiled at the origin (cached).
    fn component(&mut self, name: &str, line: usize) -> Option<Item> {
        if let Some(c) = self.comp_cache.get(name) {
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
        let mut tmp = node.clone();
        tmp.args.retain(|a| !matches!(a, Arg::Point(..)));
        self.comp_stack.push(name.to_string());
        self.in_component += 1;
        let items = self.node(&tmp, (0.0, 0.0), (0.0, 0.0), false);
        self.in_component -= 1;
        self.comp_stack.pop();
        let main = items.into_iter().next().map(|mut it| {
            it.name = component_names(name).2;
            it.mark_src(name, &mut Vec::new());
            it.link.comp = Some(name.to_string());
            it.link.root = true;
            it.link.main = true;
            it
        });
        self.comp_cache.insert(name.to_string(), main.clone());
        main
    }

    /// A top-level `component` line: its main, placed on the page.
    fn place_component(&mut self, n: &Node) -> Vec<Item> {
        let Some(mut it) = self.component(&n.name, n.line) else {
            return vec![];
        };
        let at = n.args.iter().find_map(|a| match a {
            Arg::Point(x, y) => Some((*x, *y)),
            _ => None,
        });
        let (x, y) = at.unwrap_or((self.next_board_x, 0.0));
        self.next_board_x = self.next_board_x.max(x + it.w + BOARD_GAP);
        it.translate(x, y);
        vec![it]
    }

    fn use_node(&mut self, n: &Node, origin: P) -> Vec<Item> {
        let line = n.line;
        let at = match n.args.as_slice() {
            [Arg::Point(x, y)] => (origin.0 + x, origin.1 + y),
            _ => {
                self.err(line, format!("usage: {}", usage(Kind::Use)));
                return vec![];
            }
        };
        let Some(mut it) = self.component(&n.name, line) else {
            return vec![];
        };
        it.relink(&n.name, &mut Vec::new());
        it.link.comp = Some(n.name.clone());
        it.link.root = self.in_component == 0;
        it.translate(at.0 - it.x, at.1 - it.y);
        let mut repeat = None;
        for (k, v) in &n.props {
            match k.as_str() {
                "name" => it.name = v.clone(),
                "repeat" => repeat = Some(v.clone()),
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
        let mut items = vec![it];
        if let Some(r) = repeat {
            self.repeat(&mut items, &r, line);
        }
        items
    }

    fn no_child(&mut self, it: &Item, comp: &str, target: &str, line: usize) {
        let mut names = Vec::new();
        it.descendant_names(&mut names);
        names.dedup();
        self.err(
            line,
            format!(
                "component '{comp}' has no shape named '{target}' (it has: {})",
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
        x: f64,
        y: f64,
        size: Option<P>,
        content: &str,
        colors: &[String],
        flags: &[String],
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
            let styles = n.props.iter().rev().find(|(k, _)| k == "style").map(|(_, v)| v.clone());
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
        let (grow, w, h) = match (size, fixed_w) {
            (Some(_), Some(_)) => {
                self.err(
                    line,
                    "give either WxH (fixed box) or w= (auto height), not both",
                );
                return None;
            }
            (Some((w, h)), None) => ("fixed", w, h),
            (None, Some(w)) => match parse_num(&w).filter(|v| *v > 0.0) {
                Some(w) => ("auto-height", w, 0.0),
                None => {
                    self.err(line, format!("w must be a positive number, not '{w}'"));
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
}

fn component_id(file_id: &str, name: &str) -> String {
    make_id(&format!("{file_id}|component|{name}"))
}

impl Emitter<'_> {
    fn emit(&mut self, it: &Item, parent: &str, frame: &str, index: usize, prefix: &str) -> String {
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
            let (path, name, _) = component_names(c);
            self.components.push(json!({
                "id": component_id(self.file_id, c), "name": name, "path": path,
                "mainInstanceId": id, "mainInstancePage": self.page_id,
            }));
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
        match &it.body {
            Body::Board { clip, children } => {
                m.insert("hideFillOnExport".into(), json!(false));
                if !clip {
                    m.insert("showContent".into(), json!(true));
                }
                let ids: Vec<Value> = children
                    .iter()
                    .enumerate()
                    .map(|(i, c)| json!(self.emit(c, &id, &id, i, &path)))
                    .collect();
                m.insert("shapes".into(), Value::Array(ids));
            }
            Body::Group { children } => {
                let ids: Vec<Value> = children
                    .iter()
                    .enumerate()
                    .map(|(i, c)| json!(self.emit(c, &id, frame, i, &path)))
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
        comp_cache: HashMap::new(),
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
                    c.node(n, (0.0, 0.0), (0.0, 0.0), true)
                }
            })
            .collect();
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
        };
        let top: Vec<Value> = items
            .iter()
            .enumerate()
            .map(|(i, it)| json!(em.emit(it, ROOT_ID, ROOT_ID, i, "")))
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
        return Err(c.errors);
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
        return Err(c.errors);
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
        let Err(e) = build("board B 300x100\n  text T 10,10 150 \"Hi\"\n") else { panic!() };
        assert!(e[0].msg.contains("use w=150 to wrap"), "{}", e[0].msg);
        let Err(e) = build("board B 300x100\n  rect R 10,10 50 #000\n") else { panic!() };
        assert!(e[0].msg.contains("write it as 50xH"), "{}", e[0].msg);

        let b = build("style s font=Inter\nboard B 300x100\n  text A 10,10 \"A\" font=Inter\n  text B 10,40 \"B\"\n  text C 10,70 \"C\" style=s\n").unwrap();
        let w: Vec<_> = b.notes.iter().filter(|d| d.msg.contains("no font is set")).collect();
        assert_eq!(w.len(), 1);
        assert_eq!((w[0].line, w[0].level), (Some(4), crate::diag::Level::Warning));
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
        let Err(e) = build("tokens Core\n  color color bottle=#4C8C6B\nboard B 100x100\n  rect R 10,10 20x20 bottle\n") else { panic!() };
        assert!(e[0].msg.contains("to use the token, write {color.bottle}"), "{}", e[0].msg);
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

    #[test]
    fn ids_are_stable() {
        let src = "board B 10x10\n  rect R 0,0 5x5\n";
        let a = build(src).unwrap();
        let b = build(src).unwrap();
        assert_eq!(shape(&a, "R")["id"], shape(&b, "R")["id"]);
    }
}

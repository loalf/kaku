//! `kaku describe`: a drawing as text, for a reader who can't look at the
//! image or would rather not. Every layer with its box in the coordinates
//! its .kaku line uses, its text as laid out with the real fonts, its
//! colours, what it sits on and how far it is from that shape's edges, the
//! gap to its nearest neighbours above and to the left, and what it
//! overlaps. Optionally a coarse map of each board, one character per cell.
//!
//! It answers the questions an image is usually rendered for (how wide did
//! the headline come out, is the button centred, are the gaps equal, what
//! covers what) with numbers instead of pixels.

use std::collections::HashMap;
use std::fmt::Write;

use anyhow::Result;

use crate::document::{Document, PageInfo};
use crate::geom::{Rect, fmt_num};
use crate::kaku::Origin;
use crate::kaku::notes::{Annotation, Annotations};
use crate::lint::{self, Item};
use crate::model::{Page, ROOT_ID, Shape};
use crate::render::Resources;

pub struct Options {
    /// Levels of layers to show below the starting ones (0: only them).
    pub depth: Option<usize>,
    /// Draw a map of each board this many characters wide.
    pub map: Option<usize>,
}

/// The legend printed once above the layers.
pub const LEGEND: &str = "\
# NAME KIND X,Y WxH: box in its board's coordinates, as in the .kaku line
# in C lL tT rR bB: C is what it sits on; L T R B are its distances to C's edges (negative: sticks out)
# N below A / N right of B: gap to the nearest shape above it / to its left on the same surface
# texts: \"content\", lines, font size/weight, colour, contrast against what is behind them";

/// The legend's line for a drawing with `note`, `on` or `when` lines.
pub const NOTES_LEGEND: &str = "# note/on/when: what the drawing's lines say about the layer above them (a copy has its component's)";

/// A visible layer: a drawn shape (with an item) or a group.
struct Node<'a> {
    s: &'a Shape,
    depth: usize,
    /// Indices of the nodes above this one in the tree, nearest last.
    ancestors: Vec<usize>,
    /// The item lint collected for it (groups have none).
    item: Option<usize>,
    /// Paint order of the first and last item in its subtree.
    first: usize,
    last: usize,
    /// What is seen: outline bounds, measured text, groups' contents.
    bbox: Rect,
    /// The item it sits on, if any (see `container`).
    on: Option<usize>,
}

struct Describer<'a> {
    page: &'a Page,
    items: Vec<Item<'a>>,
    nodes: Vec<Node<'a>>,
    origins: &'a HashMap<String, Origin>,
    /// Shape id -> the variant it is the main of, or a copy of.
    variants: &'a HashMap<String, String>,
}

/// Round to a tenth and print compactly (`12`, `12.5`, `-3`).
fn n(v: f64) -> String {
    fmt_num((v * 10.0).round() / 10.0)
}

fn contains(outer: &Rect, inner: &Rect) -> bool {
    inner.x >= outer.x - 0.5
        && inner.y >= outer.y - 0.5
        && inner.x2() <= outer.x2() + 0.5
        && inner.y2() <= outer.y2() + 0.5
}

/// Within a pixel of each other on every side.
fn near(a: &Rect, b: &Rect) -> bool {
    (a.x - b.x).abs() <= 1.0
        && (a.y - b.y).abs() <= 1.0
        && (a.x2() - b.x2()).abs() <= 1.0
        && (a.y2() - b.y2()).abs() <= 1.0
}

fn overlap_1d(a0: f64, a1: f64, b0: f64, b1: f64) -> f64 {
    a1.min(b1) - a0.max(b0)
}

/// `#RRGGBB`, with `@alpha` below 1.
fn colour(hex: &str, alpha: Option<f64>) -> String {
    let hex = hex.to_uppercase();
    match alpha {
        Some(a) if a < 0.999 => format!("{hex}@{}", fmt_num((a * 100.0).round() / 100.0)),
        _ => hex,
    }
}

/// The first leaf of a text's content tree: its font, size, weight, colour.
fn text_leaf(s: &Shape) -> Option<&serde_json::Value> {
    fn first(v: &serde_json::Value) -> Option<&serde_json::Value> {
        if v.get("text").is_some() {
            return Some(v);
        }
        v.get("children")?.as_array()?.iter().find_map(first)
    }
    first(&s.content)
}

fn json_str(v: Option<&serde_json::Value>) -> Option<String> {
    let v = v?;
    v.as_str()
        .map(|s| s.trim_end_matches("px").to_string())
        .or_else(|| v.as_f64().map(fmt_num))
}

fn shorten(text: &str, max: usize) -> String {
    let flat = text.replace('\n', "\\n");
    if flat.chars().count() <= max {
        flat
    } else {
        let cut: String = flat.chars().take(max - 1).collect();
        format!("{}…", cut.trim_end())
    }
}

impl<'a> Describer<'a> {
    fn new(
        page: &'a Page,
        res: &'a dyn Resources,
        origins: &'a HashMap<String, Origin>,
        variants: &'a HashMap<String, String>,
    ) -> Self {
        let items = lint::collect_items(page, res);
        let mut d = Describer {
            variants,
            page,
            items,
            nodes: Vec::new(),
            origins,
        };
        let by_id: HashMap<&str, usize> = d
            .items
            .iter()
            .enumerate()
            .map(|(i, it)| (it.s.id.as_str(), i))
            .collect();
        for s in page.root_shapes() {
            d.walk(s, 0, &mut Vec::new(), &by_id);
        }
        for k in 0..d.nodes.len() {
            d.nodes[k].on = d.container(k);
        }
        d
    }

    /// The box item `i` shows: its outline's bounds, or for a text where
    /// its lines are; but a text whose lines fill its box within a pixel
    /// keeps the box, so distances match the numbers in the .kaku line.
    fn seen_box(&self, i: usize) -> Rect {
        let it = &self.items[i];
        let rotated = it.s.transform.is_some_and(|m| !m.is_identity());
        if it.s.is_text() && !rotated && near(&it.bbox, &it.s.selrect()) {
            it.s.selrect()
        } else {
            it.bbox
        }
    }

    /// Add `s` and its visible subtree; returns its node, if it shows anything.
    fn walk(
        &mut self,
        s: &'a Shape,
        depth: usize,
        ancestors: &mut Vec<usize>,
        by_id: &HashMap<&str, usize>,
    ) -> Option<usize> {
        if s.hidden {
            return None;
        }
        let item = by_id.get(s.id.as_str()).copied();
        let k = self.nodes.len();
        self.nodes.push(Node {
            s,
            depth,
            ancestors: ancestors.clone(),
            item,
            first: item.unwrap_or(usize::MAX),
            last: item.unwrap_or(0),
            bbox: item.map(|i| self.seen_box(i)).unwrap_or_default(),
            on: None,
        });
        ancestors.push(k);
        let mut kids = Vec::new();
        for c in self.page.children(&s.id) {
            if let Some(ck) = self.walk(c, depth + 1, ancestors, by_id) {
                kids.push(ck);
            }
        }
        ancestors.pop();
        let (mut first, mut last) = (self.nodes[k].first, self.nodes[k].last);
        for &c in &kids {
            first = first.min(self.nodes[c].first);
            last = last.max(self.nodes[c].last);
        }
        if item.is_none() {
            let Some(b) = Rect::join(kids.iter().map(|&c| self.nodes[c].bbox)) else {
                // An empty group: nothing to see.
                self.nodes.truncate(k);
                return None;
            };
            self.nodes[k].bbox = b;
        }
        self.nodes[k].first = first;
        self.nodes[k].last = last;
        Some(k)
    }

    fn is_ancestor(&self, a: usize, of: usize) -> bool {
        self.nodes[of].ancestors.contains(&a)
    }

    /// What node `k` sits on: the top-most filled shape painted before it
    /// whose box holds its box, or the nearest board around it. Only shapes
    /// inside the boards around it count.
    fn container(&self, k: usize) -> Option<usize> {
        let node = &self.nodes[k];
        let frames: Vec<&str> = node
            .ancestors
            .iter()
            .map(|&a| self.nodes[a].s)
            .filter(|s| s.is_frame())
            .map(|s| s.id.as_str())
            .collect();
        (0..node.first.min(self.items.len())).rev().find(|&j| {
            let it = &self.items[j];
            let ancestor_board = it.s.is_frame() && frames.contains(&it.s.id.as_str());
            let surface = it.solid
                && it.fill_alpha >= 0.5
                && !it.imported
                && it.board.is_some_and(|b| frames.contains(&b.id.as_str()));
            (ancestor_board || surface) && contains(&it.bbox, &node.bbox)
        })
    }

    /// The top-left corner of the board `s`'s coordinates are relative to.
    fn origin(&self, s: &Shape) -> (f64, f64) {
        s.frame_id
            .as_deref()
            .filter(|id| *id != ROOT_ID && *id != s.id)
            .and_then(|id| self.page.get(id))
            .map(|f| {
                let r = f.selrect();
                (r.x, r.y)
            })
            .unwrap_or((0.0, 0.0))
    }

    fn kind(s: &Shape) -> &'static str {
        if s.is_frame() {
            if s.main_instance {
                "component"
            } else if s.component_id.is_some() {
                "copy"
            } else {
                "board"
            }
        } else {
            match s.kind.as_str() {
                "rect" => "rect",
                "circle" => "ellipse",
                "path" => "path",
                "text" => "text",
                "group" => "group",
                "bool" => "bool",
                "image" => "image",
                "svg-raw" => "svg",
                _ => "shape",
            }
        }
    }

    /// Fill, stroke and opacity, as the .kaku line would write them.
    fn paint(s: &Shape) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(f) = s.fills.iter().rev().find(|f| !f.hidden) {
            let fill = if f.fill_image.is_some() {
                "image fill".to_string()
            } else if f.fill_color_gradient.is_some() {
                "gradient".to_string()
            } else if let Some(c) = &f.fill_color {
                colour(c, f.fill_opacity)
            } else {
                String::new()
            };
            if !fill.is_empty() {
                out.push(fill);
            }
        }
        if let Some(st) = s.strokes.iter().find(|st| !st.hidden && st.width() > 0.0) {
            let c = st
                .stroke_color
                .as_deref()
                .map(|c| colour(c, st.stroke_opacity))
                .unwrap_or_else(|| "gradient".into());
            out.push(format!("stroke={c}/{}", n(st.width())));
        }
        if let Some(o) = s.opacity.filter(|o| *o < 0.999) {
            out.push(format!("opacity={}", fmt_num((o * 100.0).round() / 100.0)));
        }
        out
    }

    fn text_facts(&self, i: usize) -> Vec<String> {
        let it = &self.items[i];
        let s = it.s;
        let mut out = vec![format!("\"{}\"", shorten(&it.text, 40))];
        let mut ys: Vec<i64> = it.glyphs.iter().map(|g| g.y.round() as i64).collect();
        ys.sort();
        ys.dedup();
        if ys.len() != 1 {
            out.push(format!("{} lines", ys.len()));
        }
        if let Some(leaf) = text_leaf(s) {
            let family = json_str(leaf.get("fontFamily")).unwrap_or_default();
            let size = json_str(leaf.get("fontSize")).unwrap_or_else(|| "14".into());
            let weight = json_str(leaf.get("fontWeight")).unwrap_or_else(|| "400".into());
            let mut font = format!("{family} {size}/{weight}").trim().to_string();
            if let Some(c) = leaf
                .get("fills")
                .and_then(|f| f.as_array())
                .and_then(|f| f.first())
                .and_then(|f| f.get("fillColor"))
                .and_then(|c| c.as_str())
            {
                let a = leaf
                    .get("fills")
                    .and_then(|f| f.get(0))
                    .and_then(|f| f.get("fillOpacity"))
                    .and_then(|v| v.as_f64());
                font.push(' ');
                font.push_str(&colour(c, a));
            }
            out.push(font);
        }
        for (family, chars) in &it.fallbacks {
            out.push(match family {
                Some(f) => format!("{chars} in {f}"),
                None => format!("{chars} in NO FONT"),
            });
        }
        if let Some(c) = lint::text_contrast(self.page, &self.items, i) {
            let low = if c.ratio < c.needed {
                format!(" LOW, needs {}", fmt_num(c.needed))
            } else {
                String::new()
            };
            out.push(format!(
                "contrast {}:1 on {}{low}",
                lint::fmt_ratio(c.ratio, c.needed),
                c.backdrop
            ));
        }
        out
    }

    /// Where node `k` is on what it sits on, and next to what.
    fn relations(&self, k: usize) -> Vec<String> {
        let node = &self.nodes[k];
        let b = node.bbox;
        let mut out = Vec::new();
        let Some(on) = node.on else {
            return out;
        };
        let c = self.items[on].bbox;
        let (l, t, r, bt) = (b.x - c.x, b.y - c.y, c.x2() - b.x2(), c.y2() - b.y2());
        let mut rel = format!(
            "in {} l{} t{} r{} b{}",
            self.items[on].s.name,
            n(l),
            n(t),
            n(r),
            n(bt)
        );
        let cx = l > 0.5 && (l - r).abs() <= 0.5;
        let cy = t > 0.5 && (t - bt).abs() <= 0.5;
        match (cx, cy) {
            (true, true) => rel.push_str(" centred"),
            (true, false) => rel.push_str(" centred-x"),
            (false, true) => rel.push_str(" centred-y"),
            _ => {}
        }
        out.push(rel);

        // Neighbours on the same surface: not this node's own ancestors or
        // descendants.
        let peers = (0..self.nodes.len()).filter(|&m| {
            m != k
                && self.nodes[m].on == node.on
                && !self.is_ancestor(m, k)
                && !self.is_ancestor(k, m)
        });
        // Prefer drawn shapes to the groups around them on ties.
        let better = |m: usize, best: Option<(f64, usize)>, v: f64| match best {
            None => true,
            Some((bv, bm)) => {
                v > bv + 0.01
                    || ((v - bv).abs() <= 0.01
                        && self.nodes[m].item.is_some()
                        && self.nodes[bm].item.is_none())
            }
        };
        // The nearest edge so far, and whose it is.
        let mut above: Option<(f64, usize)> = None;
        let mut left: Option<(f64, usize)> = None;
        let mut overlaps: Vec<usize> = Vec::new();
        for m in peers {
            let o = self.nodes[m].bbox;
            let ox = overlap_1d(b.x, b.x2(), o.x, o.x2());
            let oy = overlap_1d(b.y, b.y2(), o.y, o.y2());
            if ox > 0.5 && oy > 0.5 {
                // Report each overlap once, on the one painted later.
                if self.nodes[m].first < node.first {
                    overlaps.push(m);
                }
                continue;
            }
            if ox > 0.5 && o.y2() <= b.y + 0.5 && better(m, above, o.y2()) {
                above = Some((o.y2(), m));
            }
            if oy > 0.5 && o.x2() <= b.x + 0.5 && better(m, left, o.x2()) {
                left = Some((o.x2(), m));
            }
        }
        if let Some((y2, m)) = above {
            out.push(format!("{} below {}", n(b.y - y2), self.nodes[m].s.name));
        }
        if let Some((x2, m)) = left {
            out.push(format!("{} right of {}", n(b.x - x2), self.nodes[m].s.name));
        }
        // Groups that hold a shape overlapping this one are noise: keep the
        // drawn shapes, and groups only when nothing inside them is listed.
        let listed: Vec<usize> = overlaps
            .iter()
            .copied()
            .filter(|&m| {
                self.nodes[m].item.is_some() || !overlaps.iter().any(|&o| self.is_ancestor(m, o))
            })
            .collect();
        if !listed.is_empty() {
            let names: Vec<&str> = listed
                .iter()
                .take(3)
                .map(|&m| self.nodes[m].s.name.as_str())
                .collect();
            let more = if listed.len() > 3 {
                format!(" +{}", listed.len() - 3)
            } else {
                String::new()
            };
            out.push(format!("overlaps {}{more}", names.join(", ")));
        }
        out
    }

    fn line(&self, k: usize, base_depth: usize) -> String {
        let node = &self.nodes[k];
        let s = node.s;
        let indent = "  ".repeat(node.depth - base_depth);
        let (ox, oy) = self.origin(s);
        let kind = Self::kind(s);
        let mut parts: Vec<String> = Vec::new();
        let rotated = s.transform.is_some_and(|m| !m.is_identity());
        let shown = if s.is_group() || rotated {
            node.bbox
        } else {
            s.selrect()
        };
        let top_level = s.is_frame() && node.ancestors.is_empty();
        let at = if top_level {
            format!(
                "{}x{} at {},{}",
                n(shown.width),
                n(shown.height),
                n(shown.x),
                n(shown.y)
            )
        } else {
            format!(
                "{},{} {}x{}",
                n(shown.x - ox),
                n(shown.y - oy),
                n(shown.width),
                n(shown.height)
            )
        };
        parts.push(format!("{indent}{} {kind} {at}", s.name));
        // A variant's main, or a copy of one: which variant.
        if s.component_id.is_some()
            && let Some(v) = self.variants.get(&s.id)
        {
            parts.push(format!("variant {v}"));
        }
        if rotated {
            parts.push("rotated (box shown is its bounds)".into());
        }
        if let Some(i) = node.item {
            if s.is_text() {
                parts.extend(self.text_facts(i));
                // Where the lines of text are, when that isn't the box.
                let t = self.items[i].bbox;
                if !near(&t, &s.selrect()) {
                    parts.push(format!(
                        "text at {},{} {}x{}",
                        n(t.x - ox),
                        n(t.y - oy),
                        n(t.width),
                        n(t.height)
                    ));
                }
            } else {
                parts.extend(Self::paint(s));
            }
        }
        if s.is_frame() {
            // How the content sits in the board: empty margins show here.
            let kids: Vec<Rect> = (k + 1..self.nodes.len())
                .filter(|&m| self.nodes[m].ancestors.last() == Some(&k))
                .map(|m| self.nodes[m].bbox)
                .collect();
            if let Some(c) = Rect::join(kids) {
                let r = s.selrect();
                parts.push(format!(
                    "content l{} t{} r{} b{}",
                    n(c.x - r.x),
                    n(c.y - r.y),
                    n(r.x2() - c.x2()),
                    n(r.y2() - c.y2())
                ));
            }
        }
        parts.extend(self.relations(k));
        if let Some(o) = self.origins.get(&s.id) {
            parts.push(format!("({})", o.place()));
        }
        parts.join("  ")
    }

    /// The tree below (and including) the nodes `roots`, `depth` levels deep.
    fn tree(
        &self,
        roots: &[usize],
        depth: Option<usize>,
        annotations: &Annotations,
        out: &mut String,
    ) {
        for &r in roots {
            let base = self.nodes[r].depth;
            let mut k = r;
            let end = self.subtree_end(r);
            while k < end {
                let d = self.nodes[k].depth - base;
                if depth.is_some_and(|max| d > max) {
                    k += 1;
                    continue;
                }
                let _ = writeln!(out, "{}", self.line(k, base));
                let id = &self.nodes[k].s.id;
                if let Some(flow) = annotations.screen(id).and_then(|s| s.start.as_ref()) {
                    let _ = writeln!(
                        out,
                        "{}  start={}: the flow starts here",
                        "  ".repeat(d),
                        crate::kaku::notes::quote(flow)
                    );
                }
                for a in annotations.of(id) {
                    let _ = writeln!(out, "{}  {}", "  ".repeat(d), annotation_line(a));
                }
                if depth == Some(d) {
                    let hidden = self.subtree_end(k) - k - 1;
                    if hidden > 0 {
                        let _ = writeln!(
                            out,
                            "{}  … {hidden} more layer{} inside",
                            "  ".repeat(d),
                            if hidden == 1 { "" } else { "s" }
                        );
                    }
                }
                k += 1;
            }
        }
    }

    /// One past the last node of `k`'s subtree (nodes are in tree order).
    fn subtree_end(&self, k: usize) -> usize {
        (k + 1..self.nodes.len())
            .find(|&m| !self.is_ancestor(k, m))
            .unwrap_or(self.nodes.len())
    }

    /// A map of node `k` (a board, usually), `cols` characters wide, each
    /// cell showing the top-most shape there; texts and small shapes win
    /// over what they sit on so they don't vanish between cell centres.
    fn map(&self, k: usize, cols: usize, out: &mut String) {
        const KEYS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        let node = &self.nodes[k];
        let area = node.bbox;
        if area.width <= 0.0 || area.height <= 0.0 {
            return;
        }
        let cols = cols.max(8);
        let cw = area.width / cols as f64;
        // Character cells are about twice as tall as they are wide.
        let ch = cw * 2.0;
        let rows = ((area.height / ch).ceil() as usize).max(1);
        let (first, last) = (
            node.first,
            node.last.min(self.items.len().saturating_sub(1)),
        );
        let range: Vec<usize> = (first..=last)
            .filter(|&i| {
                let it = &self.items[i];
                Some(i) != node.item
                    && !it.masked
                    && (it.s.is_text()
                        || it.fill_alpha > 0.05
                        || it.s.strokes.iter().any(|st| !st.hidden && st.width() > 0.0))
            })
            .collect();
        let mut keys: HashMap<usize, char> = HashMap::new();
        let mut legend: Vec<(char, usize)> = Vec::new();
        let mut grid = String::new();
        for row in 0..rows {
            let mut line = String::new();
            for col in 0..cols {
                let cell = Rect::new(area.x + col as f64 * cw, area.y + row as f64 * ch, cw, ch);
                let c = cell.center();
                let small = |r: &Rect| r.width <= cw * 1.5 && r.height <= ch * 1.5;
                let hit = range
                    .iter()
                    .rev()
                    .find(|&&i| {
                        let it = &self.items[i];
                        (it.s.is_text() || small(&it.bbox))
                            && lint::intersection(&it.bbox, &cell).is_some()
                    })
                    .or_else(|| {
                        range.iter().rev().find(|&&i| {
                            let it = &self.items[i];
                            if !lint::intersection(&it.bbox, &cell).is_some() {
                                return false;
                            }
                            if it.solid {
                                lint::inside([c.x, c.y], &it.outline)
                            } else {
                                // A line or an outline: near the stroke.
                                it.outline.iter().flatten().any(|p| {
                                    (p[0] - c.x).abs() <= cw && (p[1] - c.y).abs() <= ch / 2.0
                                })
                            }
                        })
                    });
                let ch = match hit {
                    None => '.',
                    Some(&i) => *keys.entry(i).or_insert_with(|| {
                        let key = KEYS.chars().nth(legend.len()).unwrap_or('+');
                        legend.push((key, i));
                        key
                    }),
                };
                line.push(ch);
            }
            grid.push_str(line.trim_end());
            grid.push('\n');
        }
        let _ = writeln!(
            out,
            "map of {} ({cols}x{rows}, a cell is {}x{}; . is the {} itself):",
            node.s.name,
            n(cw),
            n(ch),
            Self::kind(node.s)
        );
        out.push_str(&grid);
        let prefix = format!("{}/", self.items[node.item.unwrap_or(first)].path);
        let names: Vec<String> = legend
            .iter()
            .map(|(key, i)| {
                let p = &self.items[*i].path;
                format!("{key}={}", p.strip_prefix(&prefix).unwrap_or(p))
            })
            .collect();
        // A few entries per line, so the legend stays readable.
        for chunk in names.chunks(6) {
            let _ = writeln!(out, "  {}", chunk.join("  "));
        }
    }
}

/// Describe `page`, or only the layer `root` on it, into `out`.
/// Shape id -> the variant (its property values) that the shape is the main
/// of, or a copy of: copies point at their main through `shapeRef`, maybe on
/// another page, and maybe through the copy in another component's main.
pub fn variants(pages: &[Page]) -> HashMap<String, String> {
    let shapes: HashMap<&str, &crate::model::Shape> = pages
        .iter()
        .flat_map(|p| p.objects.values())
        .map(|s| (s.id.as_str(), s))
        .collect();
    let mut out = HashMap::new();
    for (&id, &s) in &shapes {
        let mut cur = s;
        for _ in 0..32 {
            if let Some(v) = &cur.variant_name {
                out.insert(id.to_string(), v.clone());
                break;
            }
            match cur.shape_ref.as_deref().and_then(|r| shapes.get(r)) {
                Some(next) => cur = next,
                None => break,
            }
        }
    }
    out
}

/// The pages `describe` looks at, and the layer to find on them. As when
/// rendering, a page id or name given to `-n` (without `--page`) selects
/// that whole page.
pub fn scope<'a, 's>(
    doc: &'a Document,
    page: Option<&str>,
    node: Option<&'s str>,
) -> Result<(Vec<&'a PageInfo>, Option<&'s str>)> {
    if page.is_none()
        && let Some(sel) = node
        && let Ok(info) = doc.find_page(sel)
    {
        return Ok((vec![info], None));
    }
    let pages = match page {
        Some(sel) => vec![doc.find_page(sel)?],
        None => doc.pages().collect(),
    };
    Ok((pages, node))
}

/// A `note`, `on` or `when` line as `describe` shows it: as written, and
/// where.
pub fn annotation_line(a: &Annotation) -> String {
    format!("{}  ({})", a.source(), a.place())
}

#[allow(clippy::too_many_arguments)]
pub fn describe(
    page: &Page,
    root: Option<&str>,
    origins: &HashMap<String, Origin>,
    annotations: &Annotations,
    variants: &HashMap<String, String>,
    res: &dyn Resources,
    opts: &Options,
    out: &mut String,
) {
    if root.is_none() {
        for a in annotations.pages.get(&page.id).into_iter().flatten() {
            let _ = writeln!(out, "{}", annotation_line(a));
        }
    }
    let d = Describer::new(page, res, origins, variants);
    let roots: Vec<usize> = match root {
        Some(id) => d
            .nodes
            .iter()
            .position(|nd| nd.s.id == id)
            .into_iter()
            .collect(),
        None => (0..d.nodes.len())
            .filter(|&k| d.nodes[k].depth == 0)
            .collect(),
    };
    d.tree(&roots, opts.depth, annotations, out);
    if let Some(cols) = opts.map {
        for &r in &roots {
            if d.nodes[r].item.is_some() {
                out.push('\n');
                d.map(r, cols, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kaku::tests_support::{FakeRes, build};

    fn describe_src(src: &str, opts: Options) -> String {
        let mut built = build(src).unwrap_or_else(|e| panic!("{e:?}"));
        let origins = std::mem::take(&mut built.origins);
        let annotations = std::mem::take(&mut built.annotations);
        let doc = built.into_document();
        let info = doc.pages().next().unwrap();
        let page = doc.load_page(info).unwrap();
        let mut out = String::new();
        describe(
            &page,
            None,
            &origins,
            &annotations,
            &HashMap::new(),
            &FakeRes,
            &opts,
            &mut out,
        );
        out
    }

    const CARD: &str = "\
board Home 400x300 white
  rect Card 40,40 320x200 #EEEEEE r=12
  text Title 56,56 \"Hello\" #111111 size=20
  text Body 56,96 w=200 \"Some words that wrap onto more lines\" #555555 size=14
  rect Button 140,180 120x40 #0055CC r=8
  text Label 140,180 120x40 \"Go\" white align=center valign=center
board Other 200x100 500,0
  rect A 10,10 50x50 #FF0000
  rect B 40,40 50x50 #0000FF
";

    #[test]
    fn describes_boxes_surfaces_and_gaps() {
        let out = describe_src(
            CARD,
            Options {
                depth: None,
                map: None,
            },
        );
        let line = |name: &str| {
            out.lines()
                .find(|l| l.trim_start().starts_with(&format!("{name} ")))
                .unwrap_or_else(|| panic!("no line for {name} in\n{out}"))
                .to_string()
        };
        assert!(line("Home").contains("board 400x300 at 0,0"), "{out}");
        assert!(line("Home").contains("content l40 t40 r40 b60"), "{out}");
        let card = line("Card");
        assert!(card.contains("rect 40,40 320x200  #EEEEEE"), "{card}");
        assert!(card.contains("in Home l40 t40 r40 b60 centred-x"), "{card}");
        // Texts sit on the card, with measured sizes (FakeRes: 0.5em a letter).
        let title = line("Title");
        assert!(title.contains("\"Hello\""), "{title}");
        assert!(title.contains("in Card l16 t"), "{title}");
        assert!(line("Body").contains("lines"), "{}", line("Body"));
        assert!(line("Body").contains("below Title"), "{}", line("Body"));
        // The button is centred on the card; its label sits on the button.
        assert!(line("Button").contains("centred-x"), "{}", line("Button"));
        let label = line("Label");
        assert!(label.contains("in Button"), "{label}");
        assert!(label.contains("contrast"), "{label}");
        assert!(label.contains("text at"), "{label}");
        // The other board's shapes overlap; the later one says so.
        assert!(line("B").contains("overlaps A"), "{}", line("B"));
        assert!(!line("A").contains("overlaps"), "{}", line("A"));
        assert!(line("Other").contains("at 500,0"), "{out}");
        assert!(line("Title").contains("(line 3)"), "{}", line("Title"));
    }

    #[test]
    fn limits_depth_and_draws_a_map() {
        let out = describe_src(
            CARD,
            Options {
                depth: Some(0),
                map: Some(20),
            },
        );
        assert!(out.contains("… 5 more layers inside"), "{out}");
        assert!(!out.contains("Title text"), "{out}");
        assert!(out.contains("map of Home (20x8"), "{out}");
        assert!(out.contains("=Card"), "{out}");
        assert!(out.contains("=Label") || out.contains("=Button"), "{out}");
    }

    #[test]
    fn describe_node_can_be_a_page() {
        let built = build(
            "page Screens\nboard Home 100x100\n  rect Card 0,0 50x50\npage Components\ncomponent Card 50x50\n  rect Box 0,0 10x10\n",
        )
        .unwrap();
        let doc = built.into_document();
        let names = |pages: &[&PageInfo]| pages.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        // A page name selects the page, and no layer.
        let (pages, node) = scope(&doc, None, Some("Components")).unwrap();
        assert_eq!(names(&pages), ["Components"]);
        assert_eq!(node, None);
        // Any other name is a layer, looked for on every page.
        let (pages, node) = scope(&doc, None, Some("Home/Card")).unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(node, Some("Home/Card"));
        // With --page, -n is a layer on that page, even if a page has its name.
        let (pages, node) = scope(&doc, Some("Screens"), Some("Components")).unwrap();
        assert_eq!(names(&pages), ["Screens"]);
        assert_eq!(node, Some("Components"));
    }
}

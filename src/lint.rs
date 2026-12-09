//! Checks for likely mistakes in a drawing: shapes sticking out of the shape
//! they sit on, shapes clipped by their board or hidden behind others,
//! overflowing text, low text contrast, shapes crossing text, text running
//! into other text, invisible shapes, and near misses in alignment.
//!
//! Works on any loaded page; for pages built from .kaku the findings point
//! back at source lines.

use std::collections::{HashMap, HashSet};

use anyhow::Result;

use crate::diag::{self, Diag, Level};
use crate::document::Document;
use crate::fonts::RunFont;
use crate::geom::{Point, Rect, fmt_num};
use crate::kaku::Origin;
use crate::model::{Fill, Page, ROOT_ID, Shape};
use crate::open::{self, Input, Opened, Res};
use crate::picture::DEFAULT_PAGE_BACKGROUND;
use crate::render::{self, Resources, boolean, layout, path};

type Poly = Vec<Vec<[f64; 2]>>;

/// A drawable shape in paint order (bottom first).
pub(crate) struct Item<'a> {
    pub(crate) s: &'a Shape,
    pub(crate) path: String,
    /// Nearest ancestor board that clips its content.
    pub(crate) clip: Option<&'a Shape>,
    /// Nearest ancestor board (clipping or not).
    pub(crate) board: Option<&'a Shape>,
    pub(crate) ancestors: Vec<&'a str>,
    pub(crate) bbox: Rect,
    pub(crate) outline: Poly,
    /// Text only: where the letters are on each line.
    pub(crate) glyphs: Vec<Rect>,
    /// Text only: the words it shows.
    pub(crate) text: String,
    /// Text only: characters its fonts lack, with the fallback family that
    /// draws them or `None` when no font has them.
    pub(crate) fallbacks: Vec<(Option<String>, String)>,
    /// Closed outline with a fill: something other shapes can sit on.
    pub(crate) solid: bool,
    /// Effective alpha of the top-most visible fill (0 when none).
    pub(crate) fill_alpha: f64,
    /// Solid colour of the top-most fill, if it is a plain colour.
    pub(crate) fill_rgb: Option<[f64; 3]>,
    /// Inside a masked group, so overflowing content is expected.
    pub(crate) masked: bool,
    /// Imported SVG content (reproduces outside artwork as-is).
    pub(crate) imported: bool,
}

pub(crate) fn parse_rgb(hex: &str) -> Option<[f64; 3]> {
    let h = hex.trim().trim_start_matches('#');
    let h: String = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => h[..6].to_string(),
        _ => return None,
    };
    let v = |i: usize| {
        u8::from_str_radix(&h[i..i + 2], 16)
            .ok()
            .map(|b| b as f64 / 255.0)
    };
    Some([v(0)?, v(2)?, v(4)?])
}

fn luminance(c: [f64; 3]) -> f64 {
    let ch = |v: f64| {
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])
}

pub(crate) fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn blend(fg: [f64; 3], alpha: f64, bg: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| fg[i] * alpha + bg[i] * (1.0 - alpha))
}

fn visible_fills(fills: &[Fill]) -> impl Iterator<Item = &Fill> {
    fills.iter().filter(|f| !f.hidden)
}

fn top_fill(fills: &[Fill], opacity: f64) -> (f64, Option<[f64; 3]>) {
    let alpha = visible_fills(fills)
        .map(|f| f.fill_opacity.unwrap_or(1.0))
        .fold(0.0, f64::max)
        * opacity;
    let rgb = visible_fills(fills).next().and_then(|f| {
        if f.fill_color_gradient.is_some() || f.fill_image.is_some() {
            None
        } else {
            f.fill_color.as_deref().and_then(parse_rgb)
        }
    });
    (alpha, rgb)
}

fn bounds_of(poly: &Poly) -> Option<Rect> {
    let pts: Vec<Point> = poly
        .iter()
        .flatten()
        .map(|p| Point::new(p[0], p[1]))
        .collect();
    Rect::from_points(&pts)
}

/// The side of `board` that `r` reaches furthest past, by more than 1px.
fn overrun(r: &Rect, board: &Rect) -> Option<(f64, &'static str)> {
    [
        (board.x - r.x, "left"),
        (r.x2() - board.x2(), "right"),
        (board.y - r.y, "top"),
        (r.y2() - board.y2(), "bottom"),
    ]
    .into_iter()
    .filter(|(d, _)| *d > 1.0)
    .max_by(|a, b| a.0.total_cmp(&b.0))
}

/// The complementary error function, to within 1.5e-7 (Abramowitz and
/// Stegun 7.1.26).
fn erfc(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let poly = t
        * (0.254829592
            + t * (-0.284496736 + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
    let e = poly * (-x * x).exp();
    if x >= 0.0 { e } else { 2.0 - e }
}

/// The area where a drop shadow is dark enough that cutting it off leaves a
/// visible edge: where it covers at least 5% of what is behind it. The cut
/// shows where the shadow reaches past the shape, not under it. A hard
/// shadow counts in full; a blurred one is at most half as dark past the
/// shape's edge and fades from there, so only its darker part counts, and
/// a faint one does not count at all.
fn shadow_rect(bbox: &Rect, sh: &crate::model::Shadow) -> Option<Rect> {
    const VISIBLE: f64 = 0.05;
    if sh.style() != "drop-shadow" {
        return None;
    }
    let alpha = sh.color.as_ref().map_or(0.2, |c| c.opacity.unwrap_or(1.0));
    // Rendered as a Gaussian blur with a standard deviation of blur/2; d
    // past the edge of a straight side its alpha is
    // alpha/2 * erfc(d / (sigma * sqrt 2)).
    let sigma = sh.blur.max(0.0) / 2.0;
    let fade = if sigma == 0.0 {
        if alpha < VISIBLE {
            return None;
        }
        0.0
    } else {
        if alpha / 2.0 < VISIBLE {
            return None;
        }
        let at = |d: f64| alpha / 2.0 * erfc(d / (sigma * std::f64::consts::SQRT_2));
        let (mut lo, mut hi) = (0.0, 4.0 * sigma);
        for _ in 0..40 {
            let mid = (lo + hi) / 2.0;
            if at(mid) >= VISIBLE {
                lo = mid
            } else {
                hi = mid
            }
        }
        lo
    };
    let grow = sh.spread + fade;
    let r = Rect::new(
        bbox.x + sh.offset_x - grow,
        bbox.y + sh.offset_y - grow,
        bbox.width + 2.0 * grow,
        bbox.height + 2.0 * grow,
    );
    (r.width > 0.0 && r.height > 0.0).then_some(r)
}

fn intersects(a: &Rect, b: &Rect) -> bool {
    a.x < b.x2() && b.x < a.x2() && a.y < b.y2() && b.y < a.y2()
}

pub(crate) fn intersection(a: &Rect, b: &Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (x2, y2) = (a.x2().min(b.x2()), a.y2().min(b.y2()));
    (x2 > x && y2 > y).then(|| Rect::new(x, y, x2 - x, y2 - y))
}

pub(crate) fn inside(p: [f64; 2], poly: &Poly) -> bool {
    let mut c = false;
    for ring in poly {
        let n = ring.len();
        if n < 3 {
            continue;
        }
        let mut j = n - 1;
        for i in 0..n {
            let (a, b) = (ring[i], ring[j]);
            if (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
            {
                c = !c;
            }
            j = i;
        }
    }
    c
}

fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (qx, qy) = (a[0] + t * dx, a[1] + t * dy);
    ((p[0] - qx).powi(2) + (p[1] - qy).powi(2)).sqrt()
}

fn boundary_dist(p: [f64; 2], poly: &Poly) -> f64 {
    let mut best = f64::MAX;
    for ring in poly {
        for i in 0..ring.len() {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            best = best.min(seg_dist(p, a, b));
        }
    }
    best
}

/// Points along the outline every ~2px.
fn densify(poly: &Poly, closed: bool) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for ring in poly {
        let n = ring.len();
        let segs = if closed { n } else { n.saturating_sub(1) };
        if n == 1 {
            out.push(ring[0]);
        }
        for i in 0..segs {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            let steps = (len / 2.0).ceil().max(1.0) as usize;
            for k in 0..steps {
                let t = k as f64 / steps as f64;
                out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
            }
        }
        if !closed && let Some(last) = ring.last() {
            out.push(*last);
        }
    }
    out
}

fn rect_poly(r: &Rect) -> Poly {
    vec![vec![
        [r.x, r.y],
        [r.x2(), r.y],
        [r.x2(), r.y2()],
        [r.x, r.y2()],
    ]]
}

/// A text laid out once: the boxes of its runs and where the letters are on
/// each line (both in page coordinates), and the words it shows.
struct TextBoxes {
    runs: Vec<Rect>,
    glyphs: Vec<Rect>,
    text: String,
    fallbacks: Vec<(Option<String>, String)>,
}

/// The characters of `runs` their own fonts lack, by the family that draws
/// them instead (`None`: no font has them), each character once.
fn fallbacks(
    runs: &[&crate::model::PositionData],
    res: &dyn Resources,
) -> Vec<(Option<String>, String)> {
    let mut out: Vec<(Option<String>, String)> = Vec::new();
    for r in runs.iter().filter(|r| !r.text.is_ascii()) {
        let family = render::primary_family(r.font_family.as_deref().unwrap_or("sourcesanspro"));
        let weight = r.font_weight.as_deref().unwrap_or("400");
        let style = r.font_style.as_deref().unwrap_or("normal");
        for (font, chars) in res.font_runs(&family, weight, style, &r.text) {
            let family = match font {
                RunFont::Own => continue,
                RunFont::Fallback(f) => Some(f),
                RunFont::Missing => None,
            };
            let i = match out.iter().position(|(f, _)| *f == family) {
                Some(i) => i,
                None => {
                    out.push((family, String::new()));
                    out.len() - 1
                }
            };
            for c in chars.chars().filter(|c| !c.is_whitespace()) {
                if !out[i].1.contains(c) {
                    out[i].1.push(c);
                }
            }
        }
    }
    out.retain(|(_, chars)| !chars.is_empty());
    out
}

/// Glyph bands run from cap height to baseline, leaving out the line's
/// leading and descenders so shapes that merely pass close by don't count as
/// crossing the text.
fn text_boxes(s: &Shape, res: &dyn Resources) -> TextBoxes {
    let laid_out;
    let runs = if s.position_data.is_empty() {
        laid_out = layout::layout(s, res);
        &laid_out
    } else {
        &s.position_data
    };
    let m = s.transform_matrix();
    let runs: Vec<_> = runs.iter().filter(|r| !r.text.trim().is_empty()).collect();
    let glyphs = runs
        .iter()
        .map(|r| {
            let size = r
                .font_size
                .as_deref()
                .and_then(|v| v.trim_end_matches("px").parse::<f64>().ok())
                .unwrap_or(r.height / 1.2);
            let mid = r.y - r.height / 2.0;
            let top = (mid - 0.38 * size).max(r.y - r.height);
            let bottom = (mid + 0.3 * size).min(r.y);
            let dx = (r.width * 0.1).min(2.0);
            Rect::new(r.x + dx, top, r.width - 2.0 * dx, bottom - top).transform(&m)
        })
        .filter(|r| r.width > 0.0 && r.height > 0.0)
        .collect();
    TextBoxes {
        runs: runs
            .iter()
            .map(|r| Rect::new(r.x, r.y - r.height, r.width, r.height).transform(&m))
            .collect(),
        glyphs,
        text: runs
            .iter()
            .map(|r| r.text.trim())
            .collect::<Vec<_>>()
            .join(" "),
        fallbacks: fallbacks(&runs, res),
    }
}

/// The first text leaf's (colour, alpha, size, weight).
pub(crate) fn text_style(s: &Shape) -> Option<([f64; 3], f64, f64, u32)> {
    text_styles(s, false).into_iter().next()
}

/// Whether a text is large by WCAG's measure (24 px, or 18.66 px and
/// bold), every part of it: lint asks it for 3:1 instead of 4.5:1.
pub(crate) fn large_text(s: &Shape) -> bool {
    let mut styles = text_styles(s, true);
    if styles.is_empty() {
        styles.extend(text_style(s));
    }
    !styles.is_empty()
        && styles
            .iter()
            .all(|&(_, _, size, weight)| size >= 24.0 || (size >= 18.66 && weight >= 700))
}

/// Every text leaf's (colour, alpha, size, weight), in order: a text with
/// `[text]{.style}` spans has several. `shown`: only leaves with something
/// other than spaces.
fn text_styles(s: &Shape, shown: bool) -> Vec<([f64; 3], f64, f64, u32)> {
    fn leaves<'v>(v: &'v serde_json::Value, out: &mut Vec<&'v serde_json::Value>) {
        if v.get("text").is_some() {
            out.push(v);
        }
        for c in v
            .get("children")
            .and_then(|c| c.as_array())
            .into_iter()
            .flatten()
        {
            leaves(c, out);
        }
    }
    let num = |v: Option<&serde_json::Value>| -> Option<f64> {
        let v = v?;
        v.as_f64()
            .or_else(|| v.as_str()?.trim_end_matches("px").parse().ok())
    };
    let mut found = Vec::new();
    leaves(&s.content, &mut found);
    if !found.is_empty() {
        return found
            .into_iter()
            .filter(|leaf| {
                !shown
                    || leaf
                        .get("text")
                        .and_then(|t| t.as_str())
                        .is_some_and(|t| !t.trim().is_empty())
            })
            .filter_map(|leaf| {
                let fill = leaf.get("fills")?.as_array()?.first()?;
                let rgb = parse_rgb(fill.get("fillColor")?.as_str()?)?;
                let alpha = fill
                    .get("fillOpacity")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(1.0);
                let size = num(leaf.get("fontSize")).unwrap_or(14.0);
                let weight = num(leaf.get("fontWeight")).unwrap_or(400.0) as u32;
                Some((rgb, alpha, size, weight))
            })
            .collect();
    }
    s.position_data
        .iter()
        .filter(|pd| !shown || !pd.text.trim().is_empty())
        .filter_map(|pd| {
            let fill = pd.fills.first()?;
            let rgb = parse_rgb(fill.fill_color.as_deref()?)?;
            let size = pd
                .font_size
                .as_deref()
                .and_then(|v| v.trim_end_matches("px").parse().ok())
                .unwrap_or(14.0);
            let weight = pd
                .font_weight
                .as_deref()
                .and_then(|v| v.parse().ok())
                .unwrap_or(400);
            Some((rgb, fill.fill_opacity.unwrap_or(1.0), size, weight))
        })
        .collect()
}

/// The font size from which a word alone on a text's last line is reported.
const ORPHAN_SIZE: f64 = 24.0;

/// A contrast ratio to one decimal (`3.9`), or to two, rounded down, when
/// one would hide that it falls short of `needed` (`4.47`, not `4.5`).
pub(crate) fn fmt_ratio(ratio: f64, needed: f64) -> String {
    if ratio < needed && (ratio * 10.0).round() / 10.0 >= needed {
        format!("{:.2}", (ratio * 100.0).floor() / 100.0)
    } else {
        format!("{ratio:.1}")
    }
}

/// How a text stands out from what is behind it.
pub(crate) struct TextContrast {
    pub(crate) ratio: f64,
    /// What WCAG AA asks for at its size: 4.5, or 3 for large text.
    pub(crate) needed: f64,
    /// The name of the shape (or board) behind it.
    pub(crate) backdrop: String,
}

/// The contrast of text item `i` against the solid colour behind its
/// centre: a shape, else its board's fill, else the page's canvas (a
/// component or a board without a fill sits on it, in a design tool and
/// in a render of the page); `None` when it can't be judged (an image or
/// gradient behind it).
pub(crate) fn text_contrast(page: &Page, items: &[Item], i: usize) -> Option<TextContrast> {
    let it = &items[i];
    let s = it.s;
    let mut styles = text_styles(s, true);
    if styles.is_empty() {
        styles.extend(text_style(s));
    }
    if styles.is_empty() {
        return None;
    }
    let center = it.bbox.center();
    let mut backdrop: Option<([f64; 3], String)> = None;
    for b in items[..i].iter().rev() {
        if b.solid && b.fill_alpha >= 0.9 && inside([center.x, center.y], &b.outline) {
            // An image or gradient behind the text: can't judge.
            backdrop = Some((b.fill_rgb?, b.s.name.clone()));
            break;
        }
    }
    let backdrop = match backdrop {
        Some(b) => Some(b),
        None => match it.board {
            // A gradient or image board: can't judge.
            Some(b) if !b.fills.is_empty() => {
                top_fill(&b.fills, 1.0).1.map(|rgb| (rgb, b.name.clone()))
            }
            _ => {
                let canvas = page
                    .background
                    .as_deref()
                    .unwrap_or(DEFAULT_PAGE_BACKGROUND);
                parse_rgb(canvas).map(|rgb| (rgb, "the page canvas".to_string()))
            }
        },
    };
    let (bg, bg_name) = backdrop?;
    // The part of the text that stands out least, against what it needs.
    styles
        .into_iter()
        .map(|(rgb, alpha, size, weight)| {
            let fg = blend(rgb, alpha * s.opacity.unwrap_or(1.0), bg);
            let large = size >= 24.0 || (size >= 18.66 && weight >= 700);
            TextContrast {
                ratio: contrast(fg, bg),
                needed: if large { 3.0 } else { 4.5 },
                backdrop: bg_name.clone(),
            }
        })
        .min_by(|a, b| (a.ratio / a.needed).total_cmp(&(b.ratio / b.needed)))
}

/// Collects the drawable shapes of a page in paint order.
struct Collector<'a> {
    page: &'a Page,
    res: &'a dyn Resources,
    items: Vec<Item<'a>>,
}

impl<'a> Collector<'a> {
    #[allow(clippy::too_many_arguments)]
    fn collect(
        &mut self,
        s: &'a Shape,
        prefix: &str,
        opacity: f64,
        clip: Option<&'a Shape>,
        board: Option<&'a Shape>,
        masked: bool,
        ancestors: &mut Vec<&'a str>,
    ) {
        if s.hidden {
            return;
        }
        let path = if prefix.is_empty() {
            s.name.clone()
        } else {
            format!("{prefix}/{}", s.name)
        };
        let opacity = opacity * s.opacity.unwrap_or(1.0);
        if !s.is_group() {
            let (mut glyphs, mut text, mut fallbacks) = (Vec::new(), String::new(), Vec::new());
            let (outline, bbox) = if s.is_text() {
                let t = text_boxes(s, self.res);
                (glyphs, text, fallbacks) = (t.glyphs, t.text, t.fallbacks);
                let bbox = Rect::join(t.runs).unwrap_or_else(|| s.points_rect());
                (rect_poly(&bbox), bbox)
            } else {
                let mut o = boolean::contours(self.page, s);
                if o.is_empty() {
                    o = rect_poly(&s.points_rect());
                }
                let bbox = bounds_of(&o).unwrap_or_else(|| s.points_rect());
                (o, bbox)
            };
            let closed = !(s.is_path() && path::is_open(&s.content)) && !s.is_text();
            let (fill_alpha, fill_rgb) = top_fill(&s.fills, opacity);
            self.items.push(Item {
                s,
                path: path.clone(),
                clip,
                board,
                ancestors: ancestors.clone(),
                bbox,
                outline,
                glyphs,
                text,
                fallbacks,
                solid: closed && fill_alpha > 0.0,
                fill_alpha,
                fill_rgb,
                masked,
                imported: s.has_svg_attrs || s.is_svg_raw(),
            });
        }
        if s.is_group() || s.is_frame() {
            let (clip, board) = if s.is_frame() {
                (if s.show_content { clip } else { Some(s) }, Some(s))
            } else {
                (clip, board)
            };
            let masked = masked || s.masked_group;
            ancestors.push(&s.id);
            for c in self.page.children(&s.id) {
                self.collect(c, &path, opacity, clip, board, masked, ancestors);
            }
            ancestors.pop();
        }
    }
}

/// The page's drawable shapes in paint order (bottom first), with their
/// outlines, measured text and fills: what lint and `describe` look at.
pub(crate) fn collect_items<'a>(page: &'a Page, res: &'a dyn Resources) -> Vec<Item<'a>> {
    let mut c = Collector {
        page,
        res,
        items: Vec::new(),
    };
    for s in page.root_shapes() {
        c.collect(s, "", 1.0, None, None, false, &mut Vec::new());
    }
    c.items
}

struct Linter<'a> {
    page: &'a Page,
    res: &'a dyn Resources,
    origins: &'a HashMap<String, Origin>,
    items: Vec<Item<'a>>,
    diags: Vec<Diag>,
    /// Components that are variants: names their variant lines change may
    /// repeat inside them.
    variants: &'a HashSet<String>,
}

impl<'a> Linter<'a> {
    fn report(&mut self, s: &Shape, path: &str, level: Level, msg: String) {
        let (line, path, imported) = match self.origins.get(&s.id) {
            Some(o) => (Some(o.line), o.path.clone(), o.imported.clone()),
            None => (None, path.to_string(), None),
        };
        self.diags.push(Diag {
            line,
            level,
            path,
            msg,
            imported,
        });
    }

    fn check_item(&mut self, i: usize) {
        let it = &self.items[i];
        let s = it.s;
        let path = it.path.clone();
        let bbox = it.bbox;
        let mut found: Vec<(Level, String)> = Vec::new();

        // Invisible or degenerate shapes.
        if !s.is_text() && !s.is_frame() {
            let strokes = s
                .strokes
                .iter()
                .any(|st| st.width() > 0.0 && st.stroke_opacity.unwrap_or(1.0) > 0.0);
            // Invisible helper shapes are common in hand-made and imported
            // files; in a .kaku drawing they are usually a forgotten colour.
            let level = if self.origins.contains_key(&s.id) {
                Level::Warning
            } else {
                Level::Hint
            };
            if s.opacity == Some(0.0) {
                found.push((level, "has opacity 0, so it is invisible".into()));
            } else if it.fill_alpha <= 0.001 && !strokes && !s.has_visible_shadows() {
                found.push((level, "has no fill or stroke, so it is invisible".into()));
            }
            let sel = s.selrect();
            if !s.is_path() && (sel.width < 0.5 || sel.height < 0.5) {
                found.push((
                    Level::Warning,
                    format!("is only {}x{} px", fmt_num(sel.width), fmt_num(sel.height)),
                ));
            }
        }

        // How far the stroke reaches outside the outline.
        let open = s.is_path() && path::is_open(&s.content);
        let stroke_ext = s
            .strokes
            .iter()
            .filter(|st| st.width() > 0.0 && st.stroke_opacity.unwrap_or(1.0) > 0.0)
            .map(|st| match (open, st.alignment()) {
                (true, _) | (false, "center") => st.width() / 2.0,
                (false, "outer") => st.width(),
                _ => 0.0,
            })
            .fold(0.0, f64::max);

        // Clipped by the board.
        if let Some(b) = it.clip {
            let br = b.selrect();
            if !intersects(&bbox, &br) {
                found.push((
                    Level::Warning,
                    format!(
                        "lies completely outside board '{}', so it is clipped away",
                        b.name
                    ),
                ));
            } else if let Some((d, side)) = overrun(&bbox, &br) {
                found.push((
                    Level::Warning,
                    format!(
                        "extends {}px past the {side} edge of board '{}' (clipped)",
                        fmt_num(d.round()),
                        b.name
                    ),
                ));
            } else {
                // The shape fits, but its stroke or shadow may not: a board
                // that hugs its content fits the shapes, not what they
                // paint around them.
                let stroke = overrun(&bbox.expand(stroke_ext, stroke_ext), &br);
                let shadow = s
                    .visible_shadows()
                    .filter_map(|sh| overrun(&shadow_rect(&bbox, sh)?, &br))
                    .max_by(|a, b| a.0.total_cmp(&b.0));
                let what = match (stroke, shadow) {
                    (Some(st), Some(sh)) if st.1 == sh.1 => Some(("stroke and shadow", st.1)),
                    (Some(st), Some(sh)) if st.0 >= sh.0 => Some(("stroke", st.1)),
                    (_, Some(sh)) => Some(("shadow", sh.1)),
                    (Some(st), None) => Some(("stroke", st.1)),
                    (None, None) => None,
                };
                if let Some((what, side)) = what {
                    let fix = if self.origins.contains_key(&b.id) {
                        "clip=no on the board shows it"
                    } else {
                        "turn off the board's clip content to show it"
                    };
                    found.push((
                        Level::Warning,
                        format!(
                            "its {what} is cut off by the {side} edge of board '{}' ({fix}, or leave room)",
                            b.name
                        ),
                    ));
                }
            }
        }

        // Sticking out of the shape it sits on (strokes count).
        let samples = if it.masked || it.imported {
            Vec::new()
        } else {
            densify(&it.outline, !open)
        };
        if !samples.is_empty() {
            for j in (0..i).rev() {
                let b = &self.items[j];
                if !b.solid
                    || b.fill_alpha < 0.5
                    || b.imported
                    || it.ancestors.contains(&b.s.id.as_str())
                {
                    continue;
                }
                if !intersects(&bbox, &b.bbox) {
                    continue;
                }
                // A shape larger than B on every side surrounds it (an
                // outline drawn around a button) and can't sit on it.
                if bbox.x < b.bbox.x - 1.0
                    && bbox.y < b.bbox.y - 1.0
                    && bbox.x2() > b.bbox.x2() + 1.0
                    && bbox.y2() > b.bbox.y2() + 1.0
                {
                    continue;
                }
                let mut inside_n = 0usize;
                let mut worst: f64 = 0.0;
                for p in &samples {
                    if inside(*p, &b.outline) {
                        inside_n += 1;
                        if stroke_ext > 0.75 {
                            worst = worst.max(stroke_ext - boundary_dist(*p, &b.outline));
                        }
                    } else {
                        let d = boundary_dist(*p, &b.outline);
                        if d <= 0.75 {
                            inside_n += 1;
                        }
                        worst = worst.max(d + stroke_ext);
                    }
                }
                let frac = inside_n as f64 / samples.len() as f64;
                // B is what S sits on when most of S is inside B's outline,
                // or S's box lies (almost) within B's box.
                let sb = bbox.expand(0.5, 0.5);
                let ix = (sb.x2().min(b.bbox.x2()) - sb.x.max(b.bbox.x)).max(0.0);
                let iy = (sb.y2().min(b.bbox.y2()) - sb.y.max(b.bbox.y)).max(0.0);
                let overlap = ix * iy / (sb.width * sb.height);
                if frac >= 0.7 || overlap >= 0.8 {
                    if worst > 1.0 {
                        found.push((
                            Level::Warning,
                            format!(
                                "sticks out of '{}' by up to {}px",
                                b.s.name,
                                fmt_num(worst.round())
                            ),
                        ));
                    }
                    break;
                }
            }
        }

        // Hidden behind an opaque rectangle above it (a board's own fill
        // under its content doesn't count).
        let containers = s.is_frame() || it.masked;
        for t in self.items[i + 1..].iter().filter(|_| !containers) {
            let ts = t.s;
            if t.ancestors.contains(&s.id.as_str()) {
                continue;
            }
            if !(ts.kind == "rect" || ts.is_frame())
                || t.fill_rgb.is_none()
                || t.fill_alpha < 0.999
                || ts.transform.is_some_and(|m| !m.is_identity())
            {
                continue;
            }
            let r = [ts.r1, ts.r2, ts.r3, ts.r4]
                .iter()
                .map(|r| r.unwrap_or(0.0))
                .fold(0.0, f64::max);
            let inner = ts.selrect().expand(-0.3 * r, -0.3 * r);
            // Only shapes truly inside count: a hairline on the seam
            // between two stacked boards is still visible.
            if bbox.x >= inner.x - 0.01
                && bbox.y >= inner.y - 0.01
                && bbox.x2() <= inner.x2() + 0.01
                && bbox.y2() <= inner.y2() + 0.01
            {
                found.push((
                    Level::Warning,
                    format!("is completely hidden behind '{}'", ts.name),
                ));
                break;
            }
        }

        if s.is_text() {
            self.check_text(i, &mut found);
            self.check_crossings(i, &mut found);
        } else if !s.is_frame() {
            self.check_shape_contrast(i, &mut found);
        }
        for (level, msg) in found {
            self.report(s, &path, level, msg);
        }
    }

    fn check_text(&self, i: usize, found: &mut Vec<(Level, String)>) {
        let it = &self.items[i];
        let s = it.s;
        let grow = s.grow_type.as_deref().unwrap_or("fixed");
        if !s.position_data.is_empty() {
            // Laid out by Penpot: compare the stored runs with the box.
            let sel = s.selrect();
            let bottom = s.position_data.iter().map(|r| r.y).fold(f64::MIN, f64::max);
            let right = s
                .position_data
                .iter()
                .map(|r| r.x + r.width)
                .fold(f64::MIN, f64::max);
            if grow == "fixed" && bottom > sel.y2() + 1.0 {
                found.push((
                    Level::Warning,
                    format!(
                        "text runs {}px below its box, so it overflows",
                        fmt_num((bottom - sel.y2()).ceil())
                    ),
                ));
            }
            if grow != "auto-width" && right > sel.x2() + 1.0 {
                found.push((
                    Level::Warning,
                    format!(
                        "text runs {}px past the right of its box",
                        fmt_num((right - sel.x2()).ceil())
                    ),
                ));
            }
        } else if grow != "auto-width" {
            let m = layout::measure(s, self.res);
            if grow == "fixed" && m.height > s.height + 1.0 {
                found.push((
                    Level::Warning,
                    format!(
                        "text is {}px tall but its box is {}px, so it overflows",
                        fmt_num(m.height.ceil()),
                        fmt_num(s.height.round())
                    ),
                ));
            }
            // Display type only: in running text a short last line is
            // normal, while a headline's stands out (24px and up, where
            // WCAG's large text starts).
            if let Some(word) = &m.orphan
                && text_style(s).is_some_and(|(_, _, size, _)| size >= ORPHAN_SIZE)
            {
                found.push((
                    Level::Hint,
                    format!(
                        "'{word}' is alone on the last line: shorten the text, widen its box, or break the line earlier with \\n"
                    ),
                ));
            }
            if let Some((word, w)) = m.too_wide {
                found.push((
                    Level::Warning,
                    format!(
                        "'{word}' is {}px wide, more than the {}px box",
                        fmt_num(w.ceil()),
                        fmt_num(s.width.round())
                    ),
                ));
            }
        }

        for (family, chars) in &it.fallbacks {
            if family.is_none() {
                let codes: Vec<String> = chars
                    .chars()
                    .map(|c| format!("U+{:04X}", c as u32))
                    .collect();
                found.push((
                    Level::Warning,
                    format!(
                        "no font has {chars} ({}), so it is drawn as a box: use another character, or draw it as a shape",
                        codes.join(", ")
                    ),
                ));
            }
        }

        if let Some(c) = text_contrast(self.page, &self.items, i)
            && c.ratio < c.needed
        {
            found.push((
                Level::Warning,
                format!(
                    "low contrast {}:1 against '{}' (aim for {}:1)",
                    fmt_ratio(c.ratio, c.needed),
                    c.backdrop,
                    c.needed
                ),
            ));
        }
    }

    /// A filled shape the same colour as what it sits on: drawn, but nearly
    /// invisible (typically a colour that is fine in one theme and not in
    /// the other). Panels with something on them, and shapes set off by a
    /// stroke or shadow, are left alone: a white card on a near-white page
    /// is a common, deliberate look.
    fn check_shape_contrast(&self, i: usize, found: &mut Vec<(Level, String)>) {
        let it = &self.items[i];
        let s = it.s;
        let Some(fg) = it.fill_rgb else { return };
        if !it.solid || it.fill_alpha < 0.9 || it.masked || it.imported {
            return;
        }
        let stroked = s
            .strokes
            .iter()
            .any(|st| st.width() > 0.0 && st.stroke_opacity.unwrap_or(1.0) > 0.0);
        if stroked || !s.shadow.is_empty() || s.blur.is_some() {
            return;
        }
        let bb = it.bbox;
        let within = |a: &Rect, b: &Rect| {
            a.x >= b.x - 0.5 && a.y >= b.y - 0.5 && a.x2() <= b.x2() + 0.5 && a.y2() <= b.y2() + 0.5
        };
        if self.items[i + 1..]
            .iter()
            .any(|k| k.board.map(|b| &b.id) == it.board.map(|b| &b.id) && within(&k.bbox, &bb))
        {
            return;
        }
        let c = bb.center();
        let mut backdrop: Option<([f64; 3], &str)> = None;
        for b in self.items[..i].iter().rev() {
            if b.solid && b.fill_alpha >= 0.9 && inside([c.x, c.y], &b.outline) {
                if !within(&bb, &b.bbox) {
                    return;
                }
                match b.fill_rgb {
                    Some(rgb) => backdrop = Some((rgb, b.s.name.as_str())),
                    None => return,
                }
                break;
            }
        }
        let backdrop = backdrop.or_else(|| {
            let b = it.board?;
            let (_, rgb) = top_fill(&b.fills, 1.0);
            Some((rgb?, b.name.as_str()))
        });
        let Some((bg, bg_name)) = backdrop else {
            return;
        };
        let ratio = contrast(blend(fg, it.fill_alpha, bg), bg);
        if ratio < 1.15 {
            // In hand-made files a near-white swatch on white is often the
            // point (a palette); in a .kaku drawing it is usually a mistake.
            let level = if self.origins.contains_key(&s.id) {
                Level::Warning
            } else {
                Level::Hint
            };
            found.push((
                level,
                format!(
                    "nearly invisible: its fill has {ratio:.2}:1 contrast against '{bg_name}' (aim for 1.3:1 or more, or set it off with a stroke)"
                ),
            ));
        }
    }

    /// Other shapes whose edge or line runs through this text's letters:
    /// a stroke drawn across it, or the edge of a filled shape cutting it
    /// (the text then sits half on one backdrop, half on another).
    fn check_crossings(&self, i: usize, found: &mut Vec<(Level, String)>) {
        let it = &self.items[i];
        let glyphs = &it.glyphs;
        let Some(text_box) = Rect::join(glyphs.iter().copied()) else {
            return;
        };
        let mut reported = 0;
        for (j, o) in self.items.iter().enumerate() {
            let os = o.s;
            if j == i
                || os.is_text()
                || o.masked
                || o.imported
                || it.ancestors.contains(&os.id.as_str())
                || !intersects(&text_box, &o.bbox)
            {
                continue;
            }
            let open = os.is_path() && path::is_open(&os.content);
            let opacity = os.opacity.unwrap_or(1.0);
            let stroked = os
                .strokes
                .iter()
                .any(|st| st.width() > 0.0 && st.stroke_opacity.unwrap_or(1.0) * opacity >= 0.05);
            let filled_edge = !open && o.fill_alpha >= 0.2;
            if !stroked && !filled_edge {
                continue;
            }
            // Below the text, an opaque shape in between can hide the edge.
            let between = if j < i {
                &self.items[j + 1..i]
            } else {
                &[][..]
            };
            let hits = densify(&o.outline, !open)
                .iter()
                .filter(|p| {
                    glyphs
                        .iter()
                        .any(|r| p[0] > r.x && p[0] < r.x2() && p[1] > r.y && p[1] < r.y2())
                })
                .filter(|p| {
                    !between.iter().any(|k| {
                        // The text's own board counts: its fill paints
                        // over anything drawn before the board.
                        k.solid && k.fill_alpha >= 0.9 && inside(**p, &k.outline)
                    })
                })
                .count();
            if hits < 2 {
                continue;
            }
            let line = self
                .origins
                .get(&os.id)
                .map(|o| format!(" ({})", o.place()))
                .unwrap_or_default();
            let msg = if j > i {
                format!("'{}'{line} is drawn across the text", os.name)
            } else if stroked && !filled_edge {
                format!(
                    "'{}'{line} runs behind the text, through the letters",
                    os.name
                )
            } else {
                format!(
                    "the edge of '{}'{line} runs behind the text, so it sits on two backdrops",
                    os.name
                )
            };
            found.push((Level::Warning, msg));
            reported += 1;
            if reported == 3 {
                break;
            }
        }
    }

    /// Texts whose letters run into each other, such as a title that wraps
    /// onto the line below it. Reported once per pair, on the text that
    /// starts higher up (or further left): text boxes grow down and right,
    /// so that is usually the one that ran into the other.
    fn check_text_overlaps(&mut self) {
        let texts: Vec<usize> = (0..self.items.len())
            .filter(|&i| {
                let it = &self.items[i];
                it.s.is_text() && !it.masked && !it.imported && !it.glyphs.is_empty()
            })
            .collect();
        // Letters clipped away by their board can't collide.
        let bands: Vec<Vec<Rect>> = texts
            .iter()
            .map(|&i| {
                let it = &self.items[i];
                let clip = it.clip.map(|b| b.selrect());
                it.glyphs
                    .iter()
                    .filter_map(|g| match &clip {
                        Some(c) => intersection(g, c),
                        None => Some(*g),
                    })
                    .collect()
            })
            .collect();
        let mut found: Vec<(usize, String)> = Vec::new();
        let mut count: HashMap<usize, usize> = HashMap::new();
        for (a, &i) in texts.iter().enumerate() {
            for (b, &j) in texts.iter().enumerate().skip(a + 1) {
                let (lo, hi) = (&self.items[i], &self.items[j]);
                // The same words drawn twice is a hand-made text shadow.
                if !intersects(&lo.bbox, &hi.bbox) || lo.text == hi.text {
                    continue;
                }
                let Some(hit) = bands[a].iter().find_map(|x| {
                    bands[b].iter().find_map(|y| {
                        let r = intersection(x, y)?;
                        let min = 0.25 * x.height.min(y.height);
                        (r.width >= min && r.height >= min).then_some(r)
                    })
                }) else {
                    continue;
                };
                // An opaque shape between the two hides the lower one there.
                let c = hit.center();
                if self.items[i + 1..j]
                    .iter()
                    .any(|k| k.solid && k.fill_alpha >= 0.9 && inside([c.x, c.y], &k.outline))
                {
                    continue;
                }
                let first = |p: &Item, q: &Item| {
                    let dy = p.bbox.y - q.bbox.y;
                    if dy.abs() >= 1.0 {
                        dy < 0.0
                    } else {
                        p.bbox.x < q.bbox.x - 1.0
                    }
                };
                let (by, other) = if first(lo, hi) { (i, j) } else { (j, i) };
                let n = count.entry(by).or_default();
                if *n == 3 {
                    continue;
                }
                *n += 1;
                let o = &self.items[other];
                let line = self
                    .origins
                    .get(&o.s.id)
                    .map(|o| format!(" ({})", o.place()))
                    .unwrap_or_default();
                found.push((
                    by,
                    format!("its letters run into the text of '{}'{line}", o.s.name),
                ));
            }
        }
        for (i, msg) in found {
            let (s, path) = (self.items[i].s, self.items[i].path.clone());
            self.report(s, &path, Level::Warning, msg);
        }
    }

    /// Two texts side by side on one line with almost no space between
    /// them (a price touching the old price).
    fn check_text_gaps(&mut self) {
        let texts: Vec<usize> = (0..self.items.len())
            .filter(|&i| {
                let it = &self.items[i];
                it.s.is_text() && !it.masked && !it.imported && !it.text.is_empty()
            })
            .collect();
        let size = |i: usize| text_style(self.items[i].s).map_or(14.0, |t| t.2);
        let mut found: Vec<(usize, String)> = Vec::new();
        for (a, &i) in texts.iter().enumerate() {
            for &j in &texts[a + 1..] {
                let (p, q) = (&self.items[i], &self.items[j]);
                if p.board.map(|b| &b.id) != q.board.map(|b| &b.id) {
                    continue;
                }
                let (l, r) = if p.bbox.x <= q.bbox.x { (i, j) } else { (j, i) };
                let (lb, rb) = (self.items[l].bbox, self.items[r].bbox);
                let overlap = lb.y2().min(rb.y2()) - lb.y.max(rb.y);
                if overlap < 0.5 * lb.height.min(rb.height) {
                    continue;
                }
                let gap = rb.x - lb.x2();
                let need = (0.3 * size(l).max(size(r))).max(4.0);
                // Overlapping letters are reported by check_text_overlaps.
                if gap < 0.0 || gap >= need {
                    continue;
                }
                let o = &self.items[r];
                let line = self
                    .origins
                    .get(&o.s.id)
                    .map(|o| format!(" ({})", o.place()))
                    .unwrap_or_default();
                found.push((
                    l,
                    format!(
                        "only {}px from '{}'{line} on the same line; leave at least {}px",
                        fmt_num((gap * 10.0).round() / 10.0),
                        o.s.name,
                        fmt_num(need.ceil())
                    ),
                ));
            }
        }
        for (i, msg) in found {
            let (s, path) = (self.items[i].s, self.items[i].path.clone());
            self.report(s, &path, Level::Warning, msg);
        }
    }

    /// Uneven spacing inside a card or board: one gap between stacked rows
    /// much bigger than the others, or a bottom margin that doesn't match the
    /// top (or side) margin. A container is a board or a filled shape with
    /// other shapes drawn on it; what sits on a container inside it counts
    /// as part of that inner container.
    fn check_spacing(&mut self) {
        let n = self.items.len();
        let on = |c: usize, k: usize| -> bool {
            let (ci, ki) = (&self.items[c], &self.items[k]);
            if k == c || ki.masked || ki.imported {
                return false;
            }
            let same_board = if ci.s.is_frame() {
                ki.board.map(|b| &b.id) == Some(&ci.s.id)
            } else {
                k > c && ki.board.map(|b| &b.id) == ci.board.map(|b| &b.id)
            };
            let (a, b) = (&ki.bbox, &ci.bbox);
            same_board
                && a.x >= b.x - 0.5
                && a.y >= b.y - 0.5
                && a.x2() <= b.x2() + 0.5
                && a.y2() <= b.y2() + 0.5
                && (a.width < b.width - 0.5 || a.height < b.height - 0.5)
        };
        let containers: Vec<usize> = (0..n)
            .filter(|&c| {
                let it = &self.items[c];
                // Cards and panels, not pages or full-width sections (whose
                // sections are spaced apart on purpose), and not photos
                // with marks drawn on them.
                (it.solid || it.s.is_frame())
                    && !it.masked
                    && !it.imported
                    && !it.s.is_text()
                    && it.bbox.width <= 800.0
                    && it.bbox.height <= 1200.0
                    && !it.s.fills.iter().any(|f| f.fill_image.is_some())
                    // Components are often laid out to equal heights in a
                    // grid, with the last row pinned to the bottom.
                    && it.s.component_id.is_none()
                    && !it
                        .ancestors
                        .iter()
                        .any(|id| self.page.get(id).is_some_and(|a| a.component_id.is_some()))
            })
            .collect();
        let mut inside: HashMap<usize, Vec<usize>> = HashMap::new();
        for &c in &containers {
            let v: Vec<usize> = (0..n).filter(|&k| on(c, k)).collect();
            if !v.is_empty() {
                inside.insert(c, v);
            }
        }
        // Does item k show text (itself, or something drawn on it)?
        let has_text = |k: usize| -> bool {
            self.items[k].s.is_text()
                || inside
                    .get(&k)
                    .is_some_and(|v| v.iter().any(|&t| self.items[t].s.is_text()))
        };
        let mut found: Vec<(usize, String)> = Vec::new();
        for &c in &containers {
            let Some(all) = inside.get(&c) else { continue };
            let nested: HashSet<usize> = all
                .iter()
                .filter_map(|k| inside.get(k))
                .flatten()
                .copied()
                .collect();
            let mut content: Vec<usize> = all
                .iter()
                .copied()
                .filter(|k| !nested.contains(k))
                .collect();
            content.sort_by(|a, b| self.items[*a].bbox.y.total_cmp(&self.items[*b].bbox.y));
            // Rows: shapes whose vertical extents overlap.
            let mut rows: Vec<(f64, f64, Vec<usize>)> = Vec::new();
            for k in content {
                let b = self.items[k].bbox;
                match rows.last_mut() {
                    Some(r) if b.y < r.1 - 0.5 => {
                        r.1 = r.1.max(b.y2());
                        r.2.push(k);
                    }
                    _ => rows.push((b.y, b.y2(), vec![k])),
                }
            }
            let texty: Vec<bool> = rows
                .iter()
                .map(|r| r.2.iter().any(|&k| has_text(k)))
                .collect();
            if texty.iter().filter(|t| **t).count() < 2 {
                continue;
            }
            let cb = self.items[c].bbox;
            let name = self.items[c].s.name.clone();
            if rows.len() >= 4 && texty.iter().filter(|t| **t).count() >= 3 {
                let gaps: Vec<f64> = rows.windows(2).map(|w| w[1].0 - w[0].1).collect();
                let mut sorted = gaps.clone();
                sorted.sort_by(f64::total_cmp);
                let typical = sorted[sorted.len() / 2];
                for (g, row) in gaps.iter().zip(&rows[1..]) {
                    if *g >= 1.8 * typical && g - typical >= 12.0 {
                        let first = *row
                            .2
                            .iter()
                            .min_by(|a, b| {
                                let (p, q) = (&self.items[**a].bbox, &self.items[**b].bbox);
                                p.x.total_cmp(&q.x)
                            })
                            .unwrap();
                        found.push((
                            first,
                            format!(
                                "the gap above it is {}px, while the other gaps between rows in '{name}' are about {}px",
                                fmt_num(g.round()),
                                fmt_num(typical.round())
                            ),
                        ));
                    }
                }
            }
            // Margins, measured to the text-bearing rows only.
            let (Some(top_row), Some(bottom_row)) = (rows.first(), rows.last()) else {
                continue;
            };
            // Only for filled cards and panels with a real margin: unfilled
            // frames are usually layout wrappers whose text runs edge to edge.
            if !texty[rows.len() - 1] || self.items[c].fill_alpha <= 0.0 {
                continue;
            }
            let side = rows
                .iter()
                .flat_map(|r| r.2.iter())
                .filter(|&&k| self.items[k].s.is_text())
                .map(|&k| self.items[k].bbox.x - cb.x)
                .fold(f64::INFINITY, f64::min);
            let top = top_row.0 - cb.y;
            let bottom = cb.y2() - bottom_row.1;
            // Content that bleeds to the top edge (a photo) leaves the
            // side margin as the one to match.
            let (reference, which) = if top >= 1.0 && texty[0] {
                (top, "top")
            } else if top < 1.0 && side.is_finite() {
                (side, "side")
            } else {
                continue;
            };
            if reference >= 8.0 && (bottom - reference).abs() >= 12f64.max(0.5 * reference) {
                found.push((
                    c,
                    format!(
                        "the space below the last row is {}px but the {which} margin is {}px; make them match",
                        fmt_num(bottom.round()),
                        fmt_num(reference.round())
                    ),
                ));
            }
        }
        for (i, msg) in found {
            let (s, path) = (self.items[i].s, self.items[i].path.clone());
            self.report(s, &path, Level::Hint, msg);
        }
    }

    /// Whether `s` is in (or is) a main or copy of a variant component.
    fn in_variant(&self, s: &Shape) -> bool {
        let mut cur = Some(s);
        while let Some(c) = cur {
            if c.component_id
                .as_ref()
                .is_some_and(|id| self.variants.contains(id))
            {
                return true;
            }
            cur = c
                .parent_id
                .as_deref()
                .filter(|p| *p != c.id)
                .and_then(|p| self.page.get(p));
        }
        false
    }

    /// Near-miss alignment and duplicate names among siblings.
    fn check_siblings(&mut self) {
        let page = self.page;
        // Walk the layer tree rather than the page's object map, so the
        // findings come out in the same order every run.
        let mut parents = Vec::new();
        if let Some(root) = page.get(ROOT_ID) {
            tree_order(page, root, &mut parents);
        }
        for parent in parents {
            let kids: Vec<&Shape> = page
                .children(&parent.id)
                .into_iter()
                .filter(|c| !c.hidden && c.id != parent.id)
                .collect();
            let mut names: HashMap<&str, usize> = HashMap::new();
            for k in &kids {
                *names.entry(k.name.as_str()).or_default() += 1;
            }
            // A variant line changes every shape with a name, so shapes in a
            // variant component may share one on purpose (`Line.style=...`).
            let in_variant = self.in_variant(parent);
            for k in &kids {
                // Copies of a component are expected to share its name.
                if names[k.name.as_str()] > 1 && k.component_id.is_none() && !in_variant {
                    let where_ = if parent.is_root() {
                        "on the page"
                    } else {
                        "in the same parent"
                    };
                    self.report(
                        k,
                        &k.name,
                        Level::Hint,
                        format!("another shape {where_} is also called '{}'; unique names make edits unambiguous", k.name),
                    );
                }
            }

            let origin = if parent.is_frame() && !parent.is_root() {
                let r = parent.selrect();
                (r.x, r.y)
            } else {
                page.get(parent.frame_id.as_deref().unwrap_or(""))
                    .filter(|f| !f.is_root())
                    .map(|f| (f.selrect().x, f.selrect().y))
                    .unwrap_or((0.0, 0.0))
            };
            let boxes: Vec<(&Shape, Rect)> = kids.iter().map(|k| (*k, k.points_rect())).collect();
            for (k, kb) in &boxes {
                if k.is_path() {
                    continue;
                }
                let mut best: Option<(f64, String)> = None;
                let mut consider = |d: f64, msg: String| {
                    let d = d.abs();
                    if (0.5..=1.0).contains(&d) && best.as_ref().is_none_or(|b| d < b.0) {
                        best = Some((d, msg));
                    }
                };
                if parent.is_frame() && !parent.is_root() {
                    let pr = parent.selrect();
                    let (cx, pcx) = (kb.center().x, pr.center().x);
                    consider(
                        cx - pcx,
                        format!(
                            "is {}px off the board's horizontal centre",
                            fmt_num((cx - pcx).abs())
                        ),
                    );
                }
                for (o, ob) in &boxes {
                    if o.id == k.id || o.is_path() {
                        continue;
                    }
                    // A rule 1-2px thick has edges that far apart, so a
                    // shape that meets one of them is "off" the other: don't
                    // compare edges across a rule's thickness.
                    let thin = |w: f64| w <= 2.0;
                    let across_x = thin(kb.width) || thin(ob.width);
                    let across_y = thin(kb.height) || thin(ob.height);
                    let edges = [
                        ("left edge", kb.x, ob.x, origin.0, across_x),
                        ("right edge", kb.x2(), ob.x2(), origin.0, across_x),
                        ("top edge", kb.y, ob.y, origin.1, across_y),
                        ("bottom edge", kb.y2(), ob.y2(), origin.1, across_y),
                    ];
                    for (label, a, b, o0, skip) in edges {
                        if skip {
                            continue;
                        }
                        consider(
                            a - b,
                            format!(
                                "{label} is {}px off '{}' ({} vs {})",
                                fmt_num((a - b).abs()),
                                o.name,
                                fmt_num(a - o0),
                                fmt_num(b - o0)
                            ),
                        );
                    }
                }
                if let Some((_, msg)) = best {
                    self.report(k, &k.name, Level::Hint, msg);
                }
            }
        }
    }
}

/// Visible shapes that have visible children, in layer order.
fn tree_order<'p>(page: &'p Page, s: &'p Shape, out: &mut Vec<&'p Shape>) {
    let kids: Vec<&Shape> = page
        .children(&s.id)
        .into_iter()
        .filter(|c| !c.hidden && c.id != s.id)
        .collect();
    if !kids.is_empty() {
        out.push(s);
    }
    for c in kids {
        tree_order(page, c, out);
    }
}

/// What linting a file found.
pub struct Linted {
    /// The findings, sorted; without hints when they were left out.
    pub diags: Vec<Diag>,
    /// The file and its fonts, ready to render; `None` when it did not
    /// compile, and then the findings are the errors that stopped it.
    pub opened: Option<Opened>,
}

/// Open `input` and lint it. Font warnings go to `warn`.
pub fn lint_file(
    input: &Input,
    opts: &open::Options,
    no_hints: bool,
    warn: &mut dyn FnMut(&str),
) -> Result<Linted> {
    let (
        Opened {
            doc,
            fonts: compiled_fonts,
            origins,
            annotations,
        },
        notes,
    ) = if input.is_kaku() {
        match open::compile(input, opts, warn)? {
            Ok(drawing) => drawing.open(),
            Err(mut diags) => {
                diag::sort(&mut diags);
                return Ok(Linted {
                    diags,
                    opened: None,
                });
            }
        }
    } else {
        let opened = Opened {
            doc: input.open_penpot()?,
            fonts: None,
            origins: HashMap::new(),
            annotations: Default::default(),
        };
        (opened, Vec::new())
    };

    let pages = doc.load_pages()?;
    let (used, fallbacks) = open::pages_fonts(&pages);
    let (loaded, fresh) = open::fonts_for(input, compiled_fonts, &used, &fallbacks, opts);
    if fresh && !input.is_kaku() {
        for w in &loaded.warnings {
            warn(w);
        }
    }
    let res = Res {
        doc: Some(&doc),
        fonts: &loaded,
    };
    let mut diags = lint(&doc, &pages, &origins, &res);
    diags.extend(notes);
    diag::sort(&mut diags);
    if no_hints {
        diags.retain(|d| d.level != Level::Hint);
    }
    Ok(Linted {
        diags,
        opened: Some(Opened {
            doc,
            fonts: Some(loaded),
            origins,
            annotations,
        }),
    })
}

/// Lint `pages`, the pages of `doc`.
pub fn lint(
    doc: &Document,
    pages: &[Page],
    origins: &HashMap<String, Origin>,
    res: &dyn Resources,
) -> Vec<Diag> {
    let mut out = Vec::new();
    let variants = doc.variant_components();
    for page in pages {
        let mut l = Linter {
            page,
            res,
            origins,
            items: collect_items(page, res),
            diags: Vec::new(),
            variants: &variants,
        };
        for i in 0..l.items.len() {
            l.check_item(i);
        }
        l.check_text_overlaps();
        l.check_text_gaps();
        l.check_spacing();
        l.check_siblings();
        out.extend(l.diags);
    }
    crate::diag::sort(&mut out);
    // Copies made by `repeat`/`mirror` share a source line: report once.
    let mut seen = HashSet::new();
    out.retain(|d| match (&d.imported, d.line) {
        (Some((file, l)), _) => seen.insert((format!("{file}:{l}"), d.level, d.msg.clone())),
        (None, Some(l)) => seen.insert((l.to_string(), d.level, d.msg.clone())),
        (None, None) => seen.insert((d.path.clone(), d.level, d.msg.clone())),
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kaku::tests_support::{FakeRes, build};

    fn lint_src(src: &str) -> Vec<String> {
        let mut built = build(src).unwrap();
        let origins = std::mem::take(&mut built.origins);
        let doc = built.into_document();
        lint(&doc, &doc.load_pages().unwrap(), &origins, &FakeRes)
            .into_iter()
            .filter(|d| d.level != Level::Hint)
            .map(|d| format!("{}: {}", d.line.unwrap_or(0), d.msg))
            .collect()
    }

    fn lint_all(src: &str) -> Vec<String> {
        let mut built = build(src).unwrap();
        let origins = std::mem::take(&mut built.origins);
        let doc = built.into_document();
        lint(&doc, &doc.load_pages().unwrap(), &origins, &FakeRes)
            .into_iter()
            .map(|d| format!("{}: {}", d.line.unwrap_or(0), d.msg))
            .collect()
    }

    #[test]
    fn large_text_is_24_px_or_bold_from_18_66() {
        let built = build(
            "board B 400x200\n  text Big 0,0 \"Big\" size=24\n  text Bold 0,40 \"Bold\" size=19 weight=700\n  text Small 0,80 \"Small\" size=19\n",
        )
        .unwrap();
        let doc = built.into_document();
        let pages = doc.load_pages().unwrap();
        let large = |name: &str| {
            let s = pages[0].objects.values().find(|s| s.name == name).unwrap();
            large_text(s)
        };
        assert!(large("Big"));
        assert!(large("Bold"));
        assert!(!large("Small"));
    }

    #[test]
    fn finds_uneven_spacing_and_cramped_texts() {
        // Four text rows about 12px apart, then the button far below them.
        let card = |button_y: u32, card_h: u32| {
            format!(
                "board B 300x400 #EEEEEE\n  rect Card 20,20 260x{card_h} #FFFFFF\n  text T1 40,40 \"Title\" #000 size=20\n  text T2 40,76 \"Meta\" #000 size=12\n  text T3 40,102 \"Rating\" #000 size=12\n  text T4 40,128 \"Price\" #000 size=12\n  rect Button 40,{button_y} 220x40 #000\n  text Label 40,{button_y} 220x40 \"Buy\" #FFF align=center valign=center\n"
            )
        };
        let found = lint_all(&card(200, 300));
        assert!(
            found
                .iter()
                .any(|f| f.starts_with("7: the gap above it is ") && f.contains("rows in 'Card'")),
            "{found:?}"
        );
        assert!(
            found
                .iter()
                .any(|f| f
                    .starts_with("2: the space below the last row is 80px but the top margin is")),
            "{found:?}"
        );
        let clean = lint_all(&card(154, 194));
        assert!(
            !clean
                .iter()
                .any(|f| f.contains("gap above") || f.contains("space below")),
            "{clean:?}"
        );

        // A product the colour of its panel; a white card on a pale page
        // with a shadow, and a panel with text on it, are fine.
        let found = lint_src(
            "board B 200x200 #EEF0F5\n  rect Panel 10,10 180x180 #22332B\n  rect Cap 50,50 60x30 #2B2F38\n",
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0]
                .starts_with("3: nearly invisible: its fill has 1.01:1 contrast against 'Panel'"),
            "{found:?}"
        );
        let clean = lint_src(
            "board B 200x200 #EEF0F5\n  rect Card 10,10 180x180 #FFFFFF shadow=0,4,12\n  rect Row 20,20 160x30 #F7F7F7\n  text T 30,25 \"Row\" #000\n",
        );
        assert!(clean.is_empty(), "{clean:?}");

        let base = "board B 300x100 #FFFFFF\n  text Now 20,20 \"$12\" #000 size=20\n";
        let found = lint_src(&format!("{base}  text Was 52,26 \"$15\" #000 size=12\n"));
        assert_eq!(
            found,
            vec!["2: only 2px from 'Was' (line 3) on the same line; leave at least 6px"]
        );
        let clean = lint_src(&format!("{base}  text Was 60,26 \"$15\" #000 size=12\n"));
        assert!(clean.is_empty(), "{clean:?}");
    }

    #[test]
    fn finds_shapes_sticking_out() {
        let found = lint_src(
            "board B 400x400\n  rect Body 90,172 220x152 #E4572E r=0,0,44,44\n  rect Band 90,290 220x14 #C2411D\n",
        );
        assert_eq!(found, vec!["3: sticks out of 'Body' by up to 6px"]);
        let clean = lint_src(
            "board B 400x400\n  rect Body 90,172 220x152 #E4572E r=0,0,44,44\n  rect Band 90,258 220x14 #C2411D\n",
        );
        assert!(clean.is_empty(), "{clean:?}");
        // An outline 3px around a button surrounds it rather than sitting
        // on it; one the button's own size still sits on it.
        let base = "board B 400x400\n  rect Button 100,100 176x48 #4338CA r=10\n";
        let clean = lint_src(&format!(
            "{base}  rect Ring 97,97 182x54 none stroke=#E8A33D/1.5 dash=dashed\n"
        ));
        assert!(clean.is_empty(), "{clean:?}");
        let found = lint_src(&format!(
            "{base}  rect Ring 100,100 176x48 none stroke=#E8A33D/2/outer\n"
        ));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("3: sticks out of 'Button'"),
            "{found:?}"
        );
    }

    #[test]
    fn finds_clipping_overflow_contrast_and_invisible() {
        let found = lint_src(
            "board B 100x100\n  rect Out 80,80 40x40 #000\n  text T 10,10 30x12 \"Hello there\" #999 size=10\n  path P \"M0,0 L10,10\"\n",
        );
        assert!(
            found.iter().any(|f| f.starts_with("2: extends 20px past")),
            "{found:?}"
        );
        assert!(
            found.iter().any(|f| f.starts_with("3: text is")),
            "{found:?}"
        );
        assert!(
            found.iter().any(|f| f.starts_with("3: low contrast")),
            "{found:?}"
        );
        assert!(
            found.iter().any(|f| f.starts_with("4: has no fill")),
            "{found:?}"
        );
    }

    #[test]
    fn finds_strokes_and_shadows_cut_off_by_the_board() {
        // A button that fills a board hugging it: the shape fits, its hard
        // shadow and the outer half of its stroke do not.
        let found = lint_src(
            "board Row 0,0 none w=hug h=hug layout=row\n  rect Button 44x44 #FFFFFF r=22 stroke=#000/2 shadow=0,2,0,0,#000\n",
        );
        assert_eq!(
            found,
            vec![
                "2: its shadow is cut off by the bottom edge of board 'Row' (clip=no on the board shows it, or leave room)"
            ]
        );
        let found = lint_src(
            "board Row 0,0 none w=hug h=hug layout=row\n  rect Button 44x44 #FFFFFF stroke=#000/4/outer\n",
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("2: its stroke is cut off"),
            "{found:?}"
        );
        // Shown with clip=no, or given room.
        let clean = lint_src(
            "board Row 0,0 none w=hug h=hug clip=no layout=row\n  rect Button 44x44 #FFFFFF r=22 stroke=#000/2 shadow=0,2,0,0,#000\n",
        );
        assert!(clean.is_empty(), "{clean:?}");
        let clean = lint_src(
            "board Row 0,0 none w=hug h=hug layout=row padding=4\n  rect Button 44x44 #FFFFFF r=22 stroke=#000/2 shadow=0,2,0,0,#000\n",
        );
        assert!(clean.is_empty(), "{clean:?}");
        // Inner strokes and inset shadows stay inside the shape, and a soft,
        // faint shadow fades out before the edge cuts it.
        let clean = lint_src(
            "board B 100x100 #FFFFFF\n  rect Card 0,0 100x100 #FFFFFF stroke=#000/4/inner inner-shadow=0,4,8,0,#000\n  rect Soft 10,10 80x90 #FFFFFF shadow=0,4,12,0,#000@0.08\n",
        );
        assert!(clean.is_empty(), "{clean:?}");
        // A darker blurred shadow still shows the cut.
        let found = lint_src(
            "board B 100x100 #FFFFFF\n  rect Card 10,10 80x90 #FFFFFF shadow=0,8,16,0,#000@0.4\n",
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("2: its shadow is cut off by the bottom"),
            "{found:?}"
        );
    }

    #[test]
    fn finds_shapes_crossing_text() {
        // FakeRes: glyphs are size*0.5 wide, so "Title here" at size 20 is
        // 100x24 at (20,40).
        let base = "board B 300x200 #102030\n";
        let title = "  text T 20,40 \"Title here\" white size=20\n";
        let wave = "  path W \"M0,52 L300,52\" stroke=white@0.3/2\n";
        let found = lint_src(&format!("{base}{wave}{title}"));
        assert_eq!(
            found,
            vec!["3: 'W' (line 2) runs behind the text, through the letters"]
        );
        let found = lint_src(&format!("{base}{title}{wave}"));
        assert_eq!(found, vec!["2: 'W' (line 3) is drawn across the text"]);
        let edge = "  rect Sea 0,50 300x150 #204060\n";
        let found = lint_src(&format!("{base}{edge}{title}"));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("the edge of 'Sea'"), "{found:?}");
        // A panel behind the whole text, a line just below it: fine.
        let clean = lint_src(&format!(
            "{base}  rect Panel 10,30 200x60 #000000\n{title}  line U 20,68 120,68 stroke=white\n"
        ));
        assert!(clean.is_empty(), "{clean:?}");
        let hidden = lint_src(&format!(
            "{base}{edge}  rect Pill 10,30 200x60 #000000\n{title}"
        ));
        assert!(hidden.is_empty(), "{hidden:?}");
    }

    #[test]
    fn finds_text_running_into_text() {
        // FakeRes: glyphs are size*0.5 wide and lines size*1.2 tall, so the
        // title wraps to three 24px lines and its second line hits 'M'.
        let base = "board B 300x200 #FFFFFF\n";
        let title = "  text T 20,20 w=100 \"Title words here\" #000 size=20\n";
        let found = lint_src(&format!(
            "{base}{title}  text M 20,50 \"Meta line\" #000 size=12\n"
        ));
        assert_eq!(
            found,
            vec!["2: its letters run into the text of 'M' (line 3)"]
        );
        // Reported on the text that starts higher, whatever the paint order.
        let found = lint_src(&format!(
            "{base}  text M 20,50 \"Meta line\" #000 size=12\n{title}"
        ));
        assert_eq!(
            found,
            vec!["3: its letters run into the text of 'M' (line 2)"]
        );
        // Side by side on one line: the one on the left ran into the other.
        let found = lint_src(&format!(
            "{base}  text A 20,150 \"Hello world\" #000 size=20\n  text C 100,150 \"Again\" #000 size=20\n"
        ));
        assert_eq!(
            found,
            vec!["2: its letters run into the text of 'C' (line 3)"]
        );
        // Clear of each other, a hand-made shadow, an opaque panel between.
        let clean = lint_src(&format!(
            "{base}{title}  text M 20,100 \"Meta line\" #000 size=12\n"
        ));
        assert!(clean.is_empty(), "{clean:?}");
        let clean = lint_src(&format!(
            "{base}  text S 21,21 w=100 \"Title words here\" #444 size=20\n{title}"
        ));
        assert!(clean.is_empty(), "{clean:?}");
        let covered = lint_src(&format!(
            "{base}{title}  rect P 0,40 300x100 #FFFFFF\n  text M 20,50 \"Meta line\" #000 size=12\n"
        ));
        assert!(
            !covered.iter().any(|f| f.contains("run into")),
            "{covered:?}"
        );
    }

    #[test]
    fn variant_components_may_repeat_names() {
        // A variant line changes every shape with a name, so the shared
        // name is on purpose there; elsewhere it is still a hint.
        let src = "component T w=100 h=hug layout=column\n  variant Size=L\n  variant Size=S Line.size=10\n  text Line \"a\" font=Inter\n  text Line \"b\" font=Inter\nboard B 200x100 layout=column\n  use T Size=S\nboard Plain 200x100\n  text Line 0,0 \"a\" font=Inter\n  text Line 0,40 \"b\" font=Inter\n";
        let named: Vec<String> = lint_all(src)
            .into_iter()
            .filter(|m| m.contains("also called"))
            .collect();
        assert_eq!(named.len(), 2, "{named:?}");
        assert!(
            named
                .iter()
                .all(|m| m.starts_with("9:") || m.starts_with("10:")),
            "{named:?}"
        );
    }

    #[test]
    fn thin_rules_are_not_near_misses() {
        // A 1px rule between two sections touches both: their edges are
        // 1px off the rule's other edge, which is no mistake.
        let src = "board Page 400x300 layout=column\n  rect Top w=fill h=72 #EEEEEE\n  rect Rule w=fill h=1 #CCCCCC\n  rect Hero w=fill h=100 #DDDDDD\nboard Near 400x300\n  rect A 10,10 100x50 #EEEEEE\n  rect B 11,100 100x50 #DDDDDD\n";
        let off: Vec<String> = lint_all(src)
            .into_iter()
            .filter(|m| m.contains("px off"))
            .collect();
        assert!(
            off.iter()
                .all(|m| !m.contains("Rule") && !m.contains("Top") && !m.contains("Hero")),
            "{off:?}"
        );
        // A real 1px miss is still found.
        assert!(
            off.iter().any(|m| m.contains("left edge is 1px off 'A'")),
            "{off:?}"
        );
    }

    #[test]
    fn a_headline_word_alone_on_its_last_line_is_a_hint() {
        // FakeRes: each character is half the font size wide, so at 40px
        // "aa bb " is 120 wide and "cc" goes to a line of its own.
        let orphans = |text: &str, size: u32, w: u32| -> Vec<String> {
            let src =
                format!("board B 400x400\n  text T 0,0 w={w} \"{text}\" font=Inter size={size}\n");
            lint_all(&src)
                .into_iter()
                .filter(|m| m.contains("alone on the last line"))
                .collect()
        };
        assert_eq!(
            orphans("aa bb cc", 40, 130),
            [
                "2: 'cc' is alone on the last line: shorten the text, widen its box, or break the line earlier with \\n"
            ]
        );
        // Body text, a line break written into the text, two words that
        // wrap one per line, a text that fits: nothing.
        assert!(orphans("aa bb cc", 20, 65).is_empty());
        assert!(orphans("aa bb\\ncc", 40, 130).is_empty());
        assert!(orphans("aa bb", 40, 70).is_empty());
        assert!(orphans("aa bb cc", 40, 200).is_empty());
    }

    #[test]
    fn text_with_nothing_behind_it_is_judged_on_the_page_canvas() {
        // White on the default light canvas: invisible.
        let found = lint_src("board B 200x100 none\n  text T 10,10 \"Hi\" size=16 white\n");
        assert!(
            found
                .iter()
                .any(|f| f.contains("against 'the page canvas'")),
            "{found:?}"
        );
        // A dark page canvas makes it readable.
        let found = lint_src(
            "page P bg=#111111\nboard B 200x100 none\n  text T 10,10 \"Hi\" size=16 white\n",
        );
        assert!(!found.iter().any(|f| f.contains("contrast")), "{found:?}");
        // A filled board is still the backdrop.
        let found = lint_src("board B 200x100 #111111\n  text T 10,10 \"Hi\" size=16 white\n");
        assert!(!found.iter().any(|f| f.contains("contrast")), "{found:?}");
    }

    #[test]
    fn contrast_just_short_of_the_aim_shows_it() {
        assert_eq!(fmt_ratio(4.47, 4.5), "4.47");
        assert_eq!(fmt_ratio(4.499, 4.5), "4.49");
        assert_eq!(fmt_ratio(3.94, 4.5), "3.9");
        assert_eq!(fmt_ratio(2.96, 3.0), "2.96");
        assert_eq!(fmt_ratio(7.04, 4.5), "7.0");
    }
}

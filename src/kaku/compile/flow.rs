//! Flex and grid layout: boards with `layout=` place their children.
//!
//! Penpot stores every child's box next to the layout settings, so the
//! compiler works the boxes out the way Penpot does: widths first (texts
//! wrap to them), then heights, then positions.

use serde_json::{Value, json};

use super::item::{Body, Item, round2};

/// How a shape's width or height is decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sizing {
    /// Its own size.
    #[default]
    Fix,
    /// The space its layout gives it.
    Fill,
    /// Its content (a board with a layout, a text).
    Hug,
}

impl Sizing {
    pub fn penpot(self) -> &'static str {
        match self {
            Sizing::Fix => "fix",
            Sizing::Fill => "fill",
            Sizing::Hug => "auto",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Row,
    Column,
    Grid,
}

/// Where a child sits across the line (flex) or in its cell (grid).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

impl Align {
    pub fn parse(s: &str) -> Option<Align> {
        Some(match s {
            "start" => Align::Start,
            "center" => Align::Center,
            "end" => Align::End,
            _ => return None,
        })
    }

    pub fn penpot(self) -> &'static str {
        match self {
            Align::Start => "start",
            Align::Center => "center",
            Align::End => "end",
        }
    }

    fn offset(self, free: f64) -> f64 {
        match self {
            Align::Start => 0.0,
            Align::Center => free / 2.0,
            Align::End => free,
        }
    }
}

/// How the free space along a line is shared out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    Between,
    Around,
    Evenly,
}

impl Justify {
    pub fn parse(s: &str) -> Option<Justify> {
        Some(match s {
            "start" => Justify::Start,
            "center" => Justify::Center,
            "end" => Justify::End,
            "space-between" => Justify::Between,
            "space-around" => Justify::Around,
            "space-evenly" => Justify::Evenly,
            _ => return None,
        })
    }

    pub fn penpot(self) -> &'static str {
        match self {
            Justify::Start => "start",
            Justify::Center => "center",
            Justify::End => "end",
            Justify::Between => "space-between",
            Justify::Around => "space-around",
            Justify::Evenly => "space-evenly",
        }
    }

    /// Space before the first of `n` items and between two of them, as
    /// Penpot shares it: `space` is the line's length less the items'
    /// sizes, and the gap is the least space between two items.
    fn spread(self, space: f64, n: usize, gap: f64) -> (f64, f64) {
        let k = n.max(1) as f64;
        let free = space - gap * (k - 1.0);
        match self {
            Justify::Start => (0.0, gap),
            Justify::Center => (free / 2.0, gap),
            Justify::End => (free, gap),
            Justify::Between if n > 1 => (0.0, gap.max(space / (k - 1.0))),
            Justify::Between => (0.0, gap),
            Justify::Around => {
                let s = gap.max(space / k);
                (s / 2.0, s)
            }
            Justify::Evenly => {
                let s = gap.max(space / (k + 1.0));
                (s, s)
            }
        }
    }
}

/// A grid column or row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Track {
    Fixed(f64),
    /// A share of the free space (`fr`).
    Flex(f64),
    Percent(f64),
    /// As big as its content.
    Auto,
}

impl Track {
    pub fn parse(s: &str) -> Option<Track> {
        let s = s.trim();
        let num = |t: &str| {
            t.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
        };
        if s == "auto" {
            return Some(Track::Auto);
        }
        if let Some(v) = s.strip_suffix("fr") {
            return num(v).filter(|v| *v > 0.0).map(Track::Flex);
        }
        if let Some(v) = s.strip_suffix('%') {
            return num(v).map(Track::Percent);
        }
        num(s).map(Track::Fixed)
    }

    pub fn penpot(self) -> Value {
        match self {
            Track::Fixed(v) => json!({"type": "fixed", "value": v}),
            Track::Flex(v) => json!({"type": "flex", "value": v}),
            Track::Percent(v) => json!({"type": "percent", "value": v}),
            Track::Auto => json!({"type": "auto", "value": null}),
        }
    }
}

/// A board's layout: `layout=` and the options that go with it.
#[derive(Debug, Clone)]
pub struct Lay {
    pub mode: Mode,
    pub wrap: bool,
    pub row_gap: f64,
    pub col_gap: f64,
    /// Top, right, bottom, left.
    pub pad: [f64; 4],
    pub align_items: Align,
    pub justify_content: Justify,
    /// Grid only: where children sit across their cell.
    pub justify_items: Align,
    pub cols: Vec<Track>,
    pub rows: Vec<Track>,
    /// Worked out by the last layout: flex lines (child indices), grid
    /// track counts and sizes.
    pub lines: Vec<Vec<usize>>,
    pub ncols: usize,
    pub nrows: usize,
    pub col_sizes: Vec<f64>,
    pub row_sizes: Vec<f64>,
}

impl Lay {
    pub fn new(mode: Mode) -> Lay {
        Lay {
            mode,
            wrap: false,
            row_gap: 0.0,
            col_gap: 0.0,
            pad: [0.0; 4],
            align_items: Align::Start,
            justify_content: Justify::Start,
            justify_items: Align::Start,
            cols: Vec::new(),
            rows: Vec::new(),
            lines: Vec::new(),
            ncols: 0,
            nrows: 0,
            col_sizes: Vec::new(),
            row_sizes: Vec::new(),
        }
    }

    /// The gap along the direction children follow each other.
    fn main_gap(&self) -> f64 {
        match self.mode {
            Mode::Column => self.row_gap,
            _ => self.col_gap,
        }
    }

    /// Penpot's layout attributes for the board.
    pub fn penpot(&self) -> Vec<(&'static str, Value)> {
        let [p1, p2, p3, p4] = self.pad;
        let padding_type = if p1 == p3 && p2 == p4 {
            "simple"
        } else {
            "multiple"
        };
        let mut out = vec![
            (
                "layout",
                json!(if self.mode == Mode::Grid {
                    "grid"
                } else {
                    "flex"
                }),
            ),
            (
                "layoutGap",
                json!({"rowGap": self.row_gap, "columnGap": self.col_gap}),
            ),
            ("layoutPaddingType", json!(padding_type)),
            (
                "layoutPadding",
                json!({"p1": p1, "p2": p2, "p3": p3, "p4": p4}),
            ),
            ("layoutAlignItems", json!(self.align_items.penpot())),
            ("layoutAlignContent", json!("start")),
        ];
        match self.mode {
            Mode::Row | Mode::Column => {
                let dir = if self.mode == Mode::Row {
                    "row"
                } else {
                    "column"
                };
                out.push(("layoutFlexDir", json!(dir)));
                out.push((
                    "layoutWrapType",
                    json!(if self.wrap { "wrap" } else { "nowrap" }),
                ));
                out.push(("layoutJustifyContent", json!(self.justify_content.penpot())));
            }
            Mode::Grid => {
                let track = |list: &[Track], n: usize| -> Value {
                    (0..n)
                        .map(|i| list.get(i).copied().unwrap_or(Track::Auto).penpot())
                        .collect()
                };
                out.push(("layoutGridDir", json!("row")));
                out.push(("layoutJustifyContent", json!("start")));
                out.push(("layoutJustifyItems", json!(self.justify_items.penpot())));
                out.push(("layoutGridColumns", track(&self.cols, self.ncols)));
                out.push(("layoutGridRows", track(&self.rows, self.nrows)));
            }
        }
        out
    }
}

/// A grid cell, 0-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub row: usize,
    pub col: usize,
    pub rows: usize,
    pub cols: usize,
    /// Placed with row=/col= rather than in order.
    pub manual: bool,
}

/// How a shape takes part in its board's layout.
#[derive(Debug, Clone, Default)]
pub struct Flow {
    pub w: Sizing,
    pub h: Sizing,
    /// Placed with X,Y, outside the layout.
    pub absolute: bool,
    pub align_self: Option<Align>,
    /// Grid only.
    pub justify_self: Option<Align>,
    /// 1-based, as written.
    pub row: Option<usize>,
    pub col: Option<usize>,
    /// Columns and rows spanned (0 means 1).
    pub span: (usize, usize),
    /// Where the last layout put it.
    pub cell: Option<Cell>,
}

/// Measures texts at a width.
pub trait Measure {
    /// Height of an auto-height text `w` wide.
    fn text_height(&self, content: &Value, w: f64) -> f64;
}

fn is_text(c: &Item) -> bool {
    matches!(c.body, Body::Text { .. })
}

fn in_flow(c: &Item) -> bool {
    !c.flow.absolute && !c.hidden
}

/// Shapes a layout may resize; the others keep their size.
fn resizable(c: &Item) -> bool {
    c.rot == 0.0
        && matches!(
            c.body,
            Body::Rect | Body::Ellipse | Body::Text { .. } | Body::Board { .. }
        )
}

/// The box a layout moves: (x, y, w, h).
fn outer(c: &Item) -> (f64, f64, f64, f64) {
    if resizable(c) {
        (c.x, c.y, c.w, c.h)
    } else {
        c.bounds()
    }
}

fn move_to(c: &mut Item, x: f64, y: f64) {
    let (ox, oy, _, _) = outer(c);
    c.translate(round2(x) - ox, round2(y) - oy);
}

fn kids(c: &Item) -> &[Item] {
    c.children()
}

fn kids_mut(c: &mut Item) -> &mut [Item] {
    match c.children_mut() {
        Some(ch) => ch,
        None => &mut [],
    }
}

/// The children taking part in the layout.
fn flowing(c: &Item) -> Vec<usize> {
    kids(c)
        .iter()
        .enumerate()
        .filter(|(_, k)| in_flow(k))
        .map(|(i, _)| i)
        .collect()
}

/// Lay out `c` and everything in it from scratch.
pub fn refresh(c: &mut Item, m: &dyn Measure) {
    if c.lay.is_some() {
        run(c, m);
    } else {
        for k in kids_mut(c) {
            refresh(k, m);
        }
    }
}

/// Lay out a board with a layout whose own size is fixed or hugs.
fn run(c: &mut Item, m: &dyn Measure) {
    let w = if c.flow.w == Sizing::Hug {
        intrinsic_w(c)
    } else {
        c.w
    };
    set_w(c, w, m);
    let h = if c.flow.h == Sizing::Hug {
        intrinsic_h(c)
    } else {
        c.h
    };
    set_h(c, h);
    place(c);
}

/// The least width `c` takes: what it needs, or nothing for a shape that
/// fills (as in Penpot, where such a shape's minimum is 0).
fn intrinsic_w(c: &Item) -> f64 {
    match &c.lay {
        _ if c.flow.w == Sizing::Fill => 0.0,
        Some(l) if c.flow.w == Sizing::Hug => content_w(c, l) + l.pad[1] + l.pad[3],
        _ => outer(c).2,
    }
}

fn content_w(c: &Item, l: &Lay) -> f64 {
    let ix = flowing(c);
    let ch = kids(c);
    match l.mode {
        Mode::Row => {
            let sum: f64 = ix.iter().map(|&i| intrinsic_w(&ch[i])).sum();
            sum + l.col_gap * ix.len().saturating_sub(1) as f64
        }
        Mode::Column => ix.iter().map(|&i| intrinsic_w(&ch[i])).fold(0.0, f64::max),
        Mode::Grid => {
            let (cells, ncols, _) = grid_cells(c, l);
            let items: Vec<(usize, usize, f64)> = cells
                .iter()
                .map(|(i, cell)| (cell.col, cell.cols, intrinsic_w(&ch[*i])))
                .collect();
            let sizes = tracks(&l.cols, ncols, &items, None, l.col_gap);
            sizes.iter().sum::<f64>() + l.col_gap * ncols.saturating_sub(1) as f64
        }
    }
}

/// The least height `c` takes (widths are known). A board with a layout
/// that fills is never shorter than its content (CSS's `min-height: auto`;
/// kaku writes it to Penpot as the board's minimum height), so cards that
/// fill a grid's rows make the rows as tall as the tallest card.
fn intrinsic_h(c: &Item) -> f64 {
    match &c.lay {
        Some(l) if c.flow.h != Sizing::Fix => content_h(c, l) + l.pad[0] + l.pad[2],
        _ if c.flow.h == Sizing::Fill => 0.0,
        _ => outer(c).3,
    }
}

/// The least height of a board with a layout that fills, when it has one.
pub(super) fn min_h(c: &Item) -> Option<f64> {
    (c.flow.h == Sizing::Fill && c.lay.is_some()).then(|| round2(intrinsic_h(c)))
}

fn content_h(c: &Item, l: &Lay) -> f64 {
    let ch = kids(c);
    match l.mode {
        Mode::Column => {
            let ix = flowing(c);
            let sum: f64 = ix.iter().map(|&i| intrinsic_h(&ch[i])).sum();
            sum + l.row_gap * ix.len().saturating_sub(1) as f64
        }
        Mode::Row => {
            let lines: f64 = l
                .lines
                .iter()
                .map(|line| {
                    line.iter()
                        .map(|&i| intrinsic_h(&ch[i]))
                        .fold(0.0, f64::max)
                })
                .sum();
            lines + l.row_gap * l.lines.len().saturating_sub(1) as f64
        }
        Mode::Grid => {
            let sizes = tracks(&l.rows, l.nrows, &row_items(c), None, l.row_gap);
            sizes.iter().sum::<f64>() + l.row_gap * l.nrows.saturating_sub(1) as f64
        }
    }
}

/// (first row, rows spanned, height) of each child placed in the grid.
fn row_items(c: &Item) -> Vec<(usize, usize, f64)> {
    kids(c)
        .iter()
        .filter(|k| in_flow(k))
        .filter_map(|k| {
            k.flow
                .cell
                .map(|cell| (cell.row, cell.rows, intrinsic_h(k)))
        })
        .collect()
}

/// Give `c` its width, and its children theirs.
fn set_w(c: &mut Item, w: f64, m: &dyn Measure) {
    let w = round2(w);
    if resizable(c) && (c.w - w).abs() > 1e-9 {
        c.w = w;
        if let Body::Text { content, grow } = &c.body
            && *grow == "auto-height"
        {
            c.h = m.text_height(content, w);
        }
    }
    let Some(mut l) = c.lay.take() else {
        for k in kids_mut(c) {
            refresh(k, m);
        }
        return;
    };
    let hug = c.flow.w == Sizing::Hug;
    let inner = c.w - l.pad[1] - l.pad[3];
    let ix = flowing(c);
    let mut targets: Vec<(usize, f64)> = Vec::new();
    match l.mode {
        Mode::Row => {
            let base: Vec<f64> = ix.iter().map(|&i| intrinsic_w(&kids(c)[i])).collect();
            let mut lines: Vec<Vec<usize>> = Vec::new();
            let mut used = 0.0;
            for (k, &i) in ix.iter().enumerate() {
                let start_new = match lines.last() {
                    None => true,
                    Some(line) => {
                        l.wrap && !line.is_empty() && used + l.col_gap + base[k] > inner + 1e-6
                    }
                };
                if start_new {
                    lines.push(Vec::new());
                    used = base[k];
                } else {
                    used += l.col_gap + base[k];
                }
                lines.last_mut().unwrap().push(i);
            }
            for line in &lines {
                let fills = line
                    .iter()
                    .filter(|&&i| kids(c)[i].flow.w == Sizing::Fill)
                    .count();
                let fixed: f64 = line
                    .iter()
                    .filter(|&&i| kids(c)[i].flow.w != Sizing::Fill)
                    .map(|&i| intrinsic_w(&kids(c)[i]))
                    .sum();
                let gaps = l.col_gap * line.len().saturating_sub(1) as f64;
                let share = ((inner - fixed - gaps) / fills.max(1) as f64).max(0.0);
                for &i in line {
                    let k = &kids(c)[i];
                    let t = if k.flow.w == Sizing::Fill && !hug {
                        share
                    } else {
                        intrinsic_w(k)
                    };
                    targets.push((i, t));
                }
            }
            l.lines = lines;
        }
        Mode::Column => {
            for &i in &ix {
                let k = &kids(c)[i];
                let t = if k.flow.w == Sizing::Fill {
                    inner
                } else {
                    intrinsic_w(k)
                };
                targets.push((i, t));
            }
            l.lines = vec![ix.clone()];
        }
        Mode::Grid => {
            let (cells, ncols, nrows) = grid_cells(c, &l);
            for k in kids_mut(c) {
                k.flow.cell = None;
            }
            for (i, cell) in &cells {
                kids_mut(c)[*i].flow.cell = Some(*cell);
            }
            let items: Vec<(usize, usize, f64)> = cells
                .iter()
                .map(|(i, cell)| (cell.col, cell.cols, intrinsic_w(&kids(c)[*i])))
                .collect();
            let avail = (!hug).then_some(inner);
            l.col_sizes = tracks(&l.cols, ncols, &items, avail, l.col_gap);
            (l.ncols, l.nrows) = (ncols, nrows);
            for (i, cell) in &cells {
                let k = &kids(c)[*i];
                let t = if k.flow.w == Sizing::Fill {
                    span(&l.col_sizes, cell.col, cell.cols, l.col_gap)
                } else {
                    intrinsic_w(k)
                };
                targets.push((*i, t));
            }
        }
    }
    // Children outside the layout keep their own size.
    for (i, k) in kids(c).iter().enumerate() {
        if !in_flow(k) {
            targets.push((i, intrinsic_w(k)));
        }
    }
    for (i, t) in targets {
        set_w(&mut kids_mut(c)[i], t, m);
    }
    c.lay = Some(l);
}

/// Give `c` its height, and its children theirs.
fn set_h(c: &mut Item, h: f64) {
    // A text's height follows from its width.
    if resizable(c) && !is_text(c) {
        c.h = round2(h);
    }
    let Some(mut l) = c.lay.take() else {
        return;
    };
    let hug = c.flow.h == Sizing::Hug;
    let inner = c.h - l.pad[0] - l.pad[2];
    let mut targets: Vec<(usize, f64)> = Vec::new();
    match l.mode {
        Mode::Column => {
            let ix = flowing(c);
            let fills = ix
                .iter()
                .filter(|&&i| kids(c)[i].flow.h == Sizing::Fill)
                .count();
            let fixed: f64 = ix
                .iter()
                .filter(|&&i| kids(c)[i].flow.h != Sizing::Fill)
                .map(|&i| intrinsic_h(&kids(c)[i]))
                .sum();
            let gaps = l.row_gap * ix.len().saturating_sub(1) as f64;
            let share = ((inner - fixed - gaps) / fills.max(1) as f64).max(0.0);
            for &i in &ix {
                let k = &kids(c)[i];
                let t = if k.flow.h == Sizing::Fill && !hug {
                    share.max(intrinsic_h(k))
                } else {
                    intrinsic_h(k)
                };
                targets.push((i, t));
            }
        }
        Mode::Row => {
            let single = l.lines.len() == 1 && !hug;
            for line in &l.lines {
                let line_h = if single {
                    inner
                } else {
                    line.iter()
                        .map(|&i| intrinsic_h(&kids(c)[i]))
                        .fold(0.0, f64::max)
                };
                for &i in line {
                    let k = &kids(c)[i];
                    let t = if k.flow.h == Sizing::Fill {
                        line_h.max(intrinsic_h(k))
                    } else {
                        intrinsic_h(k)
                    };
                    targets.push((i, t));
                }
            }
        }
        Mode::Grid => {
            let avail = (!hug).then_some(inner);
            l.row_sizes = tracks(&l.rows, l.nrows, &row_items(c), avail, l.row_gap);
            for (i, k) in kids(c).iter().enumerate() {
                let Some(cell) = k.flow.cell.filter(|_| in_flow(k)) else {
                    continue;
                };
                let t = if k.flow.h == Sizing::Fill {
                    span(&l.row_sizes, cell.row, cell.rows, l.row_gap).max(intrinsic_h(k))
                } else {
                    intrinsic_h(k)
                };
                targets.push((i, t));
            }
        }
    }
    for (i, k) in kids(c).iter().enumerate() {
        if !in_flow(k) {
            targets.push((i, intrinsic_h(k)));
        }
    }
    for (i, t) in targets {
        set_h(&mut kids_mut(c)[i], t);
    }
    c.lay = Some(l);
}

/// Move `c`'s children to their places (sizes are known).
fn place(c: &mut Item) {
    let Some(l) = c.lay.take() else {
        return;
    };
    let (x0, y0) = (c.x + l.pad[3], c.y + l.pad[0]);
    let inner_w = c.w - l.pad[1] - l.pad[3];
    let inner_h = c.h - l.pad[0] - l.pad[2];
    match l.mode {
        Mode::Row | Mode::Column => {
            let row = l.mode == Mode::Row;
            let (main_size, cross_size) = if row {
                (inner_w, inner_h)
            } else {
                (inner_h, inner_w)
            };
            let size = |k: &Item| {
                let (_, _, w, h) = outer(k);
                if row { (w, h) } else { (h, w) }
            };
            let single = l.lines.len() == 1;
            let mut cross = 0.0;
            for line in &l.lines {
                let line_cross = if single {
                    cross_size
                } else {
                    line.iter()
                        .map(|&i| size(&kids(c)[i]).1)
                        .fold(0.0, f64::max)
                };
                let used: f64 = line.iter().map(|&i| size(&kids(c)[i]).0).sum();
                let (lead, step) =
                    l.justify_content
                        .spread(main_size - used, line.len(), l.main_gap());
                let mut main = lead;
                for &i in line {
                    let k = &mut kids_mut(c)[i];
                    let (km, kc) = size(k);
                    let align = k.flow.align_self.unwrap_or(l.align_items);
                    let off = cross + align.offset(line_cross - kc);
                    if row {
                        move_to(k, x0 + main, y0 + off);
                    } else {
                        move_to(k, x0 + off, y0 + main);
                    }
                    main += km + step;
                }
                cross += line_cross + l.row_gap;
            }
        }
        Mode::Grid => {
            let starts = |sizes: &[f64], gap: f64| -> Vec<f64> {
                let mut out = Vec::with_capacity(sizes.len());
                let mut at = 0.0;
                for s in sizes {
                    out.push(at);
                    at += s + gap;
                }
                out
            };
            let xs = starts(&l.col_sizes, l.col_gap);
            let ys = starts(&l.row_sizes, l.row_gap);
            for k in kids_mut(c) {
                let Some(cell) = k.flow.cell.filter(|_| in_flow(k)) else {
                    continue;
                };
                let cw = span(&l.col_sizes, cell.col, cell.cols, l.col_gap);
                let chh = span(&l.row_sizes, cell.row, cell.rows, l.row_gap);
                let (_, _, w, h) = outer(k);
                let ax = k
                    .flow
                    .justify_self
                    .unwrap_or(l.justify_items)
                    .offset(cw - w);
                let ay = k.flow.align_self.unwrap_or(l.align_items).offset(chh - h);
                move_to(k, x0 + xs[cell.col] + ax, y0 + ys[cell.row] + ay);
            }
        }
    }
    for k in kids_mut(c) {
        place(k);
    }
    c.lay = Some(l);
}

/// Size of `n` tracks from `first`, with the gaps between them.
fn span(sizes: &[f64], first: usize, n: usize, gap: f64) -> f64 {
    let n = n.max(1);
    let end = (first + n).min(sizes.len());
    sizes[first.min(end)..end].iter().sum::<f64>() + gap * (n - 1) as f64
}

/// Track sizes, as Penpot works them out. `items` are (first track,
/// tracks spanned, least size). Content sizes `auto` and `fr` tracks;
/// `fr` tracks share what is left of `avail`, but never shrink below their
/// content. Without `avail` (a board that hugs its content) every `fr` is
/// as big as the one that needs most.
fn tracks(
    list: &[Track],
    n: usize,
    items: &[(usize, usize, f64)],
    avail: Option<f64>,
    gap: f64,
) -> Vec<f64> {
    let track = |i: usize| list.get(i).copied().unwrap_or(Track::Auto);
    let mut size: Vec<f64> = (0..n)
        .map(|i| match (track(i), avail) {
            (Track::Fixed(v), _) => v,
            (Track::Percent(p), Some(a)) => a * p / 100.0,
            _ => 0.0,
        })
        .collect();
    let sized_by_content = |t: Track| {
        matches!(t, Track::Auto | Track::Flex(_))
            || (avail.is_none() && matches!(t, Track::Percent(_)))
    };
    for &(first, span, s) in items {
        if span.max(1) == 1 && first < n && sized_by_content(track(first)) {
            size[first] = size[first].max(s);
        }
    }
    // Shapes across several tracks with no `fr` among them widen the `auto` ones.
    for &(first, span, s) in items.iter().filter(|it| it.1 > 1) {
        let r = first..(first + span).min(n);
        if r.clone().any(|i| matches!(track(i), Track::Flex(_))) {
            continue;
        }
        let autos: Vec<usize> = r.clone().filter(|&i| track(i) == Track::Auto).collect();
        let have = r.map(|i| size[i]).sum::<f64>() + gap * (span - 1) as f64;
        if s > have && !autos.is_empty() {
            let add = (s - have) / autos.len() as f64;
            for i in autos {
                size[i] += add;
            }
        }
    }
    let mut open: Vec<(usize, f64)> = (0..n)
        .filter_map(|i| match track(i) {
            Track::Flex(v) => Some((i, v)),
            _ => None,
        })
        .collect();
    if open.is_empty() {
        return size;
    }
    match avail {
        None => {
            let unit = open.iter().map(|&(i, v)| size[i] / v).fold(0.0, f64::max);
            for (i, v) in open {
                size[i] = size[i].max(unit * v);
            }
        }
        Some(a) => {
            let taken: f64 = (0..n)
                .filter(|&i| !matches!(track(i), Track::Flex(_)))
                .map(|i| size[i])
                .sum();
            let mut free = (a - taken - gap * n.saturating_sub(1) as f64).max(0.0);
            // Tracks whose content needs more than their share keep it; the
            // others share what is left.
            loop {
                let total: f64 = open.iter().map(|(_, v)| v).sum();
                let unit = free / total;
                let (full, rest): (Vec<_>, Vec<_>) =
                    open.iter().partition(|&&(i, v)| size[i] > unit * v);
                if full.is_empty() {
                    for (i, v) in rest {
                        size[i] = unit * v;
                    }
                    break;
                }
                for (i, _) in full {
                    free = (free - size[i]).max(0.0);
                }
                if rest.is_empty() {
                    break;
                }
                open = rest;
            }
        }
    }
    size
}

/// Each flowing child's cell (child index, cell), and the number of
/// columns and rows. Children with row= and col= go first; the others
/// fill the free cells in order, row by row.
fn grid_cells(c: &Item, l: &Lay) -> (Vec<(usize, Cell)>, usize, usize) {
    let ncols = l.cols.len().max(1);
    let mut taken: Vec<Vec<bool>> = Vec::new();
    let fits = |taken: &Vec<Vec<bool>>, r: usize, col: usize, rows: usize, cols: usize| {
        (r..r + rows).all(|r| (col..col + cols).all(|cc| !taken.get(r).is_some_and(|row| row[cc])))
    };
    let take = |taken: &mut Vec<Vec<bool>>, cell: &Cell| {
        while taken.len() < cell.row + cell.rows {
            taken.push(vec![false; ncols]);
        }
        for row in &mut taken[cell.row..cell.row + cell.rows] {
            row[cell.col..cell.col + cell.cols].fill(true);
        }
    };
    let mut out = Vec::new();
    let ch = kids(c);
    let ix = flowing(c);
    let spans = |k: &Item| {
        let cols = k.flow.span.0.max(1).min(ncols);
        (cols, k.flow.span.1.max(1))
    };
    for &i in &ix {
        let k = &ch[i];
        if let (Some(r), Some(col)) = (k.flow.row, k.flow.col) {
            let (cols, rows) = spans(k);
            let col = (col - 1).min(ncols - cols);
            let cell = Cell {
                row: r - 1,
                col,
                rows,
                cols,
                manual: true,
            };
            take(&mut taken, &cell);
            out.push((i, cell));
        }
    }
    let mut cursor = (0usize, 0usize);
    for &i in &ix {
        let k = &ch[i];
        if k.flow.row.is_some() && k.flow.col.is_some() {
            continue;
        }
        let (cols, rows) = spans(k);
        let fixed_col = k.flow.col.map(|c| (c - 1).min(ncols - cols));
        let fixed_row = k.flow.row.map(|r| r - 1);
        let (mut r, mut col) = match (fixed_row, fixed_col) {
            (Some(r), _) => (r, 0),
            (None, Some(fc)) => (0, fc),
            (None, None) => cursor,
        };
        loop {
            if col + cols <= ncols && fits(&taken, r, col, rows, cols) {
                break;
            }
            if fixed_col.is_some() {
                r += 1;
            } else {
                col += 1;
                if col + cols > ncols {
                    // Next row (also when row= names a full row).
                    col = 0;
                    r += 1;
                }
            }
        }
        let cell = Cell {
            row: r,
            col,
            rows,
            cols,
            manual: k.flow.row.is_some() || k.flow.col.is_some(),
        };
        take(&mut taken, &cell);
        if fixed_row.is_none() && fixed_col.is_none() {
            cursor = (r, col + cols);
            if cursor.1 >= ncols {
                cursor = (r + 1, 0);
            }
        }
        out.push((i, cell));
    }
    let nrows = taken.len().max(l.rows.len());
    (out, ncols, nrows)
}

/// Penpot's grid cells: one per child, and an empty one for every free slot.
pub fn penpot_cells(
    l: &Lay,
    children: &[(&Flow, String)],
    id: &dyn Fn(usize, usize) -> String,
) -> Value {
    let self_align = |a: Option<Align>| a.map(Align::penpot).unwrap_or("auto");
    let mut cells = serde_json::Map::new();
    let mut taken = vec![vec![false; l.ncols]; l.nrows];
    for (flow, child) in children {
        let Some(cell) = flow.cell else { continue };
        for row in taken.iter_mut().skip(cell.row).take(cell.rows) {
            for t in row.iter_mut().skip(cell.col).take(cell.cols) {
                *t = true;
            }
        }
        let cid = id(cell.row, cell.col);
        cells.insert(
            cid.clone(),
            json!({"id": cid, "row": cell.row + 1, "rowSpan": cell.rows, "column": cell.col + 1,
                   "columnSpan": cell.cols, "position": if cell.manual { "manual" } else { "auto" },
                   "alignSelf": self_align(flow.align_self),
                   "justifySelf": self_align(flow.justify_self), "shapes": [child]}),
        );
    }
    for (r, row) in taken.iter().enumerate() {
        for (col, t) in row.iter().enumerate() {
            if *t {
                continue;
            }
            let cid = id(r, col);
            cells.insert(
                cid.clone(),
                json!({"id": cid, "row": r + 1, "rowSpan": 1, "column": col + 1, "columnSpan": 1,
                       "position": "auto", "alignSelf": "auto", "justifySelf": "auto", "shapes": []}),
            );
        }
    }
    Value::Object(cells)
}

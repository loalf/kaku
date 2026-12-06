//! Flex and grid layout options of boards and of their children, read into
//! `flow::Flow`.

use super::item::Item;
use super::options::{CHILD_KEYS, LAYOUT_KEYS, Props};
use super::*;

impl Compiler<'_> {
    /// A board's `layout=` and the options that go with it, and the tokens
    /// its gaps and padding link to.
    pub(super) fn layout_opts(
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
                _ if g.split(',').any(|v| parse_num(v).is_some_and(|v| v < 0.0)) => self.err(
                    line,
                    format!(
                        "gap can't be negative ('{g}'): to overlap shapes (a stack of avatars), place them with X,Y in a board without layout="
                    ),
                ),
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
    pub(super) fn sizing(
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
    pub(super) fn child_opts(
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

    pub(super) fn child_opt(
        &mut self,
        f: &mut Flow,
        key: &str,
        v: &str,
        line: usize,
        parent: Option<Mode>,
    ) {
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
    pub(super) fn check_cells(&mut self, board: &Item, l: &Lay) {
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
    /// that hugs its content, a shape that fills counts as nothing. A
    /// hidden shape takes no space anyway (a variant may hide it).
    pub(super) fn check_fills(&mut self, it: &Item) {
        if it.hidden {
            return;
        }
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
}

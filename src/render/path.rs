//! Path content handling (`app.common.types.path`).
//!
//! Path content is stored either as an SVG path string or as a list of
//! `{command, params}` segments with absolute coordinates.

use serde_json::Value;

use crate::geom::fmt_num;
use crate::model::de::value_f64;

fn param(params: &Value, k: &str) -> f64 {
    params.get(k).and_then(value_f64).unwrap_or(0.0)
}

/// Convert stored path content to an SVG `d` attribute.
pub fn to_svg_d(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(segments) => {
            let mut d = String::new();
            for seg in segments {
                let cmd = seg.get("command").and_then(|c| c.as_str()).unwrap_or("");
                let cmd = cmd.trim_start_matches(':');
                let p = seg.get("params").cloned().unwrap_or(Value::Null);
                match cmd {
                    "move-to" => d.push_str(&format!(
                        "M{},{}",
                        fmt_num(param(&p, "x")),
                        fmt_num(param(&p, "y"))
                    )),
                    "line-to" => d.push_str(&format!(
                        "L{},{}",
                        fmt_num(param(&p, "x")),
                        fmt_num(param(&p, "y"))
                    )),
                    "curve-to" => d.push_str(&format!(
                        "C{},{},{},{},{},{}",
                        fmt_num(param(&p, "c1x")),
                        fmt_num(param(&p, "c1y")),
                        fmt_num(param(&p, "c2x")),
                        fmt_num(param(&p, "c2y")),
                        fmt_num(param(&p, "x")),
                        fmt_num(param(&p, "y"))
                    )),
                    "close-path" => d.push('Z'),
                    _ => {}
                }
            }
            d
        }
        _ => String::new(),
    }
}

/// True when some subpath does not end where it started (`shape-with-open-path?`).
pub fn is_open(content: &Value) -> bool {
    let d = to_svg_d(content);
    subpaths_endpoints(&d)
        .iter()
        .any(|(start, end, closed)| !closed && !pt_eq(*start, *end))
}

fn pt_eq(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
}

/// A subpath's start, end, and whether it was explicitly closed.
type Subpath = ((f64, f64), (f64, f64), bool);

/// Walk an SVG path string and return its subpaths' endpoints.
fn subpaths_endpoints(d: &str) -> Vec<Subpath> {
    let tokens = tokenize(d);
    let mut out = Vec::new();
    let mut i = 0;
    let mut cur = (0.0, 0.0);
    let mut start = (0.0, 0.0);
    let mut open_sub: Option<((f64, f64), bool)> = None;
    let mut cmd = 'M';

    let flush = |out: &mut Vec<_>, sub: &mut Option<((f64, f64), bool)>, cur: (f64, f64)| {
        if let Some((s, closed)) = sub.take() {
            out.push((s, cur, closed));
        }
    };

    while i < tokens.len() {
        if let Tok::Cmd(c) = tokens[i] {
            cmd = c;
            i += 1;
            if c == 'Z' || c == 'z' {
                cur = start;
                if let Some(sub) = open_sub.as_mut() {
                    sub.1 = true;
                }
                continue;
            }
        }
        let nargs = match cmd.to_ascii_uppercase() {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' | 'Q' => 4,
            'A' => 7,
            _ => {
                i += 1;
                continue;
            }
        };
        let mut args = Vec::with_capacity(nargs);
        while args.len() < nargs {
            match tokens.get(i) {
                Some(Tok::Num(n)) => {
                    args.push(*n);
                    i += 1;
                }
                _ => break,
            }
        }
        if args.len() < nargs {
            // Malformed: skip to next command.
            while i < tokens.len() && !matches!(tokens[i], Tok::Cmd(_)) {
                i += 1;
            }
            continue;
        }
        let rel = cmd.is_ascii_lowercase();
        let (bx, by) = if rel { cur } else { (0.0, 0.0) };
        let end = match cmd.to_ascii_uppercase() {
            'H' => (if rel { cur.0 + args[0] } else { args[0] }, cur.1),
            'V' => (cur.0, if rel { cur.1 + args[0] } else { args[0] }),
            _ => (bx + args[nargs - 2], by + args[nargs - 1]),
        };
        if cmd == 'M' || cmd == 'm' {
            flush(&mut out, &mut open_sub, cur);
            start = end;
            open_sub = Some((end, false));
            // Subsequent implicit pairs are line-tos.
            cmd = if rel { 'l' } else { 'L' };
        } else if open_sub.is_none() {
            open_sub = Some((cur, false));
            start = cur;
        }
        cur = end;
    }
    flush(&mut out, &mut open_sub, cur);
    out
}

#[derive(Debug, Clone, Copy)]
enum Tok {
    Cmd(char),
    Num(f64),
}

fn tokenize(d: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let b = d.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        if c.is_ascii_alphabetic() && c != 'e' && c != 'E' {
            out.push(Tok::Cmd(c));
            i += 1;
        } else if c.is_ascii_digit() || c == '-' || c == '+' || c == '.' {
            let start = i;
            let mut seen_dot = false;
            let mut seen_e = false;
            if c == '-' || c == '+' {
                i += 1;
            }
            while i < b.len() {
                let ch = b[i] as char;
                if ch.is_ascii_digit() {
                    i += 1;
                } else if ch == '.' && !seen_dot && !seen_e {
                    seen_dot = true;
                    i += 1;
                } else if (ch == 'e' || ch == 'E') && !seen_e {
                    seen_e = true;
                    i += 1;
                    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
            if let Ok(n) = d[start..i].parse::<f64>() {
                out.push(Tok::Num(n));
            }
            if i == start {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Flatten an SVG path into closed polygons (curves sampled into lines).
pub fn flatten(d: &str) -> Vec<Vec<[f64; 2]>> {
    let tokens = tokenize(d);
    let mut out: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut cur_poly: Vec<[f64; 2]> = Vec::new();
    let mut cur = (0.0f64, 0.0f64);
    let mut start = cur;
    let mut last_ctrl: Option<(f64, f64)> = None;
    let mut cmd = 'M';
    let mut i = 0;

    fn cubic(
        p0: (f64, f64),
        c1: (f64, f64),
        c2: (f64, f64),
        p3: (f64, f64),
        poly: &mut Vec<[f64; 2]>,
    ) {
        let len = ((c1.0 - p0.0).hypot(c1.1 - p0.1)
            + (c2.0 - c1.0).hypot(c2.1 - c1.1)
            + (p3.0 - c2.0).hypot(p3.1 - c2.1))
        .max(1.0);
        let n = (len / 2.0).ceil().clamp(4.0, 128.0) as usize;
        for k in 1..=n {
            let t = k as f64 / n as f64;
            let mt = 1.0 - t;
            let a = mt * mt * mt;
            let b = 3.0 * mt * mt * t;
            let c = 3.0 * mt * t * t;
            let e = t * t * t;
            poly.push([
                a * p0.0 + b * c1.0 + c * c2.0 + e * p3.0,
                a * p0.1 + b * c1.1 + c * c2.1 + e * p3.1,
            ]);
        }
    }
    let flush = |out: &mut Vec<Vec<[f64; 2]>>, poly: &mut Vec<[f64; 2]>| {
        if poly.len() >= 3 {
            out.push(std::mem::take(poly));
        } else {
            poly.clear();
        }
    };

    while i < tokens.len() {
        if let Tok::Cmd(c) = tokens[i] {
            cmd = c;
            i += 1;
            if c == 'Z' || c == 'z' {
                flush(&mut out, &mut cur_poly);
                cur = start;
                last_ctrl = None;
                continue;
            }
        }
        let up = cmd.to_ascii_uppercase();
        let nargs = match up {
            'M' | 'L' | 'T' => 2,
            'H' | 'V' => 1,
            'C' => 6,
            'S' | 'Q' => 4,
            'A' => 7,
            _ => {
                i += 1;
                continue;
            }
        };
        let mut a = Vec::with_capacity(nargs);
        while a.len() < nargs {
            match tokens.get(i) {
                Some(Tok::Num(n)) => {
                    a.push(*n);
                    i += 1;
                }
                _ => break,
            }
        }
        if a.len() < nargs {
            while i < tokens.len() && !matches!(tokens[i], Tok::Cmd(_)) {
                i += 1;
            }
            continue;
        }
        let rel = cmd.is_ascii_lowercase();
        let pt = |x: f64, y: f64| if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
        if up == 'M' {
            flush(&mut out, &mut cur_poly);
            cur = pt(a[0], a[1]);
            start = cur;
            cur_poly.push([cur.0, cur.1]);
            cmd = if rel { 'l' } else { 'L' };
            last_ctrl = None;
            continue;
        }
        if cur_poly.is_empty() {
            cur_poly.push([cur.0, cur.1]);
        }
        match up {
            'L' | 'T' => {
                cur = pt(a[0], a[1]);
                cur_poly.push([cur.0, cur.1]);
                last_ctrl = None;
            }
            'H' => {
                cur = (if rel { cur.0 + a[0] } else { a[0] }, cur.1);
                cur_poly.push([cur.0, cur.1]);
                last_ctrl = None;
            }
            'V' => {
                cur = (cur.0, if rel { cur.1 + a[0] } else { a[0] });
                cur_poly.push([cur.0, cur.1]);
                last_ctrl = None;
            }
            'C' => {
                let (c1, c2, p) = (pt(a[0], a[1]), pt(a[2], a[3]), pt(a[4], a[5]));
                cubic(cur, c1, c2, p, &mut cur_poly);
                last_ctrl = Some(c2);
                cur = p;
            }
            'S' => {
                let c1 = last_ctrl
                    .map(|c| (2.0 * cur.0 - c.0, 2.0 * cur.1 - c.1))
                    .unwrap_or(cur);
                let (c2, p) = (pt(a[0], a[1]), pt(a[2], a[3]));
                cubic(cur, c1, c2, p, &mut cur_poly);
                last_ctrl = Some(c2);
                cur = p;
            }
            'Q' => {
                let (q, p) = (pt(a[0], a[1]), pt(a[2], a[3]));
                let c1 = (
                    cur.0 + 2.0 / 3.0 * (q.0 - cur.0),
                    cur.1 + 2.0 / 3.0 * (q.1 - cur.1),
                );
                let c2 = (p.0 + 2.0 / 3.0 * (q.0 - p.0), p.1 + 2.0 / 3.0 * (q.1 - p.1));
                cubic(cur, c1, c2, p, &mut cur_poly);
                last_ctrl = None;
                cur = p;
            }
            'A' => {
                cur = pt(a[5], a[6]);
                cur_poly.push([cur.0, cur.1]);
                last_ctrl = None;
            }
            _ => {}
        }
    }
    flush(&mut out, &mut cur_poly);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn segments_to_d() {
        let c = json!([
            {"command": "move-to", "params": {"x": 0, "y": 0}},
            {"command": "line-to", "params": {"x": 10, "y": 0}},
            {"command": "curve-to", "params": {"c1x": 1, "c1y": 2, "c2x": 3, "c2y": 4, "x": 5, "y": 6}},
            {"command": "close-path", "params": {}}
        ]);
        assert_eq!(to_svg_d(&c), "M0,0L10,0C1,2,3,4,5,6Z");
        assert!(!is_open(&c));
    }

    #[test]
    fn open_and_closed() {
        assert!(is_open(&json!("M0,0L10,10")));
        assert!(!is_open(&json!("M0,0L10,10L0,0")));
        assert!(!is_open(&json!("M0 0 l10 10 l-10 -10")));
        assert!(is_open(&json!("M0,0L10,10ZM20,20L30,30")));
        assert!(!is_open(&json!("M0,0 h10 v10 h-10 z")));
    }
}

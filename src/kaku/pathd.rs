//! SVG path data normalized to absolute move / line / cubic / close segments,
//! so paths can be moved, mirrored and rotated by mapping their points.

use std::f64::consts::{PI, TAU};

use crate::geom::push_num;

pub type P = (f64, f64);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    M(P),
    L(P),
    C(P, P, P),
    Z,
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl Lexer<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len()
            && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',')
        {
            self.i += 1;
        }
    }

    fn at_end(&mut self) -> bool {
        self.skip();
        self.i >= self.s.len()
    }

    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.s.get(self.i)?;
        if c.is_ascii_alphabetic() && c != b'e' && c != b'E' {
            self.i += 1;
            Some(c)
        } else {
            None
        }
    }

    fn number(&mut self) -> Result<f64, String> {
        self.skip();
        if self.i >= self.s.len() {
            return Err("path data ends in the middle of a command (missing numbers)".into());
        }
        let start = self.i;
        let s = self.s;
        if self.i < s.len() && (s[self.i] == b'-' || s[self.i] == b'+') {
            self.i += 1;
        }
        while self.i < s.len() && s[self.i].is_ascii_digit() {
            self.i += 1;
        }
        if self.i < s.len() && s[self.i] == b'.' {
            self.i += 1;
            while self.i < s.len() && s[self.i].is_ascii_digit() {
                self.i += 1;
            }
        }
        if self.i < s.len() && (s[self.i] == b'e' || s[self.i] == b'E') {
            let save = self.i;
            self.i += 1;
            if self.i < s.len() && (s[self.i] == b'-' || s[self.i] == b'+') {
                self.i += 1;
            }
            if self.i < s.len() && s[self.i].is_ascii_digit() {
                while self.i < s.len() && s[self.i].is_ascii_digit() {
                    self.i += 1;
                }
            } else {
                self.i = save;
            }
        }
        let text = std::str::from_utf8(&s[start..self.i]).unwrap_or("");
        text.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| {
                let near: String =
                    String::from_utf8_lossy(&s[start..(start + 8).min(s.len())]).into();
                format!("expected a number in path data near '{near}'")
            })
    }

    fn point(&mut self) -> Result<P, String> {
        Ok((self.number()?, self.number()?))
    }

    fn flag(&mut self) -> Result<bool, String> {
        self.skip();
        match self.s.get(self.i) {
            Some(b'0') => {
                self.i += 1;
                Ok(false)
            }
            Some(b'1') => {
                self.i += 1;
                Ok(true)
            }
            _ => Err("expected an arc flag (0 or 1) in path data".into()),
        }
    }
}

fn add(a: P, b: P) -> P {
    (a.0 + b.0, a.1 + b.1)
}

fn reflect(ctrl: Option<P>, cur: P) -> P {
    match ctrl {
        Some(c) => (2.0 * cur.0 - c.0, 2.0 * cur.1 - c.1),
        None => cur,
    }
}

fn quad(p0: P, q: P, p: P) -> Seg {
    Seg::C(
        (
            p0.0 + 2.0 / 3.0 * (q.0 - p0.0),
            p0.1 + 2.0 / 3.0 * (q.1 - p0.1),
        ),
        (p.0 + 2.0 / 3.0 * (q.0 - p.0), p.1 + 2.0 / 3.0 * (q.1 - p.1)),
        p,
    )
}

/// SVG elliptical arc as cubic segments (SVG implementation notes, F.6).
#[allow(clippy::too_many_arguments)]
fn arc(p0: P, rx: f64, ry: f64, phi_deg: f64, large: bool, sweep: bool, p1: P, out: &mut Vec<Seg>) {
    if p0 == p1 {
        return;
    }
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-9 || ry < 1e-9 {
        out.push(Seg::L(p1));
        return;
    }
    let phi = phi_deg.to_radians();
    let (sin, cos) = phi.sin_cos();
    let dx2 = (p0.0 - p1.0) / 2.0;
    let dy2 = (p0.1 - p1.1) / 2.0;
    let x1p = cos * dx2 + sin * dy2;
    let y1p = -sin * dx2 + cos * dy2;
    let lambda = x1p * x1p / (rx * rx) + y1p * y1p / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let mut coef = if den > 0.0 {
        (num / den).max(0.0).sqrt()
    } else {
        0.0
    };
    if large == sweep {
        coef = -coef;
    }
    let cxp = coef * rx * y1p / ry;
    let cyp = -coef * ry * x1p / rx;
    let cx = cos * cxp - sin * cyp + (p0.0 + p1.0) / 2.0;
    let cy = sin * cxp + cos * cyp + (p0.1 + p1.1) / 2.0;
    let angle = |u: P, v: P| (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1);
    let u = ((x1p - cxp) / rx, (y1p - cyp) / ry);
    let v = ((-x1p - cxp) / rx, (-y1p - cyp) / ry);
    let theta1 = angle((1.0, 0.0), u);
    let mut dtheta = angle(u, v);
    if !sweep && dtheta > 0.0 {
        dtheta -= TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += TAU;
    }
    let n = (dtheta.abs() / (PI / 2.0)).ceil().max(1.0) as usize;
    let delta = dtheta / n as f64;
    let t = 4.0 / 3.0 * (delta / 4.0).tan();
    let point = |a: f64| {
        let (s, c) = a.sin_cos();
        (
            cx + rx * c * cos - ry * s * sin,
            cy + rx * c * sin + ry * s * cos,
        )
    };
    let deriv = |a: f64| {
        let (s, c) = a.sin_cos();
        (-rx * s * cos - ry * c * sin, -rx * s * sin + ry * c * cos)
    };
    for k in 0..n {
        let a1 = theta1 + k as f64 * delta;
        let a2 = a1 + delta;
        let (e1, e2) = (point(a1), point(a2));
        let (d1, d2) = (deriv(a1), deriv(a2));
        let end = if k == n - 1 { p1 } else { e2 };
        out.push(Seg::C(
            (e1.0 + t * d1.0, e1.1 + t * d1.1),
            (e2.0 - t * d2.0, e2.1 - t * d2.1),
            end,
        ));
    }
}

pub fn parse(d: &str) -> Result<Vec<Seg>, String> {
    let mut lx = Lexer {
        s: d.as_bytes(),
        i: 0,
    };
    let mut out = Vec::new();
    let mut cur: P = (0.0, 0.0);
    let mut start: P = (0.0, 0.0);
    let mut last_c: Option<P> = None;
    let mut last_q: Option<P> = None;
    let mut cmd: Option<u8> = None;
    loop {
        if let Some(c) = lx.command() {
            cmd = Some(c);
        } else if lx.at_end() {
            break;
        } else {
            match cmd {
                None => return Err("path data must start with M".into()),
                Some(b'Z') | Some(b'z') => {
                    return Err("unexpected number after Z in path data".into());
                }
                _ => {}
            }
        }
        let c = cmd.unwrap();
        if out.is_empty() && !matches!(c, b'M' | b'm') {
            return Err("path data must start with M".into());
        }
        let rel = c.is_ascii_lowercase();
        let base = if rel { cur } else { (0.0, 0.0) };
        let (mut next_c, mut next_q) = (None, None);
        match c.to_ascii_uppercase() {
            b'M' => {
                let p = add(base, lx.point()?);
                out.push(Seg::M(p));
                cur = p;
                start = p;
                cmd = Some(if rel { b'l' } else { b'L' });
            }
            b'L' => {
                let p = add(base, lx.point()?);
                out.push(Seg::L(p));
                cur = p;
            }
            b'H' => {
                let x = lx.number()? + base.0;
                cur = (x, cur.1);
                out.push(Seg::L(cur));
            }
            b'V' => {
                let y = lx.number()? + base.1;
                cur = (cur.0, y);
                out.push(Seg::L(cur));
            }
            b'C' => {
                let c1 = add(base, lx.point()?);
                let c2 = add(base, lx.point()?);
                let p = add(base, lx.point()?);
                out.push(Seg::C(c1, c2, p));
                next_c = Some(c2);
                cur = p;
            }
            b'S' => {
                let c1 = reflect(last_c, cur);
                let c2 = add(base, lx.point()?);
                let p = add(base, lx.point()?);
                out.push(Seg::C(c1, c2, p));
                next_c = Some(c2);
                cur = p;
            }
            b'Q' => {
                let q = add(base, lx.point()?);
                let p = add(base, lx.point()?);
                out.push(quad(cur, q, p));
                next_q = Some(q);
                cur = p;
            }
            b'T' => {
                let q = reflect(last_q, cur);
                let p = add(base, lx.point()?);
                out.push(quad(cur, q, p));
                next_q = Some(q);
                cur = p;
            }
            b'A' => {
                let rx = lx.number()?;
                let ry = lx.number()?;
                let rot = lx.number()?;
                let large = lx.flag()?;
                let sweep = lx.flag()?;
                let p = add(base, lx.point()?);
                arc(cur, rx, ry, rot, large, sweep, p, &mut out);
                cur = p;
            }
            b'Z' => {
                out.push(Seg::Z);
                cur = start;
            }
            other => return Err(format!("unknown path command '{}'", other as char)),
        }
        last_c = next_c;
        last_q = next_q;
    }
    if out.is_empty() {
        return Err("empty path data".into());
    }
    Ok(out)
}

/// The segments as SVG path data. Drawings have many long paths, so this
/// writes into one `String` rather than formatting each point on its own.
pub fn to_d(segs: &[Seg]) -> String {
    fn point(d: &mut String, (x, y): P) {
        push_num(d, x);
        d.push(',');
        push_num(d, y);
    }
    let mut d = String::new();
    for s in segs {
        match *s {
            Seg::M(a) => {
                d.push('M');
                point(&mut d, a);
            }
            Seg::L(a) => {
                d.push('L');
                point(&mut d, a);
            }
            Seg::C(a, b, c) => {
                d.push('C');
                point(&mut d, a);
                d.push(',');
                point(&mut d, b);
                d.push(',');
                point(&mut d, c);
            }
            Seg::Z => d.push('Z'),
        }
    }
    d
}

pub fn map(segs: &[Seg], f: impl Fn(P) -> P) -> Vec<Seg> {
    segs.iter()
        .map(|s| match *s {
            Seg::M(a) => Seg::M(f(a)),
            Seg::L(a) => Seg::L(f(a)),
            Seg::C(a, b, c) => Seg::C(f(a), f(b), f(c)),
            Seg::Z => Seg::Z,
        })
        .collect()
}

/// Points along the path (curves sampled), for bounds.
pub fn sample(segs: &[Seg]) -> Vec<P> {
    let mut pts = Vec::new();
    let mut cur = (0.0, 0.0);
    let mut start = (0.0, 0.0);
    for s in segs {
        match *s {
            Seg::M(a) => {
                cur = a;
                start = a;
                pts.push(a);
            }
            Seg::L(a) => {
                cur = a;
                pts.push(a);
            }
            Seg::C(c1, c2, p) => {
                for k in 1..=24 {
                    let t = k as f64 / 24.0;
                    let mt = 1.0 - t;
                    let (a, b, c, d) =
                        (mt * mt * mt, 3.0 * mt * mt * t, 3.0 * mt * t * t, t * t * t);
                    pts.push((
                        a * cur.0 + b * c1.0 + c * c2.0 + d * p.0,
                        a * cur.1 + b * c1.1 + c * c2.1 + d * p.1,
                    ));
                }
                cur = p;
            }
            Seg::Z => cur = start,
        }
    }
    pts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_and_shorthand() {
        let s = parse("m10 10 h5 v5 l-5 0 z").unwrap();
        assert_eq!(
            s,
            vec![
                Seg::M((10.0, 10.0)),
                Seg::L((15.0, 10.0)),
                Seg::L((15.0, 15.0)),
                Seg::L((10.0, 15.0)),
                Seg::Z
            ]
        );
        // Implicit lineto after moveto, compact numbers.
        let s = parse("M0,0 10,0 10-10").unwrap();
        assert_eq!(s[2], Seg::L((10.0, -10.0)));
        let s = parse("M0 0Q5 10 10 0T20 0").unwrap();
        assert_eq!(s.len(), 3);
    }

    #[test]
    fn arcs_end_where_asked() {
        let s = parse("M0,0 A10,10 0 0 1 20,0").unwrap();
        let Seg::C(_, _, end) = *s.last().unwrap() else {
            panic!()
        };
        assert_eq!(end, (20.0, 0.0));
        // A half circle bulges 10 up (sweep=1 goes clockwise on screen, i.e. through y<0).
        let min_y = sample(&s).iter().map(|p| p.1).fold(f64::MAX, f64::min);
        assert!((min_y + 10.0).abs() < 0.1, "{min_y}");
        assert!(parse("M0,0 A10,10 0 01 20,0").is_ok());
    }

    #[test]
    fn writes_path_data() {
        let segs = [
            Seg::M((0.0, -0.0)),
            Seg::L((10.5, f64::NAN)),
            Seg::C((1.0, 2.0), (3.123_456_789, -4.0), (5.0, 6.0)),
            Seg::Z,
        ];
        assert_eq!(to_d(&segs), "M0,0L10.5,0C1,2,3.123457,-4,5,6Z");
    }

    #[test]
    fn errors() {
        assert!(parse("L1,1").is_err());
        assert!(parse("M1").is_err());
        assert!(parse("M0,0 K1,1").is_err());
    }
}

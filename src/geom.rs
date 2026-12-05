//! Minimal 2D geometry used by the renderer (mirrors `app.common.geom.*`).

use std::fmt::Write;

use serde::Deserialize;

use crate::model::de;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Point {
    #[serde(deserialize_with = "de::f64")]
    pub x: f64,
    #[serde(deserialize_with = "de::f64")]
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl<'de> Deserialize<'de> for Rect {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default, deserialize_with = "de::f64")]
            x: f64,
            #[serde(default, deserialize_with = "de::f64")]
            y: f64,
            #[serde(default, deserialize_with = "de::f64")]
            width: f64,
            #[serde(default, deserialize_with = "de::f64")]
            height: f64,
        }
        let r = Raw::deserialize(d)?;
        Ok(Rect::new(r.x, r.y, r.width, r.height))
    }
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    pub fn x2(&self) -> f64 {
        self.x + self.width
    }

    pub fn y2(&self) -> f64 {
        self.y + self.height
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn from_points(points: &[Point]) -> Option<Rect> {
        let first = points.first()?;
        let (mut x1, mut y1, mut x2, mut y2) = (first.x, first.y, first.x, first.y);
        for p in &points[1..] {
            x1 = x1.min(p.x);
            y1 = y1.min(p.y);
            x2 = x2.max(p.x);
            y2 = y2.max(p.y);
        }
        Some(Rect::new(x1, y1, x2 - x1, y2 - y1))
    }

    pub fn join(rects: impl IntoIterator<Item = Rect>) -> Option<Rect> {
        let mut it = rects.into_iter().filter(|r| r.is_finite());
        let first = it.next()?;
        let (mut x1, mut y1, mut x2, mut y2) = (first.x, first.y, first.x2(), first.y2());
        for r in it {
            x1 = x1.min(r.x);
            y1 = y1.min(r.y);
            x2 = x2.max(r.x2());
            y2 = y2.max(r.y2());
        }
        Some(Rect::new(x1, y1, x2 - x1, y2 - y1))
    }

    pub fn is_finite(&self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
    }

    pub fn expand(&self, h: f64, v: f64) -> Rect {
        Rect::new(
            self.x - h,
            self.y - v,
            self.width + 2.0 * h,
            self.height + 2.0 * v,
        )
    }

    pub fn points(&self) -> [Point; 4] {
        [
            Point::new(self.x, self.y),
            Point::new(self.x2(), self.y),
            Point::new(self.x2(), self.y2()),
            Point::new(self.x, self.y2()),
        ]
    }

    pub fn transform(&self, m: &Matrix) -> Rect {
        let pts = self.points().map(|p| m.apply(p));
        Rect::from_points(&pts).unwrap_or(*self)
    }
}

/// An affine matrix in SVG order: `matrix(a b c d e f)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl<'de> Deserialize<'de> for Matrix {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default = "one", deserialize_with = "de::f64_or_one")]
            a: f64,
            #[serde(default, deserialize_with = "de::f64")]
            b: f64,
            #[serde(default, deserialize_with = "de::f64")]
            c: f64,
            #[serde(default = "one", deserialize_with = "de::f64_or_one")]
            d: f64,
            #[serde(default, deserialize_with = "de::f64")]
            e: f64,
            #[serde(default, deserialize_with = "de::f64")]
            f: f64,
        }
        fn one() -> f64 {
            1.0
        }
        let r = Raw::deserialize(d)?;
        Ok(Matrix {
            a: r.a,
            b: r.b,
            c: r.c,
            d: r.d,
            e: r.e,
            f: r.f,
        })
    }
}

impl Default for Matrix {
    fn default() -> Self {
        Matrix::IDENTITY
    }
}

impl Matrix {
    pub const IDENTITY: Matrix = Matrix {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub fn translate(x: f64, y: f64) -> Matrix {
        Matrix {
            e: x,
            f: y,
            ..Matrix::IDENTITY
        }
    }

    pub fn scale(sx: f64, sy: f64) -> Matrix {
        Matrix {
            a: sx,
            d: sy,
            ..Matrix::IDENTITY
        }
    }

    pub fn rotate(deg: f64) -> Matrix {
        let r = deg.to_radians();
        let (s, c) = r.sin_cos();
        Matrix {
            a: c,
            b: s,
            c: -s,
            d: c,
            e: 0.0,
            f: 0.0,
        }
    }

    /// `self * other` (apply `other` first, then `self`), same as `gmt/multiply`.
    pub fn multiply(&self, o: &Matrix) -> Matrix {
        Matrix {
            a: self.a * o.a + self.c * o.b,
            b: self.b * o.a + self.d * o.b,
            c: self.a * o.c + self.c * o.d,
            d: self.b * o.c + self.d * o.d,
            e: self.a * o.e + self.c * o.f + self.e,
            f: self.b * o.e + self.d * o.f + self.f,
        }
    }

    pub fn apply(&self, p: Point) -> Point {
        Point::new(
            self.a * p.x + self.c * p.y + self.e,
            self.b * p.x + self.d * p.y + self.f,
        )
    }

    /// The inverse, or `None` when the matrix is singular.
    pub fn inverse(&self) -> Option<Matrix> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() < 1e-12 || !det.is_finite() {
            return None;
        }
        let (a, b, c, d) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Some(Matrix {
            a,
            b,
            c,
            d,
            e: -(a * self.e + c * self.f),
            f: -(b * self.e + d * self.f),
        })
    }

    pub fn is_identity(&self) -> bool {
        const EPS: f64 = 1e-9;
        (self.a - 1.0).abs() < EPS
            && self.b.abs() < EPS
            && self.c.abs() < EPS
            && (self.d - 1.0).abs() < EPS
            && self.e.abs() < EPS
            && self.f.abs() < EPS
    }

    pub fn to_svg(self) -> String {
        format!(
            "matrix({},{},{},{},{},{})",
            fmt_num(self.a),
            fmt_num(self.b),
            fmt_num(self.c),
            fmt_num(self.d),
            fmt_num(self.e),
            fmt_num(self.f)
        )
    }
}

/// Format a number compactly for SVG output.
pub fn fmt_num(v: f64) -> String {
    let mut s = String::new();
    push_num(&mut s, v);
    s
}

/// Append `v` to `out` as [`fmt_num`] formats it, without a `String` of its
/// own: for long runs of numbers, such as path data.
pub fn push_num(out: &mut String, v: f64) {
    if !v.is_finite() {
        out.push('0');
        return;
    }
    let micros = (v * 1e6).round();
    if micros.abs() < MAX_FIXED_MICROS {
        push_micros(out, micros as i64);
        return;
    }
    let r = micros / 1e6;
    let r = if r == 0.0 { 0.0 } else { r };
    // Writing to a String cannot fail.
    let _ = write!(out, "{r}");
}

/// Below this many millionths (1e9 units), a double is precise to far finer
/// than a millionth, so the shortest decimal that reads back as
/// `micros / 1e6` (what `{}` writes) is that number of millionths itself.
const MAX_FIXED_MICROS: f64 = 1e15;

/// Append `micros` millionths as a decimal without trailing zeros, the way
/// `{}` writes `micros as f64 / 1e6`, digit by digit: float formatting, and
/// even `write!`, dominate writing long path data.
fn push_micros(out: &mut String, micros: i64) {
    // The digits, last first, at least seven: six decimals and a unit.
    let mut digits = [0u8; 20];
    let mut len = 0;
    let mut rest = micros.unsigned_abs();
    while rest > 0 || len < 7 {
        digits[len] = b'0' + (rest % 10) as u8;
        rest /= 10;
        len += 1;
    }
    let zeros = digits[..6].iter().take_while(|d| **d == b'0').count();
    if micros < 0 {
        out.push('-');
    }
    out.extend(digits[6..len].iter().rev().map(|d| char::from(*d)));
    if zeros < 6 {
        out.push('.');
        out.extend(digits[zeros..6].iter().rev().map(|d| char::from(*d)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `push_num` wrote before it had a fixed-point path.
    fn via_float_formatting(v: f64) -> String {
        let r = (v * 1e6).round() / 1e6;
        let r = if r == 0.0 { 0.0 } else { r };
        format!("{r}")
    }

    #[test]
    fn fmt_num_rounds_to_millionths_without_trailing_zeros() {
        for (v, s) in [
            (0.0, "0"),
            (-0.0, "0"),
            (-0.0000001, "0"),
            (3.0, "3"),
            (-1.5, "-1.5"),
            (0.1 + 0.2, "0.3"),
            (12.3456789, "12.345679"),
            (-0.000001, "-0.000001"),
            (0.00105, "0.00105"),
            (1e12, "1000000000000"),
            (f64::NAN, "0"),
        ] {
            assert_eq!(fmt_num(v), s, "{v}");
        }
    }

    #[test]
    fn fixed_point_writes_what_float_formatting_writes() {
        // A deterministic spread of magnitudes and digits, both sides of the
        // fixed-point limit.
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        for _ in 0..200_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let mantissa = (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
            let v = mantissa * 10f64.powi((seed % 22) as i32 - 6);
            assert_eq!(fmt_num(v), via_float_formatting(v), "{v:e}");
        }
        for v in [
            999_999_999.999_999,
            1e9,
            -1e9 + 0.5,
            0.999_999_5,
            9.999_999_5,
        ] {
            assert_eq!(fmt_num(v), via_float_formatting(v), "{v:e}");
        }
    }
}

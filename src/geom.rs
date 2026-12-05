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
    let r = (v * 1e6).round() / 1e6;
    let r = if r == 0.0 { 0.0 } else { r };
    // Writing to a String cannot fail.
    let _ = write!(out, "{r}");
}

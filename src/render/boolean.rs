//! Boolean shapes whose result path is not stored in the file
//! (`calc-bool-content`): operands are flattened to polygons and combined
//! pairwise, bottom-most first.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;

use crate::geom::{Matrix, fmt_num};
use crate::model::{Page, Shape};

use super::path;

type Contours = Vec<Vec<[f64; 2]>>;

fn transformed(points: Vec<[f64; 2]>, m: &Matrix) -> Vec<[f64; 2]> {
    points
        .into_iter()
        .map(|[x, y]| {
            let p = m.apply(crate::geom::Point::new(x, y));
            [p.x, p.y]
        })
        .collect()
}

fn rect_contour(shape: &Shape) -> Vec<[f64; 2]> {
    let (x, y, w, h) = (shape.x, shape.y, shape.width, shape.height);
    let limit = (w.min(h) / 2.0).max(0.0);
    let r = [shape.r1, shape.r2, shape.r3, shape.r4].map(|r| r.unwrap_or(0.0).clamp(0.0, limit));
    // Corners: top-left, top-right, bottom-right, bottom-left (center, start angle).
    let corners = [
        (x + r[0], y + r[0], r[0], 180.0),
        (x + w - r[1], y + r[1], r[1], 270.0),
        (x + w - r[2], y + h - r[2], r[2], 0.0),
        (x + r[3], y + h - r[3], r[3], 90.0),
    ];
    let mut pts = Vec::new();
    for (cx, cy, rad, a0) in corners {
        if rad <= 0.0 {
            let (px, py) = (cx, cy);
            pts.push([px, py]);
            continue;
        }
        let steps = 12;
        for k in 0..=steps {
            let a = (a0 + 90.0 * k as f64 / steps as f64).to_radians();
            pts.push([cx + rad * a.cos(), cy + rad * a.sin()]);
        }
    }
    transformed(pts, &shape.transform_matrix())
}

fn ellipse_contour(shape: &Shape) -> Vec<[f64; 2]> {
    let (cx, cy) = (shape.x + shape.width / 2.0, shape.y + shape.height / 2.0);
    let (rx, ry) = (shape.width / 2.0, shape.height / 2.0);
    let n = 96;
    let pts = (0..n)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            [cx + rx * a.cos(), cy + ry * a.sin()]
        })
        .collect();
    transformed(pts, &shape.transform_matrix())
}

/// Outline of a shape as polygons (paths flattened, groups unioned).
pub fn contours(page: &Page, shape: &Shape) -> Contours {
    shape_contours(page, shape, 0)
}

fn shape_contours(page: &Page, shape: &Shape, depth: usize) -> Contours {
    if depth > 32 {
        return vec![];
    }
    match shape.kind.as_str() {
        "path" => path::flatten(&path::to_svg_d(&shape.content)),
        "bool" => {
            if shape.content.is_null() {
                compute(page, shape, depth + 1)
            } else {
                path::flatten(&path::to_svg_d(&shape.content))
            }
        }
        "rect" | "frame" | "image" => vec![rect_contour(shape)],
        "circle" => vec![ellipse_contour(shape)],
        "group" => {
            let parts: Vec<Contours> = page
                .children(&shape.id)
                .into_iter()
                .filter(|c| !c.hidden)
                .map(|c| shape_contours(page, c, depth + 1))
                .collect();
            parts
                .into_iter()
                .reduce(|a, b| {
                    a.overlay(&b, OverlayRule::Union, FillRule::NonZero)
                        .into_iter()
                        .flatten()
                        .collect()
                })
                .unwrap_or_default()
        }
        _ => vec![],
    }
}

fn compute(page: &Page, shape: &Shape, depth: usize) -> Contours {
    let rule = match shape.bool_type.as_deref().unwrap_or("union") {
        "difference" => OverlayRule::Difference,
        "intersection" => OverlayRule::Intersect,
        "exclude" => OverlayRule::Xor,
        _ => OverlayRule::Union,
    };
    page.children(&shape.id)
        .into_iter()
        .filter(|c| !c.hidden && !c.is_svg_raw())
        .map(|c| shape_contours(page, c, depth + 1))
        .reduce(|a, b| {
            a.overlay(&b, rule, FillRule::NonZero)
                .into_iter()
                .flatten()
                .collect()
        })
        .unwrap_or_default()
}

/// SVG path data for a bool shape computed from its children.
pub fn bool_path(page: &Page, shape: &Shape) -> String {
    let mut d = String::new();
    for contour in compute(page, shape, 0) {
        for (i, [x, y]) in contour.iter().enumerate() {
            d.push(if i == 0 { 'M' } else { 'L' });
            d.push_str(&format!("{},{}", fmt_num(*x), fmt_num(*y)));
        }
        d.push('Z');
    }
    d
}

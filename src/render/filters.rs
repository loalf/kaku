//! Shadows and layer blur as SVG filters: port of `filters.cljs`.

use crate::geom::{Rect, fmt_num};
use crate::model::{Shadow, Shape};
use crate::xml::El;

use super::bounds::{
    FilterEntry, FilterOpts, calculate_padding, get_rect_filter_bounds, shape_filters,
};

/// `filter-str`: whether the shape needs a filter at all.
pub fn filter_str(shape: &Shape) -> Option<()> {
    let blur = shape
        .visible_blur()
        .is_some_and(|b| b.kind.as_deref().unwrap_or("layer-blur") == "layer-blur");
    if shape.has_visible_shadows() || blur {
        Some(())
    } else {
        None
    }
}

pub fn parse_color(hex: &str, opacity: f64) -> (f64, f64, f64, f64) {
    let h = hex.trim().trim_start_matches('#');
    let expand = |s: &str| -> Option<(u8, u8, u8)> {
        match s.len() {
            3 => {
                let v: Vec<u8> = s
                    .chars()
                    .map(|c| u8::from_str_radix(&format!("{c}{c}"), 16).ok())
                    .collect::<Option<_>>()?;
                Some((v[0], v[1], v[2]))
            }
            6 | 8 => Some((
                u8::from_str_radix(&s[0..2], 16).ok()?,
                u8::from_str_radix(&s[2..4], 16).ok()?,
                u8::from_str_radix(&s[4..6], 16).ok()?,
            )),
            _ => None,
        }
    };
    let (r, g, b) = expand(h).unwrap_or((0, 0, 0));
    (
        r as f64 / 255.0,
        g as f64 / 255.0,
        b as f64 / 255.0,
        opacity,
    )
}

fn color_matrix(s: &Shadow) -> El {
    let (color, opacity) = s
        .color
        .as_ref()
        .map(|c| {
            (
                c.color.clone().unwrap_or_else(|| "#000000".into()),
                c.opacity.unwrap_or(1.0),
            )
        })
        .unwrap_or(("#000000".into(), 0.2));
    let (r, g, b, a) = parse_color(&color, opacity);
    El::new("feColorMatrix").attr("type", "matrix").attr(
        "values",
        format!(
            "0 0 0 0 {} 0 0 0 0 {} 0 0 0 0 {} 0 0 0 {} 0",
            fmt_num(r),
            fmt_num(g),
            fmt_num(b),
            fmt_num(a)
        ),
    )
}

const ALPHA_MATRIX: &str = "0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0";

fn entry_els(entry: &FilterEntry, filter_in: Option<&str>) -> Vec<El> {
    let id = entry.id();
    let fin = filter_in.unwrap_or("");
    match entry {
        FilterEntry::ImageFix => {
            vec![
                El::new("feFlood")
                    .attr("flood-opacity", 0)
                    .attr("result", id),
            ]
        }
        FilterEntry::BlendShape => vec![
            El::new("feBlend")
                .attr("mode", "normal")
                .attr("in", "SourceGraphic")
                .attr("in2", fin)
                .attr("result", id),
        ],
        FilterEntry::LayerBlur(b) => {
            vec![
                El::new("feGaussianBlur")
                    .attr("stdDeviation", fmt_num(b.value))
                    .attr("result", id),
            ]
        }
        FilterEntry::DropShadow(s) => {
            let mut v = vec![
                El::new("feColorMatrix")
                    .attr("in", "SourceAlpha")
                    .attr("type", "matrix")
                    .attr("values", ALPHA_MATRIX),
            ];
            if s.spread > 0.0 {
                v.push(
                    El::new("feMorphology")
                        .attr("radius", fmt_num(s.spread))
                        .attr("operator", "dilate")
                        .attr("in", "SourceAlpha")
                        .attr("result", &id),
                );
            }
            if s.spread < 0.0 {
                v.push(
                    El::new("feMorphology")
                        .attr("radius", fmt_num(-s.spread))
                        .attr("operator", "erode")
                        .attr("in", "SourceAlpha")
                        .attr("result", &id),
                );
            }
            v.push(
                El::new("feOffset")
                    .attr("dx", fmt_num(s.offset_x))
                    .attr("dy", fmt_num(s.offset_y)),
            );
            v.push(El::new("feGaussianBlur").attr("stdDeviation", fmt_num(s.blur / 2.0)));
            v.push(color_matrix(s));
            v.push(
                El::new("feBlend")
                    .attr("mode", "normal")
                    .attr("in2", fin)
                    .attr("result", id),
            );
            v
        }
        FilterEntry::InnerShadow(s) => {
            let mut v = vec![
                El::new("feColorMatrix")
                    .attr("in", "SourceAlpha")
                    .attr("type", "matrix")
                    .attr("values", ALPHA_MATRIX)
                    .attr("result", "hardAlpha"),
            ];
            if s.spread > 0.0 {
                v.push(
                    El::new("feMorphology")
                        .attr("radius", fmt_num(s.spread))
                        .attr("operator", "erode")
                        .attr("in", "SourceAlpha")
                        .attr("result", &id),
                );
            }
            v.push(
                El::new("feOffset")
                    .attr("dx", fmt_num(s.offset_x))
                    .attr("dy", fmt_num(s.offset_y)),
            );
            v.push(El::new("feGaussianBlur").attr("stdDeviation", fmt_num(s.blur / 2.0)));
            v.push(
                El::new("feComposite")
                    .attr("in2", "hardAlpha")
                    .attr("operator", "arithmetic")
                    .attr("k2", "-1")
                    .attr("k3", "1"),
            );
            v.push(color_matrix(s));
            v.push(
                El::new("feBlend")
                    .attr("mode", "normal")
                    .attr("in2", fin)
                    .attr("result", id),
            );
            v
        }
    }
}

fn filter_coords(
    bounds: &Rect,
    selrect: &Rect,
    ph: f64,
    pv: f64,
) -> (f64, f64, f64, f64, &'static str) {
    let close = |v: f64| (v - 0.01).abs() < 1e-4 || v.abs() < 1e-9;
    if close(selrect.width) || close(selrect.height) {
        (
            bounds.x - ph,
            bounds.y - pv,
            bounds.width + 2.0 * ph,
            bounds.height + 2.0 * pv,
            "userSpaceOnUse",
        )
    } else {
        (
            (bounds.x - selrect.x - ph) / selrect.width,
            (bounds.y - selrect.y - pv) / selrect.height,
            (bounds.width + 2.0 * ph) / selrect.width,
            (bounds.height + 2.0 * pv) / selrect.height,
            "objectBoundingBox",
        )
    }
}

/// `filters*`: the `<filter>` element for a shape, if it has shadows or blur.
pub fn filter_def(shape: &Shape, filter_id: &str) -> Option<El> {
    let entries = shape_filters(
        shape,
        &FilterOpts {
            shadows: true,
            blur: true,
            reverse_shadows: true,
        },
    );
    if entries.len() <= 2 {
        return None;
    }
    let selrect = shape.selrect();
    let blur = shape.blur.as_ref().map(|b| b.value).unwrap_or(0.0);
    let bounds = get_rect_filter_bounds(&selrect, &entries, blur, false);
    let pad = calculate_padding(shape, false, false);
    let (x, y, w, h, units) = filter_coords(&bounds, &selrect, pad.horizontal, pad.vertical);

    let mut f = El::new("filter")
        .attr("id", filter_id)
        .attr("x", fmt_num(x))
        .attr("y", fmt_num(y))
        .attr("width", fmt_num(w))
        .attr("height", fmt_num(h))
        .attr("filterUnits", units)
        .attr("color-interpolation-filters", "sRGB");
    let mut prev: Option<String> = None;
    for e in &entries {
        for el in entry_els(e, prev.as_deref()) {
            f.push(el);
        }
        prev = Some(e.id());
    }
    Some(f)
}

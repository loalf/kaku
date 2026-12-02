//! Port of `app.common.geom.shapes.bounds`: how big a shape is once strokes,
//! shadows and blur are taken into account.

use crate::geom::Rect;
use crate::model::{Blur, Page, Shadow, Shape};

pub const STROKE_CAPS_MARKER: &[&str] = &[
    "line-arrow",
    "triangle-arrow",
    "square-marker",
    "circle-marker",
    "diamond-marker",
];
pub const STROKE_CAPS_LINE: &[&str] = &["round", "square"];

pub fn is_open_path(shape: &Shape) -> bool {
    if !shape.is_path() {
        return false;
    }
    crate::render::path::is_open(&shape.content)
}

pub fn shape_stroke_margin(shape: &Shape, stroke_width: f64) -> f64 {
    let base = (2.0 * stroke_width * stroke_width).sqrt();
    if shape.is_path() {
        stroke_width + base
    } else {
        base
    }
}

/// One entry of the filter chain built by `shape->filters`.
#[derive(Debug, Clone)]
pub enum FilterEntry<'a> {
    ImageFix,
    DropShadow(&'a Shadow),
    BlendShape,
    InnerShadow(&'a Shadow),
    LayerBlur(&'a Blur),
}

impl FilterEntry<'_> {
    pub fn id(&self) -> String {
        match self {
            FilterEntry::ImageFix => "BackgroundImageFix".into(),
            FilterEntry::BlendShape => "shape".into(),
            FilterEntry::DropShadow(s) | FilterEntry::InnerShadow(s) => format!("filter_{}", s.id),
            FilterEntry::LayerBlur(b) => format!("filter_{}", b.id),
        }
    }
}

pub struct FilterOpts {
    pub shadows: bool,
    pub blur: bool,
    /// Penpot reverses the shadow list before building the chain when drawing.
    pub reverse_shadows: bool,
}

pub fn shape_filters<'a>(shape: &'a Shape, opts: &FilterOpts) -> Vec<FilterEntry<'a>> {
    let mut shadows: Vec<&Shadow> = if opts.shadows {
        shape.visible_shadows().collect()
    } else {
        vec![]
    };
    if opts.reverse_shadows {
        shadows.reverse();
    }
    let mut v = vec![FilterEntry::ImageFix];
    v.extend(
        shadows
            .iter()
            .filter(|s| s.style() == "drop-shadow")
            .map(|s| FilterEntry::DropShadow(s)),
    );
    v.push(FilterEntry::BlendShape);
    v.extend(
        shadows
            .iter()
            .filter(|s| s.style() == "inner-shadow")
            .map(|s| FilterEntry::InnerShadow(s)),
    );
    if opts.blur
        && let Some(b) = shape.visible_blur()
        && b.kind.as_deref().unwrap_or("layer-blur") == "layer-blur"
    {
        v.push(FilterEntry::LayerBlur(b));
    }
    v
}

fn calculate_filter_bounds(selrect: &Rect, s: &Shadow) -> Rect {
    let (x, y, w, h) = (selrect.x, selrect.y, selrect.width, selrect.height);
    let fx = x.min(x + s.offset_x - s.spread - s.blur - 5.0);
    let fy = y.min(y + s.offset_y - s.spread - s.blur - 5.0);
    let fw = w + s.offset_x.abs() + s.spread * 2.0 + s.blur * 2.0 + 10.0;
    let fh = h + s.offset_y.abs() + s.spread * 2.0 + s.blur * 2.0 + 10.0;
    Rect::new(fx, fy, fw, fh)
}

pub fn get_rect_filter_bounds(
    selrect: &Rect,
    filters: &[FilterEntry],
    blur_value: f64,
    ignore_shadow_margin: bool,
) -> Rect {
    let mut rects = vec![*selrect];
    if !ignore_shadow_margin {
        for f in filters {
            if let FilterEntry::DropShadow(s) = f {
                rects.push(calculate_filter_bounds(selrect, s));
            }
        }
    }
    let joined = Rect::join(rects).unwrap_or(*selrect);
    let delta = blur_value * 2.0;
    joined.expand(delta, delta)
}

fn blur_value(shape: &Shape) -> f64 {
    shape.blur.as_ref().map(|b| b.value).unwrap_or(0.0)
}

pub fn get_shape_filter_bounds(shape: &Shape, ignore_shadow_margin: bool) -> Rect {
    if shape.is_svg_raw() && svg_tag(shape) != Some("svg") {
        return shape.selrect();
    }
    if shape.shadow.is_empty() && blur_value(shape) == 0.0 {
        return shape.points_rect();
    }
    let filters = shape_filters(
        shape,
        &FilterOpts {
            shadows: true,
            blur: true,
            reverse_shadows: false,
        },
    );
    get_rect_filter_bounds(
        &shape.points_rect(),
        &filters,
        blur_value(shape),
        ignore_shadow_margin,
    )
}

pub fn svg_tag(shape: &Shape) -> Option<&str> {
    shape.content.get("tag").and_then(|t| t.as_str())
}

pub struct Padding {
    pub horizontal: f64,
    pub vertical: f64,
}

pub fn calculate_padding(
    shape: &Shape,
    ignore_margin: bool,
    ignore_shadow_margin: bool,
) -> Padding {
    let open = is_open_path(shape);
    let stroke_width = shape
        .strokes
        .iter()
        .map(|s| match s.alignment() {
            "center" => s.width() / 2.0,
            "outer" => s.width(),
            _ => {
                if open {
                    s.width()
                } else {
                    0.0
                }
            }
        })
        .fold(0.0, f64::max);
    let stroke_margin = if ignore_margin {
        0.0
    } else {
        shape_stroke_margin(shape, stroke_width)
    };
    let cap_margin = if ignore_margin || !open {
        0.0
    } else {
        shape
            .strokes
            .iter()
            .filter(|s| {
                s.stroke_cap_start
                    .as_deref()
                    .is_some_and(|c| STROKE_CAPS_MARKER.contains(&c))
                    || s.stroke_cap_end
                        .as_deref()
                        .is_some_and(|c| STROKE_CAPS_MARKER.contains(&c))
            })
            .map(|s| 4.25 * s.width())
            .fold(0.0, f64::max)
    };
    let shadow = |f: &dyn Fn(&Shadow) -> f64| {
        shape
            .visible_shadows()
            .map(|s| {
                if s.style() == "drop-shadow" {
                    f(s)
                } else {
                    0.0
                }
            })
            .fold(0.0, f64::max)
    };
    let (mut sw, mut sh) = (
        shadow(&|s| s.offset_x.abs() + s.spread * 2.0 + s.blur * 2.0 + 10.0),
        shadow(&|s| s.offset_y.abs() + s.spread * 2.0 + s.blur * 2.0 + 10.0),
    );
    if ignore_shadow_margin {
        sw = 0.0;
        sh = 0.0;
    }
    Padding {
        horizontal: (stroke_margin + cap_margin + sw).ceil(),
        vertical: (stroke_margin + cap_margin + sh).ceil(),
    }
}

pub fn calculate_base_bounds(
    shape: &Shape,
    ignore_margin: bool,
    ignore_shadow_margin: bool,
) -> Rect {
    let p = calculate_padding(shape, ignore_margin, ignore_shadow_margin);
    get_shape_filter_bounds(shape, ignore_shadow_margin).expand(p.horizontal, p.vertical)
}

fn clips_children(shape: &Shape) -> bool {
    shape.masked_group || shape.is_bool() || (shape.is_frame() && !shape.show_content)
}

/// `gsb/get-object-bounds`.
pub fn get_object_bounds(page: &Page, shape: &Shape, ignore_margin: bool) -> Rect {
    let base = calculate_base_bounds(shape, ignore_margin, false);
    let mut rects = vec![base];
    if !(shape.shapes.is_empty() || clips_children(shape)) {
        collect_children_bounds(page, shape, ignore_margin, &mut rects);
    }
    let children_bounds = Rect::join(rects).unwrap_or(base);
    let filters = shape_filters(
        shape,
        &FilterOpts {
            shadows: true,
            blur: true,
            reverse_shadows: false,
        },
    );
    get_rect_filter_bounds(&children_bounds, &filters, blur_value(shape), false)
}

fn collect_children_bounds(page: &Page, shape: &Shape, ignore_margin: bool, out: &mut Vec<Rect>) {
    for child in page.children(&shape.id) {
        if child.hidden {
            continue;
        }
        out.push(calculate_base_bounds(child, ignore_margin, false));
        if !child.shapes.is_empty() && !clips_children(child) {
            collect_children_bounds(page, child, ignore_margin, out);
        }
    }
}

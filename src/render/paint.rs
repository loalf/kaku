//! Fills, strokes and gradients: port of `attrs.cljs`, `fills.cljs`,
//! `custom_stroke.cljs` and `gradients.cljs`.

use crate::geom::{Matrix, Point, Rect, fmt_num};
use crate::model::{Fill, Gradient, Shape, Stroke};
use crate::xml::{El, Node};

use super::Renderer;
use super::bounds::{STROKE_CAPS_LINE, STROKE_CAPS_MARKER, is_open_path, shape_stroke_margin};
use super::svgattrs;

const NO_REPEAT_PADDING: f64 = 1.05;

fn visible_fills(fills: &[Fill]) -> Vec<&Fill> {
    fills.iter().filter(|f| !f.hidden).collect()
}

fn needs_url_fill(shape: &Shape, fills: &[&Fill]) -> bool {
    shape.fill_image.is_some()
        || shape.kind == "image"
        || fills.len() > 1
        || fills.iter().any(|f| f.fill_color_gradient.is_some())
        || fills.iter().any(|f| f.fill_image.is_some())
}

/// Bounds of a text shape's laid-out runs (`gst/shape->rect`).
pub fn text_bounds(shape: &Shape) -> Option<Rect> {
    if !shape.is_text() || shape.position_data.is_empty() {
        return None;
    }
    Rect::join(
        shape
            .position_data
            .iter()
            .map(|p| Rect::new(p.x, p.y - p.height, p.width, p.height)),
    )
}

/// `add-fill!`: fill paint for one fill entry, written to the element style.
fn add_fill(el: &mut El, fill: &Fill, rid: &str, index: Option<usize>, kind: &str, default: &str) {
    let idx = index.map(|i| format!("-{i}")).unwrap_or_default();
    let paint = if fill.fill_image.is_some() {
        format!("url(#fill-image-{rid})")
    } else if fill.fill_color_gradient.is_some() {
        format!("url(#fill-color-gradient-{rid}{idx})")
    } else if let Some(c) = &fill.fill_color {
        c.clone()
    } else {
        default.to_string()
    };
    el.set_style("fill", paint);
    if let Some(o) = fill.fill_opacity {
        el.set_style("fill-opacity", fmt_num(o));
    }
    if kind == "text" && fill.fill_color_gradient.is_none() && fill.fill_color.is_none() {
        el.set_style("fill", "black");
    }
}

impl Renderer<'_> {
    /// Attributes coming from imported SVG (`get-svg-props`), ids remapped to `rid`.
    pub(super) fn svg_props(&self, shape: &Shape, rid: &str) -> El {
        let mut el = El::new("x");
        if shape.svg_attrs.is_empty() {
            return el;
        }
        let defs = &shape.svg_defs;
        let map = |id: &str| {
            if defs.contains_key(id) {
                format!("{rid}-{id}")
            } else {
                self.map_svg_id(id)
            }
        };
        let mut attrs = shape.svg_attrs.clone();
        attrs.remove("id");
        svgattrs::apply_attrs(&mut el, &attrs, &map);
        el
    }

    /// `add-fill-props!`.
    pub(super) fn add_fill_props(&self, el: &mut El, shape: &Shape, position: usize, rid: &str) {
        let fills = visible_fills(&shape.fills);
        let svg = self.svg_props(shape, rid);
        for (k, v) in &svg.style {
            el.set_style(k, v);
        }
        let url_fill = needs_url_fill(shape, &fills);

        if !shape.is_frame() && (shape.has_visible_shadows() || shape.visible_blur().is_some()) {
            el.set("filter", format!("url(#filter-{rid})"));
        }

        if shape.has_svg_attrs && (shape.is_svg_raw() || shape.is_group()) && fills.is_empty() {
            let inherited = self.wrapper_fill.borrow().get(&shape.id).cloned().flatten();
            el.set_style("fill", inherited.unwrap_or_else(|| "#000000".into()));
        } else if url_fill {
            el.unset_style("fill");
            el.unset_style("fill-opacity");
            el.set("fill", format!("url(#fill-{position}-{rid})"));
        } else if svg.get_style("fill").is_some() {
            // Already merged above.
        } else if fills.is_empty() {
            if let Some(f) = svg.get("fill") {
                el.set_style("fill", f);
            }
            if let Some(o) = svg.get("fill-opacity") {
                el.set_style("fill-opacity", o);
            }
        } else {
            let default = svg.get("fill").unwrap_or("none").to_string();
            add_fill(el, fills[0], rid, Some(0), &shape.kind, &default);
        }

        for (k, v) in svg.attrs {
            if k == "fill" && el.get("fill").is_some_and(|f| f.starts_with("url(#fill-")) {
                continue;
            }
            el.set(&k, v);
        }
    }

    /// `fills` / `internal-fills`: pattern (and gradient) defs for complex fills.
    pub(super) fn fills_defs(&self, shape: &Shape, rid: &str) -> Vec<Node> {
        let fills = visible_fills(&shape.fills);
        let is_text = shape.is_text();
        let wanted = shape.fill_image.is_some()
            || shape.kind == "image"
            || is_text
            || fills.len() > 1
            || fills
                .iter()
                .any(|f| f.fill_color_gradient.is_some() || f.fill_image.is_some());
        if !wanted {
            return vec![];
        }

        let sel = shape.selrect();
        let (x, y, width, height) = (sel.x, sel.y, sel.width, sel.height);
        let bounds = text_bounds(shape);
        let image_ref = shape.metadata.as_ref().or(shape.fill_image.as_ref());
        let has_image = image_ref.is_some() || fills.iter().any(|f| f.fill_image.is_some());
        let uri = image_ref.and_then(|m| self.image_uri(&m.id));
        let transform = shape.transform_str();

        // Each text run carries its own fills; other shapes have a single entry.
        let objs: Vec<Vec<&Fill>> = if !shape.position_data.is_empty() {
            shape
                .position_data
                .iter()
                .map(|p| visible_fills(&p.fills))
                .collect()
        } else {
            vec![fills.clone()]
        };

        let mut out = Vec::new();
        for (obj_index, obj_fills) in objs.iter().enumerate() {
            for (fill_index, fill) in obj_fills.iter().enumerate().rev() {
                let Some(g) = &fill.fill_color_gradient else {
                    continue;
                };
                let mut g = g.clone();
                if let Some(b) = bounds {
                    let from = Point::new(x + width * g.start_x, y + height * g.start_y);
                    let to = Point::new(x + width * g.end_x, y + height * g.end_y);
                    g.start_x = (from.x - b.x) / b.width;
                    g.start_y = (from.y - b.y) / b.height;
                    g.end_x = (to.x - b.x) / b.width;
                    g.end_y = (to.y - b.y) / b.height;
                }
                let id = format!("fill-color-gradient-{rid}-{fill_index}");
                out.push(Node::El(gradient_el(&id, &g, shape, false)));
            }

            let mut pattern = El::new("pattern").attr("id", format!("fill-{obj_index}-{rid}"));
            if is_text {
                pattern.set("patternUnits", "objectBoundingBox");
            } else {
                pattern.set("patternUnits", "userSpaceOnUse");
                pattern.set("x", fmt_num(x));
                pattern.set("y", fmt_num(y));
            }
            let (mut pw, mut ph) = (width, height);
            if has_image && bounds.is_none() {
                pw *= NO_REPEAT_PADDING;
                ph *= NO_REPEAT_PADDING;
            }
            if let Some(b) = bounds {
                pw = b.width;
                ph = b.height;
            }
            pattern.set("width", fmt_num(pw));
            pattern.set("height", fmt_num(ph));
            if (shape.is_path() || shape.is_bool())
                && let Some(t) = &transform
            {
                pattern.set("patternTransform", t);
            }

            let mut g = El::new("g");
            let (rw, rh) = bounds
                .map(|b| (b.width, b.height))
                .unwrap_or((width, height));
            for (fill_index, fill) in obj_fills.iter().enumerate().rev() {
                if let Some(img) = &fill.fill_image {
                    let Some(href) = self.image_uri(&img.id) else {
                        continue;
                    };
                    let tf = img.transform.as_ref();
                    let mut image = El::new("image")
                        .attr("href", href)
                        .attr(
                            "preserveAspectRatio",
                            if img.keep_aspect_ratio {
                                "xMidYMid slice"
                            } else {
                                "none"
                            },
                        )
                        .attr("x", fmt_num(tf.map(|t| t.x * width).unwrap_or(0.0)))
                        .attr("y", fmt_num(tf.map(|t| t.y * height).unwrap_or(0.0)))
                        .attr(
                            "width",
                            fmt_num(tf.map(|t| t.width * width).unwrap_or(width)),
                        )
                        .attr(
                            "height",
                            fmt_num(tf.map(|t| t.height * height).unwrap_or(height)),
                        );
                    if let Some(o) = fill.fill_opacity {
                        image.set("opacity", fmt_num(o));
                    }
                    g.push(image);
                } else {
                    let mut rect = El::new("rect")
                        .attr("width", fmt_num(rw))
                        .attr("height", fmt_num(rh));
                    add_fill(&mut rect, fill, rid, Some(fill_index), &shape.kind, "none");
                    g.push(rect);
                }
            }
            if let (Some(href), Some(m)) = (&uri, image_ref) {
                let tf = m.transform.as_ref();
                g.push(
                    El::new("g")
                        .child(
                            El::new("rect")
                                .attr("x", 0)
                                .attr("y", 0)
                                .attr("width", fmt_num(width * NO_REPEAT_PADDING))
                                .attr("height", fmt_num(height * NO_REPEAT_PADDING))
                                .attr("fill", "none"),
                        )
                        .child(
                            El::new("image")
                                .attr("href", href)
                                .attr("preserveAspectRatio", "none")
                                .attr("x", fmt_num(tf.map(|t| t.x * width).unwrap_or(0.0)))
                                .attr("y", fmt_num(tf.map(|t| t.y * height).unwrap_or(0.0)))
                                .attr(
                                    "width",
                                    fmt_num(tf.map(|t| t.width * width).unwrap_or(width)),
                                )
                                .attr(
                                    "height",
                                    fmt_num(tf.map(|t| t.height * height).unwrap_or(height)),
                                ),
                        ),
                );
            }
            pattern.push(g);
            out.push(Node::El(pattern));
        }
        out
    }

    /// `shape-custom-strokes`: the fill element followed by its strokes.
    pub(super) fn shape_custom_strokes(
        &self,
        shape: &Shape,
        rid: &str,
        child: El,
        position: usize,
    ) -> Vec<Node> {
        let mut out = vec![Node::El(self.shape_fills(
            shape,
            rid,
            child.clone(),
            position,
        ))];
        if let Some(s) = self.shape_strokes(shape, rid, child) {
            out.push(Node::El(s));
        }
        out
    }

    pub(super) fn shape_fills(
        &self,
        shape: &Shape,
        rid: &str,
        mut child: El,
        position: usize,
    ) -> El {
        self.add_fill_props(&mut child, shape, position, rid);
        El::new("g")
            .attr("class", "fills")
            .attr("id", format!("fills-{}", shape.id))
            .child(child)
    }

    pub(super) fn shape_strokes(&self, shape: &Shape, rid: &str, child: El) -> Option<El> {
        if shape.strokes.is_empty() {
            return None;
        }
        let svg = self.svg_props(shape, rid);
        let mut g = El::new("g").attr("class", "strokes");
        for (k, v) in &svg.attrs {
            g.set(k, v);
        }
        for (k, v) in &svg.style {
            g.set_style(k, v);
        }
        if !shape.is_frame() {
            if shape.visible_blur().is_some() {
                g.set("filter", format!("url(#filter-blur-{rid})"));
            }
            if visible_fills(&shape.fills).is_empty() && shape.has_visible_shadows() {
                g.set("filter", format!("url(#filter-{rid})"));
            }
        }
        let open = is_open_path(shape);
        for (index, stroke) in shape.strokes.iter().enumerate().rev() {
            if stroke.hidden {
                continue;
            }
            let el = build_stroke_element(&child, stroke, index, rid, open);
            g.push(self.shape_custom_stroke(shape, stroke, index, rid, el));
        }
        Some(g)
    }

    fn shape_custom_stroke(
        &self,
        shape: &Shape,
        stroke: &Stroke,
        index: usize,
        rid: &str,
        child: El,
    ) -> Node {
        let width = stroke.stroke_width.unwrap_or(0.0);
        let style = stroke.stroke_style.as_deref().unwrap_or("none");
        let has_stroke = width > 0.0 && style != "none";
        let closed = !shape.is_path() || !is_open_path(shape);
        match stroke.alignment() {
            "inner" if has_stroke && closed => self.inner_stroke(shape, stroke, index, rid, child),
            "outer" if has_stroke && closed => self.outer_stroke(shape, stroke, index, rid, child),
            _ => {
                let mut g = El::new("g").attr("class", "stroke-shape");
                let defs = self.stroke_defs(shape, stroke, index, rid);
                if !defs.is_empty() {
                    g.push(El::new("defs").child_nodes(defs));
                }
                g.push(child);
                g.into()
            }
        }
    }

    fn inner_stroke(
        &self,
        shape: &Shape,
        stroke: &Stroke,
        index: usize,
        rid: &str,
        mut child: El,
    ) -> Node {
        let width = stroke.stroke_width.unwrap_or(0.0);
        let elem_id = format!("stroke-shape-{rid}-{}-{index}", shape.id);
        let clip_id = format!("inner-stroke-{rid}-{}-{index}", shape.id);
        let transform = child.get("transform").map(str::to_string);
        child.set_style("stroke-width", fmt_num(width * 2.0));
        child.set("id", &elem_id);
        child.unset("transform");

        let mut defs = El::new("defs").child_nodes(self.stroke_defs(shape, stroke, index, rid));
        defs.push(child);
        El::new("g")
            .attr("class", "inner-stroke-shape")
            .attr_opt("transform", transform)
            .child(defs)
            .child(
                El::new("use")
                    .attr("href", format!("#{elem_id}"))
                    .attr("clip-path", format!("url(#{clip_id})")),
            )
            .into()
    }

    fn outer_stroke(
        &self,
        shape: &Shape,
        stroke: &Stroke,
        index: usize,
        rid: &str,
        child: El,
    ) -> Node {
        let width = stroke.stroke_width.unwrap_or(0.0);
        let elem_id = format!("stroke-shape-{rid}-{}-{index}", shape.id);
        let mask_id = format!("outer-stroke-{rid}-{}-{index}", shape.id);
        let style = child.style.clone();

        let mut def_el = child.clone();
        for k in [
            "fill",
            "fill-opacity",
            "stroke",
            "stroke-width",
            "stroke-opacity",
            "stroke-style",
            "stroke-dasharray",
        ] {
            def_el.unset_style(k);
        }
        def_el.set("id", &elem_id);

        let mut defs = El::new("defs").child_nodes(self.stroke_defs(shape, stroke, index, rid));
        defs.push(def_el);

        let mut stroke_use = El::new("use")
            .attr("href", format!("#{elem_id}"))
            .attr("mask", format!("url(#{mask_id})"));
        stroke_use.style = style.clone();
        stroke_use.set_style("stroke-width", fmt_num(width * 2.0));
        stroke_use.set_style("fill", "none");
        stroke_use.unset_style("fill-opacity");

        let mut fill_use = El::new("use").attr("href", format!("#{elem_id}"));
        fill_use.style = style;
        fill_use.set_style("stroke", "none");

        El::new("g")
            .attr("class", "outer-stroke-shape")
            .child(defs)
            .child(stroke_use)
            .child(fill_use)
            .into()
    }

    fn stroke_defs(&self, shape: &Shape, stroke: &Stroke, index: usize, rid: &str) -> Vec<Node> {
        let mut out = Vec::new();
        let open = is_open_path(shape);
        let alignment = stroke.alignment();
        let width = stroke.stroke_width.unwrap_or(0.0);

        if let Some(g) = &stroke.stroke_color_gradient {
            let id = format!("stroke-color-gradient-{rid}-{index}");
            out.push(Node::El(gradient_el(&id, g, shape, shape.is_path())));
        }

        let sel = if shape.is_text() {
            super::paint::text_bounds(shape).unwrap_or_else(|| shape.selrect())
        } else {
            shape.points_rect()
        };

        if let Some(img) = &stroke.stroke_image
            && let Some(href) = self.image_uri(&img.id)
        {
            let sw = match alignment {
                "center" => width / 2.0,
                "outer" => width,
                _ => 0.0,
            };
            let margin = stroke_margin_for(shape, sw);
            let sm = sw + margin;
            let w = sel.width + 2.0 * sm;
            let h = sel.height + 2.0 * sm;
            let mut pattern = El::new("pattern")
                .attr("id", format!("stroke-fill-{rid}-{index}"))
                .attr("patternContentUnits", "objectBoundingBox")
                .attr("x", fmt_num(-(sm / sel.width)))
                .attr("y", fmt_num(-(sm / sel.height)))
                .attr("width", fmt_num(w / sel.width))
                .attr("height", fmt_num(h / sel.height))
                .attr("viewBox", "0 0 1 1")
                .attr("preserveAspectRatio", "xMidYMid slice");
            if shape.is_path()
                && let Some(t) = shape.transform_str()
            {
                pattern.set("patternTransform", t);
            }
            pattern.push(
                El::new("image")
                    .attr("href", href)
                    .attr("preserveAspectRatio", "xMidYMid slice")
                    .attr("width", 1)
                    .attr("height", 1),
            );
            out.push(Node::El(pattern));
        }

        if !open && alignment == "inner" && width > 0.0 {
            out.push(Node::El(
                El::new("clipPath")
                    .attr("id", format!("inner-stroke-{rid}-{}-{index}", shape.id))
                    .child(
                        El::new("use")
                            .attr("href", format!("#stroke-shape-{rid}-{}-{index}", shape.id)),
                    ),
            ));
        } else if !open && alignment == "outer" && width > 0.0 {
            let sw = width;
            let margin = shape_stroke_margin(shape, sw);
            let elem = format!("#stroke-shape-{rid}-{}-{index}", shape.id);
            let mut white = El::new("use").attr("href", &elem);
            white
                .set_style("fill", "none")
                .set_style("stroke", "white")
                .set_style("stroke-width", fmt_num(sw * 2.0));
            let mut black = El::new("use").attr("href", &elem);
            black.set_style("fill", "black").set_style("stroke", "none");
            out.push(Node::El(
                El::new("mask")
                    .attr("id", format!("outer-stroke-{rid}-{}-{index}", shape.id))
                    .attr("x", fmt_num(sel.x - margin))
                    .attr("y", fmt_num(sel.y - margin))
                    .attr("width", fmt_num(sel.width + 2.0 * margin))
                    .attr("height", fmt_num(sel.height + 2.0 * margin))
                    .attr("maskUnits", "userSpaceOnUse")
                    .child(white)
                    .child(black),
            ));
        } else if stroke.stroke_cap_start.is_some() || stroke.stroke_cap_end.is_some() {
            out.extend(cap_markers(stroke, rid, index).into_iter().map(Node::El));
        }
        out
    }
}

/// `gsb/shape-stroke-margin` as used by `stroke-defs` (it passes the stroke).
fn stroke_margin_for(_shape: &Shape, sw: f64) -> f64 {
    (2.0 * sw * sw).sqrt()
}

fn calculate_dasharray(style: &str, width: f64, dash: Option<f64>, gap: Option<f64>) -> String {
    let (w5, w1, w10) = (width + 5.0, width + 1.0, width + 10.0);
    let f = fmt_num;
    match style {
        "mixed" => format!("{},{},{},{}", f(w5), f(w5), f(w1), f(w5)),
        "dotted" => format!("0,{}", f(w5)),
        "dashed" => format!("{},{}", f(dash.unwrap_or(w10)), f(gap.unwrap_or(w10))),
        _ => String::new(),
    }
}

/// `add-stroke!`: stroke paint written to the element style.
fn add_stroke(el: &mut El, s: &Stroke, rid: &str, index: usize, open_path: bool) {
    let style = s.style();
    if style == "none" {
        return;
    }
    let width = s.width();
    el.set_style("stroke-width", fmt_num(width));
    if s.stroke_color_gradient.is_some() {
        el.set_style(
            "stroke",
            format!("url(#stroke-color-gradient-{rid}-{index})"),
        );
    } else if let Some(c) = &s.stroke_color {
        el.set_style("stroke", c);
    }
    if let Some(o) = s.stroke_opacity {
        el.set_style("stroke-opacity", fmt_num(o));
    }
    if style != "svg" {
        let dash = calculate_dasharray(style, width, s.stroke_dash, s.stroke_gap);
        if !dash.is_empty() {
            el.set_style("stroke-dasharray", dash);
        }
    }
    let start = s.stroke_cap_start.as_deref();
    let end = s.stroke_cap_end.as_deref();
    let alignment = s.alignment();
    let centered = alignment != "inner" && alignment != "outer";
    let is_line = |c: Option<&str>| c.is_some_and(|c| STROKE_CAPS_LINE.contains(&c));
    let is_marker = |c: Option<&str>| c.is_some_and(|c| STROKE_CAPS_MARKER.contains(&c));

    if is_line(start) && start == end && (open_path || centered) && style != "dotted" {
        el.set_style("stroke-linecap", start.unwrap());
    } else if style == "dotted" {
        el.set_style("stroke-linecap", "round");
    }
    if open_path || centered {
        if is_marker(start) || (is_line(start) && start != end) {
            el.set_style(
                "marker-start",
                format!("url(#marker-{rid}-{})", start.unwrap()),
            );
        }
        if is_marker(end) || (is_line(end) && start != end) {
            el.set_style("marker-end", format!("url(#marker-{rid}-{})", end.unwrap()));
        }
    }
}

/// `build-stroke-element`.
fn build_stroke_element(child: &El, s: &Stroke, index: usize, rid: &str, open_path: bool) -> El {
    let mut el = child.clone();
    el.set_style("fill", "none");
    add_stroke(&mut el, s, rid, index, open_path);
    if s.stroke_image.is_some() {
        el.set_style("stroke", format!("url(#stroke-fill-{rid}-{index})"));
    }
    el.unset("fill");
    el.unset("fill-opacity");
    el
}

fn cap_markers(s: &Stroke, rid: &str, index: usize) -> Vec<El> {
    let start = s.stroke_cap_start.as_deref();
    let end = s.stroke_cap_end.as_deref();
    let color = if s.stroke_color_gradient.is_some() {
        format!("url(#stroke-color-gradient-{rid}-{index})")
    } else if s.stroke_image.is_some() {
        format!("url(#stroke-fill-{rid}-{index})")
    } else {
        s.stroke_color.clone().unwrap_or_else(|| "#000000".into())
    };
    let opacity = if s.stroke_color_gradient.is_some() {
        None
    } else {
        s.stroke_opacity
    };
    let has = |c: &str| start == Some(c) || end == Some(c);
    let marker = |name: &str, vb: &str, rx: &str, size: &str, body: El| {
        El::new("marker")
            .attr("id", format!("marker-{rid}-{name}"))
            .attr("viewBox", vb)
            .attr("refX", rx)
            .attr("refY", "3")
            .attr("markerWidth", size)
            .attr("markerHeight", size)
            .attr("orient", "auto-start-reverse")
            .attr("fill", &color)
            .attr_opt("fill-opacity", opacity.map(fmt_num))
            .child(body)
    };
    let mut out = Vec::new();
    if has("line-arrow") {
        out.push(marker(
            "line-arrow",
            "0 0 3 6",
            "2",
            "8.5",
            El::new("path").attr("d", "M 0.5 0.5 L 3 3 L 0.5 5.5 L 0 5 L 2 3 L 0 1 z"),
        ));
    }
    if has("triangle-arrow") {
        out.push(marker(
            "triangle-arrow",
            "0 0 3 6",
            "2",
            "8.5",
            El::new("path").attr("d", "M 0 0 L 3 3 L 0 6 z"),
        ));
    }
    if has("square-marker") {
        out.push(marker(
            "square-marker",
            "0 0 6 6",
            "3",
            "4.2426",
            El::new("rect")
                .attr("x", 0)
                .attr("y", 0)
                .attr("width", 6)
                .attr("height", 6),
        ));
    }
    if has("circle-marker") {
        out.push(marker(
            "circle-marker",
            "0 0 6 6",
            "3",
            "4",
            El::new("circle").attr("cx", 3).attr("cy", 3).attr("r", 3),
        ));
    }
    if has("diamond-marker") {
        out.push(marker(
            "diamond-marker",
            "0 0 6 6",
            "3",
            "6",
            El::new("path").attr("d", "M 3 0 L 6 3 L 3 6 L 0 3 z"),
        ));
    }
    if has("round") && start != end {
        out.push(marker(
            "round",
            "0 0 6 6",
            "3",
            "6",
            El::new("path").attr("d", "M 3 2.5 A 0.5 0.5 0 0 1 3 3.5 "),
        ));
    }
    if has("square") && start != end {
        out.push(marker(
            "square",
            "0 0 6 6",
            "3",
            "6",
            El::new("rect")
                .attr("x", 3)
                .attr("y", 2.5)
                .attr("width", 0.5)
                .attr("height", 1),
        ));
    }
    out
}

fn stop_els(g: &Gradient, sort: bool) -> Vec<El> {
    let mut stops: Vec<_> = g.stops.iter().collect();
    if sort {
        stops.sort_by(|a, b| {
            a.offset
                .partial_cmp(&b.offset)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    stops
        .into_iter()
        .map(|s| {
            El::new("stop")
                .attr("offset", fmt_num(s.offset))
                .attr("stop-color", &s.color)
                .attr_opt("stop-opacity", s.opacity.map(fmt_num))
        })
        .collect()
}

/// `linear-gradient` / `radial-gradient`.
pub fn gradient_el(id: &str, g: &Gradient, shape: &Shape, force_transform: bool) -> El {
    if g.kind == "radial" {
        return radial_gradient_el(id, g, shape);
    }
    let mut el = El::new("linearGradient")
        .attr("id", id)
        .attr("x1", fmt_num(g.start_x))
        .attr("y1", fmt_num(g.start_y))
        .attr("x2", fmt_num(g.end_x))
        .attr("y2", fmt_num(g.end_y));
    if force_transform {
        let m = shape.transform_matrix_around(Point::new(0.5, 0.5));
        el.set("gradientTransform", m.to_svg());
    }
    for s in stop_els(g, true) {
        el.push(s);
    }
    el
}

fn radial_gradient_el(id: &str, g: &Gradient, shape: &Shape) -> El {
    let path = shape.is_path();
    let transform = if path {
        shape.transform.unwrap_or_default()
    } else {
        Matrix::IDENTITY
    };
    let transform_inv = if path {
        shape.transform_inverse.unwrap_or_default()
    } else {
        Matrix::IDENTITY
    };
    let start = Point::new(g.start_x, g.start_y);
    let vec = Point::new(g.end_x - g.start_x, g.end_y - g.start_y);
    let angle = vec.y.atan2(vec.x).to_degrees() + 90.0;
    let bounds = shape.points_rect();
    let sel = shape.selrect();
    let factor = if path && bounds.height != 0.0 {
        sel.height / bounds.height
    } else {
        1.0
    };
    let m = Matrix::IDENTITY
        .multiply(&Matrix::translate(start.x, start.y))
        .multiply(&transform)
        .multiply(&Matrix::rotate(angle))
        .multiply(&Matrix::scale(g.width, factor))
        .multiply(&transform_inv)
        .multiply(&Matrix::translate(-start.x, -start.y));
    let mut el = El::new("radialGradient")
        .attr("id", id)
        .attr("cx", fmt_num(g.start_x))
        .attr("cy", fmt_num(g.start_y))
        .attr("r", fmt_num((vec.x * vec.x + vec.y * vec.y).sqrt()))
        .attr("gradientTransform", m.to_svg());
    for s in stop_els(g, false) {
        el.push(s);
    }
    el
}

impl El {
    pub(super) fn child_nodes(mut self, nodes: Vec<Node>) -> El {
        self.extend(nodes);
        self
    }
}

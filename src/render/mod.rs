//! SVG generation, ported from Penpot's frontend renderers
//! (`frontend/src/app/main/ui/shapes/*` and `app.main.render`).
//!
//! The goal is to emit the same SVG structure Penpot produces when exporting,
//! so that a standards-compliant rasterizer (resvg) gives the same pixels.

pub mod boolean;
pub mod bounds;
mod filters;
pub mod layout;
mod paint;
pub mod path;
mod svgattrs;
mod svgraw;
mod text;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use crate::geom::{Rect, fmt_num};
use crate::model::{Page, Shape};
use crate::xml::{El, Node};

pub use text::{primary_family, text_strings, used_fonts as text_fonts};

/// Resolves things the renderer needs from outside the page.
pub trait Resources {
    /// Data URI for a file media id, if the image is available.
    fn image_data_uri(&self, media_id: &str) -> Option<String>;
    /// CSS `font-family` value to use for a family name found in the file.
    fn font_family(&self, family: &str, weight: &str, style: &str) -> String;
    /// Width in px of `text` set in the given font at `size` px.
    fn measure_text(&self, family: &str, weight: &str, style: &str, size: f64, text: &str) -> f64;
    /// (ascent, descent) per em of the font used for a family.
    fn font_metrics(&self, family: &str, weight: &str, style: &str) -> (f64, f64);
}

pub struct Renderer<'a> {
    pub page: &'a Page,
    res: &'a dyn Resources,
    counter: Cell<usize>,
    image_cache: RefCell<HashMap<String, Option<String>>>,
    /// Fill inherited from an imported-SVG group, per child shape id.
    wrapper_fill: RefCell<HashMap<String, Option<String>>>,
    /// Id of the outermost imported-SVG group being drawn (scopes `<style>`).
    svg_root_id: RefCell<Option<String>>,
    /// Id remapping for the svg-raw root being drawn.
    svg_ids: RefCell<Option<HashMap<String, String>>>,
    warnings: RefCell<Vec<String>>,
}

pub struct RenderedSvg {
    pub svg: String,
    /// Canvas coordinates of the top-left corner.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl<'a> Renderer<'a> {
    pub fn new(page: &'a Page, res: &'a dyn Resources) -> Self {
        Renderer {
            page,
            res,
            counter: Cell::new(0),
            image_cache: RefCell::new(HashMap::new()),
            wrapper_fill: RefCell::new(HashMap::new()),
            svg_root_id: RefCell::new(None),
            svg_ids: RefCell::new(None),
            warnings: RefCell::new(Vec::new()),
        }
    }

    pub fn take_warnings(&self) -> Vec<String> {
        let mut w = std::mem::take(&mut *self.warnings.borrow_mut());
        w.sort();
        w.dedup();
        w
    }

    fn warn(&self, msg: impl Into<String>) {
        self.warnings.borrow_mut().push(msg.into());
    }

    fn next_rid(&self) -> String {
        let n = self.counter.get() + 1;
        self.counter.set(n);
        format!("r{n}")
    }

    fn image_uri(&self, media_id: &str) -> Option<String> {
        if let Some(v) = self.image_cache.borrow().get(media_id) {
            return v.clone();
        }
        let uri = self.res.image_data_uri(media_id);
        if uri.is_none() {
            self.warn(format!("image {media_id} is missing from the file"));
        }
        self.image_cache
            .borrow_mut()
            .insert(media_id.to_string(), uri.clone());
        uri
    }

    /// Penpot's `page-svg`: every top-level shape on the page. `view`, in
    /// canvas coordinates, replaces the page's bounds (a crop).
    pub fn render_page(&self, background: Option<&str>, view: Option<Rect>) -> RenderedSvg {
        let shapes = self.page.root_shapes();
        let bounds = Rect::join(
            shapes
                .iter()
                .map(|s| bounds::get_object_bounds(self.page, s, true)),
        )
        .unwrap_or(Rect::new(0.0, 0.0, 100.0, 100.0));
        let bounds = view.unwrap_or(bounds);
        let nodes: Vec<Node> = shapes
            .iter()
            .filter_map(|s| self.shape_wrapper(s))
            .collect();
        self.svg_document(bounds, background, nodes)
    }

    /// Penpot's `object-svg`: a single shape (usually a board) and its
    /// children. `view`, in canvas coordinates, replaces its bounds (a crop).
    pub fn render_object(
        &self,
        shape: &Shape,
        background: Option<&str>,
        view: Option<Rect>,
    ) -> RenderedSvg {
        let mut shape = shape.clone();
        if shape.hide_fill_on_export {
            shape.fills.clear();
        }
        // An explicitly exported shape is drawn even if hidden in the editor.
        shape.hidden = false;
        let bounds = view.unwrap_or_else(|| bounds::get_object_bounds(self.page, &shape, false));
        let nodes: Vec<Node> = self.shape_wrapper(&shape).into_iter().collect();
        self.svg_document(bounds, background, nodes)
    }

    fn svg_document(&self, b: Rect, background: Option<&str>, nodes: Vec<Node>) -> RenderedSvg {
        let width = b.width.max(1.0);
        let height = b.height.max(1.0);
        let mut svg = El::new("svg")
            .attr("xmlns", "http://www.w3.org/2000/svg")
            .attr("xmlns:xlink", "http://www.w3.org/1999/xlink")
            .attr("version", "1.1")
            .attr(
                "viewBox",
                format!(
                    "{} {} {} {}",
                    fmt_num(b.x),
                    fmt_num(b.y),
                    fmt_num(width),
                    fmt_num(height)
                ),
            )
            .attr("width", fmt_num(width))
            .attr("height", fmt_num(height))
            .attr("fill", "none");
        if let Some(bg) = background {
            svg.push(
                El::new("rect")
                    .attr("x", fmt_num(b.x))
                    .attr("y", fmt_num(b.y))
                    .attr("width", fmt_num(width))
                    .attr("height", fmt_num(height))
                    .attr("fill", bg),
            );
        }
        svg.extend(nodes);
        RenderedSvg {
            svg: svg.to_string(),
            x: b.x,
            y: b.y,
            width,
            height,
        }
    }

    /// `shape-wrapper`: dispatch on shape type.
    pub fn shape_wrapper(&self, shape: &Shape) -> Option<Node> {
        if shape.hidden {
            return None;
        }
        if shape.is_svg_raw() {
            return self.svg_raw_wrapper(shape);
        }
        let rid = self.next_rid();
        let content: Vec<Node> = match shape.kind.as_str() {
            "rect" => self.rect_shape(shape, &rid),
            "circle" => self.circle_shape(shape, &rid),
            "path" => self.path_shape(shape, &rid),
            "bool" => self.bool_shape(shape, &rid),
            "image" => self.image_shape(shape, &rid),
            "text" => self.text_shape(shape, &rid),
            "frame" => self.frame_shape(shape, &rid),
            "group" => self.group_shape(shape, &rid),
            other => {
                self.warn(format!("unsupported shape type '{other}'"));
                vec![]
            }
        };
        Some(self.shape_container(shape, &rid, content).into())
    }

    /// `shape-container`: the `<g>` around every shape, with its defs.
    fn shape_container(&self, shape: &Shape, rid: &str, children: Vec<Node>) -> El {
        let mut g = El::new("g").attr("id", format!("shape-{}", shape.id));
        if !shape.is_frame()
            && let Some(o) = shape.opacity
            && o < 1.0
        {
            g.set_style("opacity", fmt_num(o));
        }
        if let Some(bm) = shape.blend_mode.as_deref()
            && bm != "normal"
        {
            g.set_style("mix-blend-mode", bm);
        }
        if shape.is_group() {
            self.add_fill_props(&mut g, shape, 0, rid);
        }
        if (shape.is_group() || shape.is_svg_raw()) && filters::filter_str(shape).is_some() {
            g.set("filter", format!("url(#filter-{rid})"));
        }

        let mut defs = El::new("defs");
        defs.extend(self.svg_defs(shape, rid));
        if !shape.is_frame() && (shape.has_visible_shadows() || shape.visible_blur().is_some()) {
            defs.extend(filters::filter_def(shape, &format!("filter-{rid}")).map(Node::El));
            let mut no_blur = shape.clone();
            no_blur.blur = None;
            defs.extend(
                filters::filter_def(&no_blur, &format!("filter-shadow-{rid}")).map(Node::El),
            );
            let mut no_shadow = shape.clone();
            no_shadow.shadow.clear();
            defs.extend(
                filters::filter_def(&no_shadow, &format!("filter-blur-{rid}")).map(Node::El),
            );
        }
        defs.extend(self.frame_clip_def(shape, rid).map(Node::El));
        if !shape.is_text() {
            defs.extend(self.fills_defs(shape, rid));
        }
        if !defs.children.is_empty() {
            g.push(defs);
        }

        // Children of imported SVG groups inherit the group's fill.
        if shape.is_group() && shape.has_svg_attrs {
            let fill = g.get_style("fill").map(str::to_string);
            let mut wf = self.wrapper_fill.borrow_mut();
            for c in &shape.shapes {
                wf.insert(c.clone(), fill.clone());
            }
        }
        g.extend(children);
        g
    }

    /// `add-border-props!`: rounded corners for rects, boards and images.
    fn border_el(&self, shape: &Shape) -> El {
        let (x, y, w, h) = (shape.x, shape.y, shape.width, shape.height);
        let (r1, r2, r3, r4) = (shape.r1, shape.r2, shape.r3, shape.r4);
        let mut el;
        if r1 == r2 && r2 == r3 && r3 == r4 {
            el = El::new("rect");
            let r = match r1 {
                Some(r) if r.abs() > 1e-9 => fix_radius(w, h, &[r])[0],
                _ => 0.0,
            };
            if r != 0.0 {
                el.set("rx", fmt_num(r));
                el.set("ry", fmt_num(r));
            }
            el.set("x", fmt_num(x)).set("y", fmt_num(y));
            el.set("width", fmt_num(w)).set("height", fmt_num(h));
        } else {
            let rs = [
                r1.unwrap_or(0.0),
                r2.unwrap_or(0.0),
                r3.unwrap_or(0.0),
                r4.unwrap_or(0.0),
            ];
            let [r1, r2, r3, r4] = <[f64; 4]>::try_from(fix_radius(w, h, &rs)).unwrap();
            let top = w - r1 - r2;
            let right = h - r2 - r3;
            let bottom = w - r3 - r4;
            let left = h - r4 - r1;
            let f = fmt_num;
            let d = format!(
                "M{},{} h{} a{},{} 0 0 1 {},{} v{} a{},{} 0 0 1 {},{} h{} a{},{} 0 0 1 {},{} v{} a{},{} 0 0 1 {},{} z",
                f(x + r1),
                f(y),
                f(top),
                f(r2),
                f(r2),
                f(r2),
                f(r2),
                f(right),
                f(r3),
                f(r3),
                f(-r3),
                f(r3),
                f(-bottom),
                f(r4),
                f(r4),
                f(-r4),
                f(-r4),
                f(-left),
                f(r1),
                f(r1),
                f(r1),
                f(-r1)
            );
            el = El::new("path");
            el.set("d", d);
        }
        if let Some(t) = shape.transform_str() {
            el.set("transform", t);
        }
        el
    }

    fn rect_shape(&self, shape: &Shape, rid: &str) -> Vec<Node> {
        let el = self.border_el(shape);
        self.shape_custom_strokes(shape, rid, el, 0)
    }

    fn circle_shape(&self, shape: &Shape, rid: &str) -> Vec<Node> {
        let (x, y, w, h) = (shape.x, shape.y, shape.width, shape.height);
        let el = El::new("ellipse")
            .attr("cx", fmt_num(x + w / 2.0))
            .attr("cy", fmt_num(y + h / 2.0))
            .attr("rx", fmt_num(w / 2.0))
            .attr("ry", fmt_num(h / 2.0))
            .attr_opt("transform", shape.transform_str());
        self.shape_custom_strokes(shape, rid, el, 0)
    }

    fn path_shape(&self, shape: &Shape, rid: &str) -> Vec<Node> {
        let el = El::new("path").attr("d", path::to_svg_d(&shape.content));
        self.shape_custom_strokes(shape, rid, el, 0)
    }

    fn bool_shape(&self, shape: &Shape, rid: &str) -> Vec<Node> {
        if !shape.content.is_null() {
            return self.path_shape(shape, rid);
        }
        // Not stored in the file: compute it like Penpot does on load.
        let d = boolean::bool_path(self.page, shape);
        let mut s = shape.clone();
        s.content = serde_json::Value::String(d.clone());
        let el = El::new("path").attr("d", d).attr("fill-rule", "evenodd");
        self.shape_custom_strokes(&s, rid, el, 0)
    }

    fn image_shape(&self, shape: &Shape, rid: &str) -> Vec<Node> {
        let mut el = self.border_el(shape);
        self.add_fill_props(&mut el, shape, 0, rid);
        self.shape_custom_strokes(shape, rid, el, 0)
    }

    fn frame_clip_def(&self, shape: &Shape, rid: &str) -> Option<El> {
        if !shape.is_frame() || shape.show_content {
            return None;
        }
        Some(
            El::new("clipPath")
                .attr("id", format!("frame-clip-{}-{}", shape.id, rid))
                .attr("class", "frame-clip frame-clip-def")
                .child(self.border_el(shape)),
        )
    }

    fn frame_shape(&self, shape: &Shape, rid: &str) -> Vec<Node> {
        let mut childs = self.page.children(&shape.id);
        if shape.has_layout() {
            childs = sort_layout_children_z_index(childs, shape.is_flex_reverse());
        }
        let children: Vec<Node> = childs
            .into_iter()
            .filter_map(|c| self.shape_wrapper(c))
            .collect();
        vec![self.frame_container(shape, rid, children).into()]
    }

    /// `frame-container`.
    fn frame_container(&self, shape: &Shape, rid: &str, children: Vec<Node>) -> El {
        let mut no_shadow = shape.clone();
        no_shadow.shadow.clear();
        let mut no_blur = shape.clone();
        no_blur.blur = None;

        let el = self.border_el(shape).attr("class", "frame-background");

        let mut clip_g = El::new("g").attr("fill", "none");
        if !shape.show_content {
            clip_g.set(
                "clip-path",
                format!("url(#frame-clip-{}-{})", shape.id, rid),
            );
        }
        clip_g.push(self.shape_fills(shape, rid, el.clone(), 0));
        clip_g.push(
            El::new("g")
                .attr("class", "frame-children")
                .child_all(children),
        );

        let mut shadows_g = El::new("g").attr("class", "frame-container-shadows");
        if filters::filter_str(&no_blur).is_some() {
            shadows_g.set("filter", format!("url(#filter-shadow-{rid})"));
        }
        shadows_g.push(clip_g);

        let mut blur_g = El::new("g").attr("class", "frame-container-blur");
        if filters::filter_str(&no_shadow).is_some() {
            blur_g.set("filter", format!("url(#filter-blur-{rid})"));
        }
        let mut defs = El::new("defs");
        defs.extend(filters::filter_def(&no_blur, &format!("filter-shadow-{rid}")).map(Node::El));
        defs.extend(filters::filter_def(&no_shadow, &format!("filter-blur-{rid}")).map(Node::El));
        if !defs.children.is_empty() {
            blur_g.push(defs);
        }
        blur_g.push(shadows_g);
        if let Some(strokes) = self.shape_strokes(shape, rid, el) {
            blur_g.push(strokes);
        }

        let mut wrapper = El::new("g").attr("class", "frame-container-wrapper");
        if let Some(o) = shape.opacity
            && o < 1.0
        {
            wrapper.set("opacity", fmt_num(o));
        }
        wrapper.push(blur_g);
        wrapper
    }

    fn group_shape(&self, shape: &Shape, rid: &str) -> Vec<Node> {
        let childs = self.page.children(&shape.id);
        let is_svg_root = shape.has_svg_attrs && self.svg_root_id.borrow().is_none();
        if is_svg_root {
            *self.svg_root_id.borrow_mut() = Some(shape.id.clone());
        }

        let out = if shape.masked_group && !childs.is_empty() {
            let mask = childs[0];
            let mut inner = El::new("g").attr("mask", format!("url(#{rid}-{}-mask)", mask.id));
            inner.push(self.mask_defs(mask, rid));
            inner.extend(childs[1..].iter().filter_map(|c| self.shape_wrapper(c)));
            let outer = El::new("g")
                .attr("clip-path", format!("url(#{rid}-{}-clip)", mask.id))
                .child(inner);
            vec![outer.into()]
        } else {
            childs
                .into_iter()
                .filter_map(|c| self.shape_wrapper(c))
                .collect()
        };

        if is_svg_root {
            *self.svg_root_id.borrow_mut() = None;
        }
        out
    }

    /// `mask-factory`: defs that turn the first child of a masked group into a mask.
    fn mask_defs(&self, mask: &Shape, rid: &str) -> El {
        let svg_text = mask.is_text() && !mask.position_data.is_empty();
        let points = mask
            .points
            .iter()
            .map(|p| format!("{},{}", fmt_num(p.x), fmt_num(p.y)))
            .collect::<Vec<_>>()
            .join(" ");
        let b = mask.points_rect();
        let filter_id = format!("{rid}-{}-filter", mask.id);

        let mut mshape = mask.clone();
        mshape.shadow.clear();
        mshape.blur = None;
        if mask.is_text() {
            text::set_white_fill(&mut mshape);
        }

        let mut g = El::new("g");
        if !svg_text {
            g.set("filter", format!("url(#{filter_id})"));
        }
        g.extend(self.shape_wrapper(&mshape));

        El::new("defs")
            .child(
                El::new("filter")
                    .attr("id", &filter_id)
                    .child(
                        El::new("feFlood")
                            .attr("flood-color", "white")
                            .attr("result", "FloodResult"),
                    )
                    .child(
                        El::new("feComposite")
                            .attr("in", "FloodResult")
                            .attr("in2", "SourceGraphic")
                            .attr("operator", "in")
                            .attr("result", "comp"),
                    ),
            )
            .child(
                El::new("clipPath")
                    .attr("class", "mask-clip-path")
                    .attr("id", format!("{rid}-{}-clip", mask.id))
                    .child(El::new("polyline").attr("points", points)),
            )
            .child(
                El::new("mask")
                    .attr("class", "mask-shape")
                    .attr("id", format!("{rid}-{}-mask", mask.id))
                    .attr("x", fmt_num(b.x))
                    .attr("y", fmt_num(b.y))
                    .attr("width", fmt_num(b.width))
                    .attr("height", fmt_num(b.height))
                    .attr("maskUnits", "userSpaceOnUse")
                    .child(g),
            )
    }
}

impl El {
    fn child_all(mut self, nodes: Vec<Node>) -> El {
        self.extend(nodes);
        self
    }
}

/// CSS corner-overlap rule (`fix-radius`).
fn fix_radius(w: f64, h: f64, rs: &[f64]) -> Vec<f64> {
    let zdiv = |a: f64, b: f64| if b.abs() < 1e-9 { f64::INFINITY } else { a / b };
    let f = if rs.len() == 1 {
        let r = rs[0];
        1f64.min(zdiv(w, 2.0 * r)).min(zdiv(h, 2.0 * r))
    } else {
        let (r1, r2, r3, r4) = (rs[0], rs[1], rs[2], rs[3]);
        1f64.min(zdiv(w, r1 + r2))
            .min(zdiv(h, r2 + r3))
            .min(zdiv(w, r3 + r4))
            .min(zdiv(h, r4 + r1))
    };
    if f < 1.0 {
        rs.iter().map(|r| r * f).collect()
    } else {
        rs.to_vec()
    }
}

/// `sort-layout-children-z-index`.
fn sort_layout_children_z_index(children: Vec<&Shape>, reverse: bool) -> Vec<&Shape> {
    let mut indexed: Vec<(usize, &Shape)> = children.into_iter().enumerate().collect();
    indexed.sort_by(|(ia, a), (ib, b)| {
        let za = a.layout_item_z_index.unwrap_or(0.0);
        let zb = b.layout_item_z_index.unwrap_or(0.0);
        za.partial_cmp(&zb)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| if reverse { ia.cmp(ib) } else { ib.cmp(ia) })
    });
    indexed.into_iter().map(|(_, s)| s).collect()
}

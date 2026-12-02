//! Imported SVG content: port of `svg_raw.cljs` and `svg_defs.cljs`.

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::geom::{Matrix, Rect};
use crate::model::Shape;
use crate::model::de::value_f64;
use crate::xml::{El, Node};

use super::Renderer;
use super::bounds::get_shape_filter_bounds;
use super::svgattrs::{self, apply_attrs};

const GRAPHIC_ELEMENTS: &[&str] = &[
    "svg", "circle", "ellipse", "image", "line", "path", "polygon", "polyline", "rect", "symbol",
    "text", "textPath", "use",
];
const GRADIENT_TAGS: &[&str] = &["linearGradient", "radialGradient"];

fn tag_of(v: &Value) -> Option<&str> {
    v.get("tag")
        .and_then(|t| t.as_str())
        .map(|t| t.trim_start_matches(':'))
}

fn attr<'a>(attrs: &'a Map<String, Value>, camel: &str, kebab: &str) -> Option<&'a str> {
    attrs
        .get(camel)
        .or_else(|| attrs.get(kebab))
        .and_then(|v| v.as_str())
}

/// `csvg/svg-transform-matrix`: maps the imported viewBox onto the shape.
pub fn svg_transform_matrix(shape: &Shape) -> Matrix {
    let Some(vb) = shape.svg_viewbox else {
        return Matrix::IDENTITY;
    };
    if vb.width == 0.0 || vb.height == 0.0 {
        return Matrix::IDENTITY;
    }
    let sel = shape.selrect();
    let sx = sel.width / vb.width;
    let sy = sel.height / vb.height;
    let base = if shape.is_path() || shape.is_group() {
        shape.transform_matrix()
    } else {
        Matrix::IDENTITY
    };
    base.multiply(&Matrix::translate(sel.x - sx * vb.x, sel.y - sy * vb.y))
        .multiply(&Matrix::scale(sx, sy))
}

fn collect_ids(v: &Value, out: &mut Vec<String>) {
    if let Some(id) = v
        .get("attrs")
        .and_then(|a| a.get("id"))
        .and_then(|i| i.as_str())
    {
        out.push(id.to_string());
    }
    if let Some(children) = v.get("content").and_then(|c| c.as_array()) {
        for c in children {
            collect_ids(c, out);
        }
    }
}

/// Prefix every selector of a stylesheet so it only applies inside `scope`.
fn scope_css(css: &str, scope: &str) -> String {
    let mut out = String::new();
    for block in css.split('}') {
        let Some((sel, body)) = block.split_once('{') else {
            continue;
        };
        let sel = sel.trim();
        if sel.is_empty() {
            continue;
        }
        if sel.starts_with('@') {
            out.push_str(&format!("{sel}{{{body}}}"));
            continue;
        }
        let scoped: Vec<String> = sel
            .split(',')
            .map(|s| format!("{scope} {}", s.trim()))
            .collect();
        out.push_str(&format!("{}{{{}}}", scoped.join(","), body));
    }
    out
}

impl Renderer<'_> {
    pub(super) fn map_svg_id(&self, id: &str) -> String {
        self.svg_ids
            .borrow()
            .as_ref()
            .and_then(|m| m.get(id).cloned())
            .unwrap_or_else(|| id.to_string())
    }

    pub(super) fn svg_raw_wrapper(&self, shape: &Shape) -> Option<Node> {
        let rid = self.next_rid();
        let tag = tag_of(&shape.content);
        let wrap = shape.content.is_object()
            && tag != Some("tspan")
            && (tag == Some("svg") || shape.has_svg_attrs);
        let inner = self.svg_raw_shape(shape, &rid)?;
        if wrap {
            Some(self.shape_container(shape, &rid, vec![inner]).into())
        } else {
            Some(inner)
        }
    }

    fn svg_raw_children(&self, shape: &Shape) -> Vec<Node> {
        self.page
            .children(&shape.id)
            .into_iter()
            .filter_map(|c| self.shape_wrapper(c))
            .collect()
    }

    fn svg_raw_shape(&self, shape: &Shape, rid: &str) -> Option<Node> {
        let content = &shape.content;
        if let Value::String(s) = content {
            return Some(Node::Text(s.clone()));
        }
        let tag = tag_of(content)?;

        if tag == "style" {
            let css: String = content
                .get("content")
                .and_then(|c| c.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|i| i.as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            let scope = self
                .svg_root_id
                .borrow()
                .as_ref()
                .map(|id| format!("#shape-{id}"))
                .unwrap_or_default();
            let css = if scope.is_empty() {
                css
            } else {
                scope_css(&css, &scope)
            };
            return Some(El::new("style").child(Node::Text(css)).into());
        }

        if tag == "svg" {
            let mut ids = Vec::new();
            collect_ids(content, &mut ids);
            let mapping: HashMap<String, String> = ids
                .into_iter()
                .map(|id| (id.clone(), format!("{rid}-{id}")))
                .collect();
            let previous = self.svg_ids.replace(Some(mapping));

            let mut svg = El::new("svg");
            self.add_fill_props(&mut svg, shape, 0, rid);
            svg.unset("transform");
            svg.set("x", crate::geom::fmt_num(shape.x));
            svg.set("y", crate::geom::fmt_num(shape.y));
            svg.set("width", crate::geom::fmt_num(shape.width));
            svg.set("height", crate::geom::fmt_num(shape.height));
            svg.set("preserveAspectRatio", "none");
            svg.extend(self.svg_raw_children(shape));

            self.svg_ids.replace(previous);
            let g = El::new("g")
                .attr("class", "svg-raw")
                .attr_opt("transform", shape.transform_str())
                .child(svg);
            return Some(g.into());
        }

        let mut s = shape.clone();
        let mapped: Map<String, Value> = s
            .svg_attrs
            .iter()
            .map(|(k, v)| {
                let v = match v {
                    Value::String(sv) if k == "id" => Value::String(self.map_svg_id(sv)),
                    Value::String(sv) => {
                        Value::String(svgattrs::rewrite_refs(sv, &|id| self.map_svg_id(id)))
                    }
                    other => other.clone(),
                };
                (k.clone(), v)
            })
            .collect();
        s.svg_attrs = mapped;
        if GRAPHIC_ELEMENTS.contains(&tag) {
            let existing = s
                .svg_attrs
                .get("transform")
                .and_then(|t| t.as_str())
                .unwrap_or("");
            let t = format!("{} {}", svg_transform_matrix(shape).to_svg(), existing);
            s.svg_attrs
                .insert("transform".into(), Value::String(t.trim().to_string()));
        } else {
            s.svg_attrs.remove("transform");
        }

        let mut el = El::new(tag);
        self.add_fill_props(&mut el, &s, 0, rid);
        if let Some(id) = shape.svg_attrs.get("id").and_then(|v| v.as_str()) {
            let mapped = self.map_svg_id(id);
            if mapped != id {
                el.set("id", mapped);
            }
        }
        el.extend(self.svg_raw_children(shape));
        Some(el.into())
    }

    /// `svg-defs*`: definitions carried over from an imported SVG.
    pub(super) fn svg_defs(&self, shape: &Shape, rid: &str) -> Vec<Node> {
        if shape.svg_defs.is_empty() {
            return vec![];
        }
        let mut transform = if shape.is_svg_raw() {
            Matrix::IDENTITY
        } else {
            svg_transform_matrix(shape)
        };
        if let Some(st) = &shape.svg_transform {
            transform = transform.multiply(st);
        }
        let defs = &shape.svg_defs;
        let prefix = |id: &str| {
            if defs.contains_key(id) {
                format!("{rid}-{id}")
            } else {
                id.to_string()
            }
        };
        defs.values()
            .filter_map(|node| {
                let bounds = def_bounds(node, shape, &transform);
                self.svg_node(node, &prefix, &transform, bounds)
            })
            .collect()
    }

    fn svg_node(
        &self,
        node: &Value,
        prefix: &dyn Fn(&str) -> String,
        t: &Matrix,
        bounds: Option<Rect>,
    ) -> Option<Node> {
        if let Value::String(s) = node {
            return Some(Node::Text(s.clone()));
        }
        let tag = tag_of(node)?;
        let empty = Map::new();
        let attrs = node
            .get("attrs")
            .and_then(|a| a.as_object())
            .unwrap_or(&empty);
        let units = |camel: &str, kebab: &str, default: &str| {
            attr(attrs, camel, kebab).unwrap_or(default).to_string()
        };

        let tf_gradient = GRADIENT_TAGS.contains(&tag)
            && units("gradientUnits", "gradient-units", "objectBoundingBox") == "userSpaceOnUse";
        let tf_pattern = tag == "pattern"
            && units(
                "patternContentUnits",
                "pattern-content-units",
                "userSpaceOnUse",
            ) == "userSpaceOnUse"
            && units("patternUnits", "pattern-units", "userSpaceOnUse") == "userSpaceOnUse";
        let tf_clip = tag == "clipPath"
            && units("clipPathUnits", "clip-path-units", "userSpaceOnUse") == "userSpaceOnUse";
        let tf_filter = tag == "filter"
            && units("filterUnits", "filter-units", "objectBoundingBox") == "userSpaceOnUse";
        let tf_mask = tag == "mask"
            && units("maskUnits", "mask-units", "objectBoundingBox") == "userSpaceOnUse";

        let mut el = El::new(tag);
        apply_attrs(&mut el, attrs, prefix);
        let add_matrix = |el: &mut El, key: &str| {
            let v = match el.get(key) {
                Some(existing) => format!("{} {existing}", t.to_svg()),
                None => t.to_svg(),
            };
            el.set(key, v);
        };
        if tf_gradient {
            add_matrix(&mut el, "gradientTransform");
        }
        if tf_pattern {
            add_matrix(&mut el, "patternTransform");
        }
        if tf_clip {
            add_matrix(&mut el, "transform");
        }
        if let (true, Some(bounds)) = (tf_filter || tf_mask, bounds) {
            el.set("x", crate::geom::fmt_num(bounds.x));
            el.set("y", crate::geom::fmt_num(bounds.y));
            el.set("width", crate::geom::fmt_num(bounds.width));
            el.set("height", crate::geom::fmt_num(bounds.height));
        }

        let children: Vec<Node> = node
            .get("content")
            .and_then(|c| c.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|c| self.svg_node(c, prefix, t, bounds))
                    .collect()
            })
            .unwrap_or_default();
        if tag == "mask" {
            el.push(
                El::new("g")
                    .attr("class", "svg-mask-wrapper")
                    .attr("transform", t.to_svg())
                    .child_nodes(children),
            );
        } else {
            el.extend(children);
        }
        Some(el.into())
    }
}

fn def_bounds(node: &Value, shape: &Shape, t: &Matrix) -> Option<Rect> {
    let tag = tag_of(node).unwrap_or("");
    if tag == "mask" || tag == "filter" {
        let empty = Map::new();
        let a = node
            .get("attrs")
            .and_then(|a| a.as_object())
            .unwrap_or(&empty);
        let n = |k: &str| a.get(k).and_then(value_f64);
        return match (n("x"), n("y"), n("width"), n("height")) {
            (Some(x), Some(y), Some(w), Some(h)) => Some(Rect::new(x, y, w, h).transform(t)),
            _ => None,
        };
    }
    Some(get_shape_filter_bounds(shape, false))
}

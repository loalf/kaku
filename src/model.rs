//! The shape model: pages and shapes, as the renderer, `lint`, `describe`
//! and the Figma export see them.
//!
//! It is Penpot's shape model, the parts of it kaku needs: the `.kaku`
//! compiler writes shapes in this form, and `.penpot` files already hold
//! them, so both go through the same code. Field names follow the JSON of
//! the v3 `.penpot` exporter (camelCase). Deserialization is deliberately lenient: unknown fields are
//! ignored, `null` becomes the default value and malformed list entries are
//! skipped, so a slightly unexpected file still renders.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::geom::{Matrix, Point, Rect};

pub const ROOT_ID: &str = "00000000-0000-0000-0000-000000000000";

pub mod de {
    //! Lenient deserializers.
    use serde::{Deserialize, Deserializer, de::DeserializeOwned};
    use serde_json::Value;

    pub fn value_f64(v: &Value) -> Option<f64> {
        match v {
            Value::Number(n) => n.as_f64(),
            Value::String(s) => s.trim().trim_end_matches("px").parse().ok(),
            Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    pub fn f64<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        Ok(value_f64(&Value::deserialize(d)?).unwrap_or(0.0))
    }

    pub fn f64_or_one<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        Ok(value_f64(&Value::deserialize(d)?).unwrap_or(1.0))
    }

    pub fn opt_f64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
        Ok(value_f64(&Value::deserialize(d)?).filter(|v| v.is_finite()))
    }

    pub fn bool<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::Bool(b) => b,
            Value::String(s) => s == "true",
            Value::Number(n) => n.as_f64().unwrap_or(0.0) != 0.0,
            _ => false,
        })
    }

    pub fn opt_bool<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::Bool(b) => Some(b),
            _ => None,
        })
    }

    /// Strings, numbers and keywords all become strings; null becomes None.
    pub fn opt_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::String(s) => Some(s.trim_start_matches(':').to_string()),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        })
    }

    pub fn string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
        Ok(opt_string(d)?.unwrap_or_default())
    }

    /// A list where `null` is empty and entries that fail to parse are dropped.
    pub fn vec<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::Array(items) => items
                .into_iter()
                .filter_map(|v| serde_json::from_value(v).ok())
                .collect(),
            _ => Vec::new(),
        })
    }

    pub fn opt<'de, D: Deserializer<'de>, T: DeserializeOwned>(
        d: D,
    ) -> Result<Option<T>, D::Error> {
        let v = Value::deserialize(d)?;
        if v.is_null() {
            return Ok(None);
        }
        Ok(serde_json::from_value(v).ok())
    }

    pub fn map<'de, D: Deserializer<'de>>(
        d: D,
    ) -> Result<serde_json::Map<String, Value>, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::Object(m) => m,
            _ => serde_json::Map::new(),
        })
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct GradientStop {
    #[serde(deserialize_with = "de::string")]
    pub color: String,
    #[serde(deserialize_with = "de::f64")]
    pub offset: f64,
    #[serde(deserialize_with = "de::opt_f64")]
    pub opacity: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Gradient {
    #[serde(rename = "type", deserialize_with = "de::string")]
    pub kind: String,
    #[serde(deserialize_with = "de::f64")]
    pub start_x: f64,
    #[serde(deserialize_with = "de::f64")]
    pub start_y: f64,
    #[serde(deserialize_with = "de::f64")]
    pub end_x: f64,
    #[serde(deserialize_with = "de::f64")]
    pub end_y: f64,
    #[serde(deserialize_with = "de::f64_or_one")]
    pub width: f64,
    #[serde(deserialize_with = "de::vec")]
    pub stops: Vec<GradientStop>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageTransform {
    #[serde(deserialize_with = "de::f64")]
    pub x: f64,
    #[serde(deserialize_with = "de::f64")]
    pub y: f64,
    #[serde(deserialize_with = "de::f64_or_one")]
    pub width: f64,
    #[serde(deserialize_with = "de::f64_or_one")]
    pub height: f64,
}

/// Reference to a file media object (`files/<file>/media/<id>.json`).
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageRef {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::f64")]
    pub width: f64,
    #[serde(deserialize_with = "de::f64")]
    pub height: f64,
    #[serde(deserialize_with = "de::opt_string")]
    pub mtype: Option<String>,
    #[serde(deserialize_with = "de::bool")]
    pub keep_aspect_ratio: bool,
    #[serde(deserialize_with = "de::opt")]
    pub transform: Option<ImageTransform>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Fill {
    #[serde(deserialize_with = "de::opt_string")]
    pub fill_color: Option<String>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub fill_opacity: Option<f64>,
    #[serde(deserialize_with = "de::opt")]
    pub fill_color_gradient: Option<Gradient>,
    #[serde(deserialize_with = "de::opt")]
    pub fill_image: Option<ImageRef>,
    #[serde(deserialize_with = "de::bool")]
    pub hidden: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Stroke {
    #[serde(deserialize_with = "de::opt_string")]
    pub stroke_color: Option<String>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub stroke_opacity: Option<f64>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub stroke_width: Option<f64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub stroke_style: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub stroke_alignment: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub stroke_cap_start: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub stroke_cap_end: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub stroke_color_gradient: Option<Gradient>,
    #[serde(deserialize_with = "de::opt")]
    pub stroke_image: Option<ImageRef>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub stroke_dash: Option<f64>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub stroke_gap: Option<f64>,
    #[serde(deserialize_with = "de::bool")]
    pub hidden: bool,
}

impl Stroke {
    pub fn width(&self) -> f64 {
        self.stroke_width.unwrap_or(1.0)
    }
    pub fn style(&self) -> &str {
        self.stroke_style.as_deref().unwrap_or("solid")
    }
    pub fn alignment(&self) -> &str {
        self.stroke_alignment.as_deref().unwrap_or("center")
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct ShadowColor {
    #[serde(deserialize_with = "de::opt_string")]
    pub color: Option<String>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub opacity: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Shadow {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub style: Option<String>,
    #[serde(deserialize_with = "de::f64")]
    pub offset_x: f64,
    #[serde(deserialize_with = "de::f64")]
    pub offset_y: f64,
    #[serde(deserialize_with = "de::f64")]
    pub blur: f64,
    #[serde(deserialize_with = "de::f64")]
    pub spread: f64,
    #[serde(deserialize_with = "de::bool")]
    pub hidden: bool,
    #[serde(deserialize_with = "de::opt")]
    pub color: Option<ShadowColor>,
}

impl Shadow {
    pub fn style(&self) -> &str {
        self.style.as_deref().unwrap_or("drop-shadow")
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Blur {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(rename = "type", deserialize_with = "de::opt_string")]
    pub kind: Option<String>,
    #[serde(deserialize_with = "de::f64")]
    pub value: f64,
    #[serde(deserialize_with = "de::bool")]
    pub hidden: bool,
}

/// One laid-out run of text, as measured by the Penpot editor.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PositionData {
    #[serde(deserialize_with = "de::f64")]
    pub x: f64,
    #[serde(deserialize_with = "de::f64")]
    pub y: f64,
    #[serde(deserialize_with = "de::f64")]
    pub width: f64,
    #[serde(deserialize_with = "de::f64")]
    pub height: f64,
    #[serde(deserialize_with = "de::opt_string")]
    pub font_family: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub font_size: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub font_weight: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub font_style: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub text_transform: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub text_decoration: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub letter_spacing: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub direction: Option<String>,
    #[serde(deserialize_with = "de::string")]
    pub text: String,
    #[serde(deserialize_with = "de::vec")]
    pub fills: Vec<Fill>,
    /// Set for runs laid out by this tool: don't force the measured width.
    #[serde(skip)]
    pub self_laid_out: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Shape {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::string")]
    pub name: String,
    #[serde(rename = "type", deserialize_with = "de::string")]
    pub kind: String,

    #[serde(deserialize_with = "de::f64")]
    pub x: f64,
    #[serde(deserialize_with = "de::f64")]
    pub y: f64,
    #[serde(deserialize_with = "de::f64")]
    pub width: f64,
    #[serde(deserialize_with = "de::f64")]
    pub height: f64,
    #[serde(deserialize_with = "de::opt")]
    pub selrect: Option<Rect>,
    #[serde(deserialize_with = "de::vec")]
    pub points: Vec<Point>,
    #[serde(deserialize_with = "de::opt")]
    pub transform: Option<Matrix>,
    #[serde(deserialize_with = "de::opt")]
    pub transform_inverse: Option<Matrix>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub flip_x: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub flip_y: Option<bool>,

    #[serde(deserialize_with = "de::opt_string")]
    pub parent_id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub frame_id: Option<String>,
    #[serde(deserialize_with = "de::vec")]
    pub shapes: Vec<String>,

    #[serde(deserialize_with = "de::bool")]
    pub hidden: bool,
    /// Set on component heads (mains and copies).
    #[serde(deserialize_with = "de::opt_string")]
    pub component_id: Option<String>,
    /// Set on the main of a component (the shape copies follow).
    #[serde(deserialize_with = "de::bool")]
    pub main_instance: bool,
    /// On a variant's main: its property values (`Grid, Large`).
    #[serde(deserialize_with = "de::opt_string")]
    pub variant_name: Option<String>,
    /// The board that holds a component's variants.
    #[serde(deserialize_with = "de::bool")]
    pub is_variant_container: bool,
    /// Design tokens linked to the shape: attribute -> token name.
    #[serde(deserialize_with = "de::map")]
    pub applied_tokens: Map<String, Value>,
    /// In a component copy: the shape of the main this one stands for.
    #[serde(deserialize_with = "de::opt_string")]
    pub shape_ref: Option<String>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub opacity: Option<f64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub blend_mode: Option<String>,

    #[serde(deserialize_with = "de::vec")]
    pub fills: Vec<Fill>,
    #[serde(deserialize_with = "de::vec")]
    pub strokes: Vec<Stroke>,
    #[serde(deserialize_with = "de::vec")]
    pub shadow: Vec<Shadow>,
    #[serde(deserialize_with = "de::opt")]
    pub blur: Option<Blur>,

    #[serde(deserialize_with = "de::opt_f64")]
    pub r1: Option<f64>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub r2: Option<f64>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub r3: Option<f64>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub r4: Option<f64>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub rx: Option<f64>,

    /// Path data, bool result, text tree or raw SVG node, depending on type.
    pub content: Value,
    #[serde(deserialize_with = "de::vec")]
    pub position_data: Vec<PositionData>,
    #[serde(deserialize_with = "de::opt_string")]
    pub grow_type: Option<String>,

    #[serde(deserialize_with = "de::bool")]
    pub show_content: bool,
    #[serde(deserialize_with = "de::bool")]
    pub hide_fill_on_export: bool,
    #[serde(deserialize_with = "de::bool")]
    pub masked_group: bool,
    #[serde(deserialize_with = "de::opt_string")]
    pub bool_type: Option<String>,

    #[serde(deserialize_with = "de::opt")]
    pub metadata: Option<ImageRef>,
    #[serde(deserialize_with = "de::opt")]
    pub fill_image: Option<ImageRef>,

    #[serde(deserialize_with = "de::map")]
    pub svg_attrs: Map<String, Value>,
    #[serde(deserialize_with = "de::map")]
    pub svg_defs: Map<String, Value>,
    #[serde(deserialize_with = "de::opt")]
    pub svg_viewbox: Option<Rect>,
    #[serde(deserialize_with = "de::opt")]
    pub svg_transform: Option<Matrix>,
    /// Only present while deserializing: `svgAttrs` was in the JSON at all.
    #[serde(skip)]
    pub has_svg_attrs: bool,

    #[serde(deserialize_with = "de::opt_string")]
    pub layout: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub layout_flex_dir: Option<String>,
    #[serde(deserialize_with = "de::opt_f64")]
    pub layout_item_z_index: Option<f64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub layout_item_absolute: Option<String>,
}

/// Whether a shape's JSON has `svgAttrs` (see [`Shape::has_svg_attrs`]).
fn names_svg_attrs(v: &Value) -> bool {
    v.get("svgAttrs").is_some_and(|a| a.is_object())
}

impl Shape {
    pub fn from_json(v: Value) -> anyhow::Result<Shape> {
        let has_svg_attrs = names_svg_attrs(&v);
        let mut s: Shape = serde_json::from_value(v)?;
        s.has_svg_attrs = has_svg_attrs;
        Ok(s)
    }

    /// [`Shape::from_json`] for JSON that is kept: it is read, not taken.
    pub fn from_json_ref(v: &Value) -> anyhow::Result<Shape> {
        let mut s = Shape::deserialize(v)?;
        s.has_svg_attrs = names_svg_attrs(v);
        Ok(s)
    }

    pub fn is_frame(&self) -> bool {
        self.kind == "frame"
    }
    pub fn is_group(&self) -> bool {
        self.kind == "group"
    }
    pub fn is_text(&self) -> bool {
        self.kind == "text"
    }
    pub fn is_path(&self) -> bool {
        self.kind == "path"
    }
    pub fn is_bool(&self) -> bool {
        self.kind == "bool"
    }
    pub fn is_svg_raw(&self) -> bool {
        self.kind == "svg-raw"
    }
    pub fn is_root(&self) -> bool {
        self.id == ROOT_ID
    }

    pub fn selrect(&self) -> Rect {
        self.selrect
            .unwrap_or_else(|| Rect::new(self.x, self.y, self.width, self.height))
    }

    /// Axis-aligned bounds of the (possibly rotated) shape.
    pub fn points_rect(&self) -> Rect {
        Rect::from_points(&self.points).unwrap_or_else(|| self.selrect())
    }

    pub fn center(&self) -> Point {
        self.selrect().center()
    }

    /// `gsh/transform-matrix`: the shape transform applied around its center.
    pub fn transform_matrix(&self) -> Matrix {
        self.transform_matrix_around(self.center())
    }

    pub fn transform_matrix_around(&self, c: Point) -> Matrix {
        let mut m = Matrix::translate(c.x, c.y);
        if let Some(t) = &self.transform {
            m = m.multiply(t);
        }
        m.multiply(&Matrix::translate(-c.x, -c.y))
    }

    /// `gsh/transform-str`: value for the SVG `transform` attribute, if any.
    pub fn transform_str(&self) -> Option<String> {
        self.transform.as_ref()?;
        let m = self.transform_matrix();
        if m.is_identity() {
            None
        } else {
            Some(m.to_svg())
        }
    }

    pub fn visible_shadows(&self) -> impl Iterator<Item = &Shadow> {
        self.shadow.iter().filter(|s| !s.hidden)
    }

    pub fn has_visible_shadows(&self) -> bool {
        self.visible_shadows().next().is_some()
    }

    pub fn visible_blur(&self) -> Option<&Blur> {
        self.blur.as_ref().filter(|b| !b.hidden)
    }

    pub fn is_flex_reverse(&self) -> bool {
        self.layout.as_deref() == Some("flex")
            && matches!(
                self.layout_flex_dir.as_deref(),
                Some("row-reverse") | Some("column-reverse")
            )
    }

    pub fn has_layout(&self) -> bool {
        matches!(self.layout.as_deref(), Some("flex") | Some("grid"))
    }
}

/// A media object entry (`files/<file>/media/<id>.json`).
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct MediaRef {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::string")]
    pub name: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub media_id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub mtype: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Page {
    pub id: String,
    pub name: String,
    pub background: Option<String>,
    pub objects: HashMap<String, Shape>,
}

impl Page {
    pub fn get(&self, id: &str) -> Option<&Shape> {
        self.objects.get(id)
    }

    /// Children of `id` in paint order (first = bottom-most). A board with
    /// a flex or grid layout lists its children from the top layer down
    /// (the order the layout places them in) and paints them by
    /// `layoutItemZIndex`, then in layout order (`sort-layout-children-z-index`).
    pub fn children(&self, id: &str) -> Vec<&Shape> {
        let Some(parent) = self.objects.get(id) else {
            return Vec::new();
        };
        let children: Vec<&Shape> = parent
            .shapes
            .iter()
            .filter_map(|c| self.objects.get(c))
            .collect();
        if !parent.has_layout() {
            return children;
        }
        let reverse = parent.is_flex_reverse();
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

    /// Top-level shapes of the page (immediate children of the root frame).
    pub fn root_shapes(&self) -> Vec<&Shape> {
        self.children(ROOT_ID)
            .into_iter()
            .filter(|s| !s.is_root())
            .collect()
    }

    pub fn has_content(&self) -> bool {
        !self.root_shapes().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_shape_reads_the_same_whether_its_json_is_taken_or_borrowed() {
        let v = json!({"id": "a", "name": "Blob", "type": "path", "x": 1, "y": 2,
                       "width": 30, "height": 40, "content": "M0,0L30,40Z",
                       "fills": [{"fillColor": "#FF0000", "fillOpacity": 1}],
                       "svgAttrs": {"fillRule": "evenodd"}});
        let taken = Shape::from_json(v.clone()).unwrap();
        let read = Shape::from_json_ref(&v).unwrap();
        assert!(read.has_svg_attrs);
        assert_eq!(format!("{read:?}"), format!("{taken:?}"));
    }
}

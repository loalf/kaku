//! Emission: items to Penpot shapes, with ids, parents and derived geometry.
//!
//! In two passes. [`Index`] runs over every page as it compiles: it gives
//! each item its id and records what the whole file needs (where each shape
//! came from, the components and the ids of their mains' shapes).
//! [`BuiltPage::shapes`] then emits a page's shapes, only for the pages that
//! are asked for: a render needs one page of many.

use super::components::{CompMeta, component_id, component_names};
use super::item::{Body, Item, geom_json, path_key, round2};
use super::*;

/// What emitting a page needs from the whole drawing, shared by its pages.
pub(super) struct FileContext {
    pub(super) file_id: String,
    /// The shape ids of the components' mains, by [`main_key`].
    pub(super) main_ids: HashMap<String, String>,
    pub(super) comp_meta: HashMap<String, CompMeta>,
}

/// The key a component's main shape is known by: the component, and the
/// shape's child-index path in it.
fn main_key(component: &str, path: &[usize]) -> String {
    format!("{component}|{}", path_key(path))
}

/// The first pass over a page's items.
pub(super) struct Index<'a> {
    pub(super) page_id: &'a str,
    pub(super) file_id: &'a str,
    pub(super) origins: &'a mut HashMap<String, Origin>,
    pub(super) main_ids: &'a mut HashMap<String, String>,
    /// The main shapes copies point at, to check once every page is
    /// indexed: a main can be on a later page than its copies.
    pub(super) refs: &'a mut Vec<String>,
    pub(super) components: &'a mut Vec<Value>,
    pub(super) comp_meta: &'a HashMap<String, CompMeta>,
    /// Shape id -> the `note`, `on` and `when` lines about it.
    pub(super) annotations: &'a mut HashMap<String, Vec<Annotation>>,
}

/// The errors without repeats: a component's line compiles once for every
/// variant.
pub(super) fn dedup(errors: Vec<Diag>) -> Vec<Diag> {
    let mut seen = HashSet::new();
    errors
        .into_iter()
        .filter(|e| seen.insert((e.line, e.msg.clone())))
        .collect()
}

impl Index<'_> {
    /// Give `it` and everything in it their ids. `it` is child `index` of
    /// `parent`, whose layer path is `prefix`.
    pub(super) fn item(&mut self, it: &mut Item, parent: &str, index: usize, prefix: &str) {
        let id = make_id(&format!("{}|{parent}|{index}|{}", self.page_id, it.name));
        let path = if prefix.is_empty() {
            it.name.clone()
        } else {
            format!("{prefix}/{}", it.name)
        };
        self.origins.insert(
            id.clone(),
            Origin {
                line: it.line,
                path: path.clone(),
                imported: None,
            },
        );
        let l = &it.link;
        if l.main
            && let Some(c) = &l.comp
        {
            let meta = self.comp_meta.get(c);
            let (path, name, _) = component_names(meta.map_or(c.as_str(), |m| m.name.as_str()));
            let mut rec = json!({
                "id": component_id(self.file_id, c), "name": name, "path": path,
                "mainInstanceId": id, "mainInstancePage": self.page_id,
            });
            if let Some(props) = meta.and_then(|m| m.variant.as_ref()) {
                // A variant: its set is the board it is in.
                rec["variantId"] = json!(parent);
                rec["variantProperties"] = props
                    .iter()
                    .map(|(k, v)| json!({"name": k, "value": v}))
                    .collect();
            }
            self.components.push(rec);
        }
        if let Some((c, p)) = &l.src {
            self.main_ids.insert(main_key(c, p), id.clone());
        }
        if let Some((c, p)) = &l.shape_ref {
            self.refs.push(main_key(c, p));
        }
        if !it.notes.is_empty() {
            self.annotations.insert(id.clone(), it.notes.clone());
        }
        if let Some(children) = it.children_mut() {
            for (i, child) in children.iter_mut().enumerate() {
                self.item(child, &id, i, &path);
            }
        }
        it.id = id;
    }
}

impl BuiltPage {
    /// The page's shapes as Penpot stores them, its root frame first.
    pub fn shapes(&self) -> Vec<Value> {
        let mut em = Emitter {
            page_id: &self.id,
            drawing: &self.drawing,
            shapes: Vec::new(),
        };
        let top: Vec<Value> = self
            .items
            .iter()
            .map(|it| json!(em.emit(it, ROOT_ID, ROOT_ID, None)))
            .collect();
        let mut shapes = vec![root_frame(&self.id, top)];
        shapes.extend(em.shapes);
        shapes
    }
}

struct Emitter<'a> {
    page_id: &'a str,
    drawing: &'a FileContext,
    shapes: Vec<Value>,
}

impl Emitter<'_> {
    /// Emit `it` and everything in it, and return its id. `parent_lay`: the
    /// layout of the board `it` is in.
    fn emit(&mut self, it: &Item, parent: &str, frame: &str, parent_lay: Option<&Lay>) -> String {
        let id = it.id.clone();
        let file_id = self.drawing.file_id.as_str();
        let slot = self.shapes.len();
        self.shapes.push(Value::Null);

        let mut m = Map::new();
        m.insert("id".into(), json!(id));
        m.insert("name".into(), json!(it.name));
        let kind = match &it.body {
            Body::Board { .. } => "frame",
            Body::Group { .. } => "group",
            Body::Rect => "rect",
            Body::Ellipse => "circle",
            Body::Path(_) => "path",
            Body::Text { .. } => "text",
        };
        m.insert("type".into(), json!(kind));
        match &it.body {
            Body::Path(segs) => {
                let (x, y, w, h) = it.bounds();
                geom_json(&mut m, x, y, w.max(0.01), h.max(0.01), 0.0);
                m.insert("content".into(), json!(pathd::to_d(segs)));
            }
            Body::Group { .. } => {
                let (x, y, w, h) = it.bounds();
                geom_json(&mut m, x, y, w.max(0.01), h.max(0.01), 0.0);
            }
            Body::Rect if it.contain => {
                let (x, y, w, h) = it.contained();
                geom_json(&mut m, x, y, w, h, it.rot);
            }
            _ => geom_json(&mut m, it.x, it.y, it.w, it.h, it.rot),
        }
        m.insert("parentId".into(), json!(parent));
        m.insert("frameId".into(), json!(frame));
        m.insert("pageId".into(), json!(self.page_id));
        m.insert("flipX".into(), Value::Null);
        m.insert("flipY".into(), Value::Null);
        m.insert("proportionLock".into(), json!(false));
        m.insert("proportion".into(), json!(1));
        m.insert("fills".into(), Value::Array(it.fills.clone()));
        m.insert("strokes".into(), Value::Array(it.strokes.clone()));
        if matches!(it.body, Body::Rect | Body::Board { .. }) {
            for (k, r) in ["r1", "r2", "r3", "r4"].iter().zip(it.radii) {
                m.insert((*k).into(), json!(r));
            }
        }
        if let Some(o) = it.opacity {
            m.insert("opacity".into(), json!(o));
        }
        if let Some(b) = &it.blend {
            m.insert("blendMode".into(), json!(b));
        }
        if it.hidden {
            m.insert("hidden".into(), json!(true));
        }
        if !it.shadows.is_empty() {
            let shadows: Vec<Value> = it
                .shadows
                .iter()
                .enumerate()
                .map(|(k, s)| {
                    let mut s = s.clone();
                    s["id"] = json!(make_id(&format!("{id}|shadow|{k}")));
                    s
                })
                .collect();
            m.insert("shadow".into(), Value::Array(shadows));
        }
        if let Some(b) = it.blur {
            m.insert(
                "blur".into(),
                json!({"id": make_id(&format!("{id}|blur")), "type": "layer-blur", "value": b, "hidden": false}),
            );
        }
        let l = &it.link;
        if let Some(c) = &l.comp {
            m.insert("componentId".into(), json!(component_id(file_id, c)));
            m.insert("componentFile".into(), json!(file_id));
        }
        if l.root {
            m.insert("componentRoot".into(), json!(true));
        }
        if l.main
            && let Some(c) = &l.comp
        {
            m.insert("mainInstance".into(), json!(true));
            if let Some(props) = self
                .drawing
                .comp_meta
                .get(c)
                .and_then(|m| m.variant.as_ref())
            {
                // A variant: its set is the board it is in.
                m.insert("variantId".into(), json!(parent));
                let values: Vec<&str> = props.iter().map(|(_, v)| v.as_str()).collect();
                m.insert("variantName".into(), json!(values.join(", ")));
            }
        }
        if it.variant_container {
            m.insert("isVariantContainer".into(), json!(true));
        }
        // Compiling checked that every copy has its main.
        if let Some((c, p)) = &l.shape_ref
            && let Some(main) = self.drawing.main_ids.get(&main_key(c, p))
        {
            m.insert("shapeRef".into(), json!(main));
        }
        if !l.touched.is_empty() {
            m.insert("touched".into(), json!(l.touched));
        }
        if !it.tokens.is_empty() {
            let applied: Map<String, Value> = it
                .tokens
                .iter()
                .map(|(k, v)| (camel(k), json!(v)))
                .collect();
            m.insert("appliedTokens".into(), Value::Object(applied));
        }
        if let Some(lay) = &it.lay {
            for (k, v) in lay.penpot() {
                m.insert(k.into(), v);
            }
        }
        if parent_lay.is_some() || it.lay.is_some() {
            let (hs, vs) = match &it.body {
                Body::Text { grow, .. } => match *grow {
                    "auto-width" => (Sizing::Hug, Sizing::Hug),
                    "auto-height" => (it.flow.w, Sizing::Hug),
                    _ => (it.flow.w, it.flow.h),
                },
                _ => (it.flow.w, it.flow.h),
            };
            m.insert("layoutItemHSizing".into(), json!(hs.penpot()));
            m.insert("layoutItemVSizing".into(), json!(vs.penpot()));
        }
        if parent_lay.is_some()
            && let Some(h) = flow::min_h(it).filter(|h| *h > 0.0)
        {
            m.insert("layoutItemMinH".into(), json!(h));
        }
        // A contained image is smaller than its slot in the layout: margins
        // make up the rest, so Penpot lays it out where kaku did, and it
        // keeps its size.
        if it.contain && parent_lay.is_some() && !it.flow.absolute {
            let (x, y, w, h) = it.contained();
            let fix = json!(Sizing::Fix.penpot());
            m.insert("layoutItemHSizing".into(), fix.clone());
            m.insert("layoutItemVSizing".into(), fix);
            m.insert("layoutItemMarginType".into(), json!("multiple"));
            m.insert(
                "layoutItemMargin".into(),
                json!({"m1": round2(y - it.y), "m2": round2(it.x + it.w - x - w),
                       "m3": round2(it.y + it.h - y - h), "m4": round2(x - it.x)}),
            );
        }
        if let Some(pl) = parent_lay {
            if it.flow.absolute {
                m.insert("layoutItemAbsolute".into(), json!(true));
            }
            if pl.mode != Mode::Grid
                && let Some(a) = it.flow.align_self
            {
                m.insert("layoutItemAlignSelf".into(), json!(a.penpot()));
            }
        }
        match &it.body {
            Body::Board { clip, children } => {
                m.insert("hideFillOnExport".into(), json!(false));
                if !clip {
                    m.insert("showContent".into(), json!(true));
                }
                let lay = it.lay.as_deref();
                let mut ids: Vec<String> = children
                    .iter()
                    .map(|c| self.emit(c, &id, &id, lay))
                    .collect();
                if let Some(lay) = lay {
                    if lay.mode == Mode::Grid {
                        let placed: Vec<(&Flow, String)> = children
                            .iter()
                            .zip(&ids)
                            .map(|(c, cid)| (&c.flow, cid.clone()))
                            .collect();
                        let cell_id = |r: usize, c: usize| make_id(&format!("{id}|cell|{r}|{c}"));
                        m.insert(
                            "layoutGridCells".into(),
                            flow::penpot_cells(lay, &placed, &cell_id),
                        );
                    }
                    // Penpot lays children out from the top layer down.
                    ids.reverse();
                }
                m.insert("shapes".into(), json!(ids));
            }
            Body::Group { children } => {
                let ids: Vec<Value> = children
                    .iter()
                    .map(|c| json!(self.emit(c, &id, frame, None)))
                    .collect();
                m.insert("shapes".into(), Value::Array(ids));
            }
            Body::Text { content, grow } => {
                m.insert("growType".into(), json!(grow));
                m.insert("content".into(), content.clone());
            }
            _ => {}
        }
        self.shapes[slot] = Value::Object(m);
        id
    }
}

pub(super) fn root_frame(page_id: &str, children: Vec<Value>) -> Value {
    let mut m = Map::new();
    m.insert("id".into(), json!(ROOT_ID));
    m.insert("name".into(), json!("Root Frame"));
    m.insert("type".into(), json!("frame"));
    geom_json(&mut m, 0.0, 0.0, 0.01, 0.01, 0.0);
    for (k, v) in [
        ("parentId", json!(ROOT_ID)),
        ("frameId", json!(ROOT_ID)),
        ("pageId", json!(page_id)),
        ("flipX", Value::Null),
        ("flipY", Value::Null),
        ("hideFillOnExport", json!(false)),
        ("proportionLock", json!(false)),
        ("proportion", json!(1)),
        ("r1", json!(0)),
        ("r2", json!(0)),
        ("r3", json!(0)),
        ("r4", json!(0)),
        ("fills", json!([{"fillColor": "#FFFFFF", "fillOpacity": 1}])),
        ("strokes", json!([])),
        ("shapes", Value::Array(children)),
    ] {
        m.insert(k.into(), v);
    }
    Value::Object(m)
}

//! Emission: items to Penpot shapes, with ids, parents and derived geometry.

use super::components::{CompMeta, component_id, component_names};
use super::item::{Body, Item, geom_json, path_key};
use super::*;

pub(super) struct Emitter<'a> {
    pub(super) page_id: String,
    pub(super) file_id: &'a str,
    pub(super) shapes: Vec<Value>,
    pub(super) origins: &'a mut HashMap<String, Origin>,
    /// "component|path" -> id of that shape in the component's main.
    pub(super) main_ids: &'a mut HashMap<String, String>,
    pub(super) components: &'a mut Vec<Value>,
    pub(super) comp_meta: &'a HashMap<String, CompMeta>,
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

impl Emitter<'_> {
    /// `parent_lay`: the layout of the board `it` is in.
    pub(super) fn emit(
        &mut self,
        it: Item,
        parent: &str,
        frame: &str,
        index: usize,
        prefix: &str,
        parent_lay: Option<&Lay>,
    ) -> String {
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
            },
        );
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
            _ => geom_json(&mut m, it.x, it.y, it.w, it.h, it.rot),
        }
        m.insert("parentId".into(), json!(parent));
        m.insert("frameId".into(), json!(frame));
        m.insert("pageId".into(), json!(self.page_id));
        m.insert("flipX".into(), Value::Null);
        m.insert("flipY".into(), Value::Null);
        m.insert("proportionLock".into(), json!(false));
        m.insert("proportion".into(), json!(1));
        m.insert("fills".into(), Value::Array(it.fills));
        m.insert("strokes".into(), Value::Array(it.strokes));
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
                .into_iter()
                .enumerate()
                .map(|(k, mut s)| {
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
            m.insert("componentId".into(), json!(component_id(self.file_id, c)));
            m.insert("componentFile".into(), json!(self.file_id));
        }
        if l.root {
            m.insert("componentRoot".into(), json!(true));
        }
        if l.main
            && let Some(c) = &l.comp
        {
            m.insert("mainInstance".into(), json!(true));
            let meta = self.comp_meta.get(c);
            let (path, name, _) = component_names(meta.map_or(c.as_str(), |m| m.name.as_str()));
            let mut rec = json!({
                "id": component_id(self.file_id, c), "name": name, "path": path,
                "mainInstanceId": id, "mainInstancePage": self.page_id,
            });
            if let Some(props) = meta.and_then(|m| m.variant.as_ref()) {
                // A variant: its set is the board it is in.
                m.insert("variantId".into(), json!(parent));
                let values: Vec<&str> = props.iter().map(|(_, v)| v.as_str()).collect();
                m.insert("variantName".into(), json!(values.join(", ")));
                rec["variantId"] = json!(parent);
                rec["variantProperties"] = props
                    .iter()
                    .map(|(k, v)| json!({"name": k, "value": v}))
                    .collect();
            }
            self.components.push(rec);
        }
        if it.variant_container {
            m.insert("isVariantContainer".into(), json!(true));
        }
        if let Some((c, p)) = &l.shape_ref {
            m.insert(
                "shapeRef".into(),
                json!(format!("@ref:{c}|{}", path_key(p))),
            );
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
        if let Some((c, p)) = &l.src {
            self.main_ids
                .insert(format!("{c}|{}", path_key(p)), id.clone());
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
        match it.body {
            Body::Board { clip, children } => {
                m.insert("hideFillOnExport".into(), json!(false));
                if !clip {
                    m.insert("showContent".into(), json!(true));
                }
                let lay = it.lay.as_deref();
                // Grid cells need each child's flow, which emitting moves.
                let flows: Vec<Flow> = children.iter().map(|c| c.flow.clone()).collect();
                let mut ids: Vec<String> = children
                    .into_iter()
                    .enumerate()
                    .map(|(i, c)| self.emit(c, &id, &id, i, &path, lay))
                    .collect();
                if let Some(lay) = lay {
                    if lay.mode == Mode::Grid {
                        let placed: Vec<(&Flow, String)> = flows
                            .iter()
                            .zip(&ids)
                            .map(|(f, cid)| (f, cid.clone()))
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
                    .into_iter()
                    .enumerate()
                    .map(|(i, c)| json!(self.emit(c, &id, frame, i, &path, None)))
                    .collect();
                m.insert("shapes".into(), Value::Array(ids));
            }
            Body::Text { content, grow } => {
                m.insert("growType".into(), json!(grow));
                m.insert("content".into(), content);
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

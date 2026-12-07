//! Items: shapes being built, before they are emitted as Penpot JSON, and
//! their geometry.

use super::*;

/// How a shape takes part in components.
#[derive(Debug, Clone, Default)]
pub(super) struct Link {
    /// Head of a main or of a copy of this component.
    pub(super) comp: Option<String>,
    /// Top-most head: not nested inside another main or copy.
    pub(super) root: bool,
    /// Head of the component's main.
    pub(super) main: bool,
    /// Inside the main of a component, at this child-index path (what
    /// copies point to).
    pub(super) src: Option<(String, Vec<usize>)>,
    /// In a copy: the counterpart in the main it was copied from.
    pub(super) shape_ref: Option<(String, Vec<usize>)>,
    /// Attribute groups a copy overrides.
    pub(super) touched: Vec<&'static str>,
}

impl Link {
    pub(super) fn touch(&mut self, group: &'static str) {
        if !self.touched.contains(&group) {
            self.touched.push(group);
        }
    }
}

pub(super) fn path_key(p: &[usize]) -> String {
    p.iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(".")
}

#[derive(Debug, Clone)]
pub(super) enum Body {
    Board { clip: bool, children: Vec<Item> },
    Group { children: Vec<Item> },
    Rect,
    Ellipse,
    Path(Vec<Seg>),
    Text { content: Value, grow: &'static str },
}

/// A shape in absolute page coordinates, before ids are assigned.
#[derive(Debug, Clone)]
pub(super) struct Item {
    /// Given by [`super::emit::Index`] once the page is built; empty until
    /// then.
    pub(super) id: String,
    pub(super) name: String,
    pub(super) line: usize,
    pub(super) body: Body,
    /// Unrotated box (rects, ellipses, texts, boards).
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) w: f64,
    pub(super) h: f64,
    pub(super) rot: f64,
    pub(super) radii: [f64; 4],
    /// Penpot order: top-most first.
    pub(super) fills: Vec<Value>,
    pub(super) strokes: Vec<Value>,
    pub(super) shadows: Vec<Value>,
    pub(super) blur: Option<f64>,
    pub(super) opacity: Option<f64>,
    pub(super) blend: Option<String>,
    pub(super) hidden: bool,
    pub(super) link: Link,
    /// Design tokens applied to this shape: Penpot attribute -> token name.
    pub(super) tokens: BTreeMap<String, String>,
    /// A board's layout (`layout=`).
    pub(super) lay: Option<Box<Lay>>,
    /// How the shape takes part in its board's layout, and how a board
    /// with a layout sizes itself.
    pub(super) flow: Flow,
    /// The board that holds a component's variants.
    pub(super) variant_container: bool,
    /// An image with `fit=contain`: drawn whole, in the middle of its box.
    pub(super) contain: bool,
    /// The `note`, `on` and `when` lines about the shape.
    pub(super) notes: Vec<Annotation>,
}

pub(super) fn rotate_point(p: P, c: P, deg: f64) -> P {
    let q = Matrix::rotate(deg).apply(Point::new(p.0 - c.0, p.1 - c.1));
    (q.x + c.0, q.y + c.1)
}

pub(super) fn flip_gradients(values: &mut [Value], horizontal: bool) {
    let (a, b) = if horizontal {
        ("startX", "endX")
    } else {
        ("startY", "endY")
    };
    for v in values {
        for key in ["fillColorGradient", "strokeColorGradient"] {
            if let Some(g) = v.get_mut(key) {
                for k in [a, b] {
                    if let Some(n) = g.get(k).and_then(|n| n.as_f64()) {
                        g[k] = json!(1.0 - n);
                    }
                }
            }
        }
    }
}

impl Item {
    pub(super) fn new(n: &Node, body: Body) -> Item {
        Item {
            id: String::new(),
            name: n.name.clone(),
            line: n.line,
            body,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            rot: 0.0,
            radii: [0.0; 4],
            fills: Vec::new(),
            strokes: Vec::new(),
            shadows: Vec::new(),
            blur: None,
            opacity: None,
            blend: None,
            hidden: false,
            link: Link::default(),
            tokens: BTreeMap::new(),
            lay: None,
            flow: Flow::default(),
            variant_container: false,
            contain: false,
            notes: Vec::new(),
        }
    }

    /// The box an image with `fit=contain` is drawn in: as large as fits
    /// in its own box with the picture's proportions, in the middle of it.
    pub(super) fn contained(&self) -> (f64, f64, f64, f64) {
        let size = self.fills.iter().find_map(|f| {
            let img = f.get("fillImage")?;
            Some((img["width"].as_f64()?, img["height"].as_f64()?))
        });
        let Some((iw, ih)) = size.filter(|(w, h)| *w > 0.0 && *h > 0.0) else {
            return (self.x, self.y, self.w, self.h);
        };
        let scale = (self.w / iw).min(self.h / ih);
        let (w, h) = (round2(iw * scale), round2(ih * scale));
        (
            round2(self.x + (self.w - w) / 2.0),
            round2(self.y + (self.h - h) / 2.0),
            w,
            h,
        )
    }

    pub(super) fn children_mut(&mut self) -> Option<&mut Vec<Item>> {
        match &mut self.body {
            Body::Board { children, .. } | Body::Group { children } => Some(children),
            _ => None,
        }
    }

    pub(super) fn translate(&mut self, dx: f64, dy: f64) {
        if let Body::Path(segs) = &mut self.body {
            *segs = pathd::map(segs, |p| (p.0 + dx, p.1 + dy));
        }
        if let Some(ch) = self.children_mut() {
            ch.iter_mut().for_each(|c| c.translate(dx, dy));
        }
        self.x += dx;
        self.y += dy;
    }

    /// Mirror across the vertical line x=axis (horizontal) or horizontal line y=axis.
    pub(super) fn reflect(&mut self, axis: f64, horizontal: bool) {
        let f = |p: P| {
            if horizontal {
                (2.0 * axis - p.0, p.1)
            } else {
                (p.0, 2.0 * axis - p.1)
            }
        };
        if let Body::Path(segs) = &mut self.body {
            *segs = pathd::map(segs, f);
        }
        if let Some(ch) = self.children_mut() {
            ch.iter_mut().for_each(|c| c.reflect(axis, horizontal));
        }
        let r = self.radii;
        if horizontal {
            self.x = 2.0 * axis - self.x - self.w;
            self.radii = [r[1], r[0], r[3], r[2]];
        } else {
            self.y = 2.0 * axis - self.y - self.h;
            self.radii = [r[3], r[2], r[1], r[0]];
        }
        self.rot = -self.rot;
        flip_gradients(&mut self.fills, horizontal);
        flip_gradients(&mut self.strokes, horizontal);
    }

    pub(super) fn rotate_about(&mut self, c: P, deg: f64) {
        match &mut self.body {
            Body::Path(segs) => *segs = pathd::map(segs, |p| rotate_point(p, c, deg)),
            Body::Group { children } => children.iter_mut().for_each(|ch| ch.rotate_about(c, deg)),
            _ => {
                let center = rotate_point((self.x + self.w / 2.0, self.y + self.h / 2.0), c, deg);
                self.x = center.0 - self.w / 2.0;
                self.y = center.1 - self.h / 2.0;
                self.rot += deg;
            }
        }
    }

    pub(super) fn box_corners(&self) -> [P; 4] {
        let c = (self.x + self.w / 2.0, self.y + self.h / 2.0);
        [
            (self.x, self.y),
            (self.x + self.w, self.y),
            (self.x + self.w, self.y + self.h),
            (self.x, self.y + self.h),
        ]
        .map(|p| rotate_point(p, c, self.rot))
    }

    pub(super) fn extent_points(&self) -> Vec<P> {
        match &self.body {
            Body::Path(segs) => pathd::sample(segs),
            Body::Group { children } => children.iter().flat_map(|c| c.extent_points()).collect(),
            _ => self.box_corners().to_vec(),
        }
    }

    /// Axis-aligned bounds (x, y, w, h).
    pub(super) fn bounds(&self) -> (f64, f64, f64, f64) {
        let pts = self.extent_points();
        if pts.is_empty() {
            return (self.x, self.y, 0.0, 0.0);
        }
        let (mut x1, mut y1, mut x2, mut y2) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (x, y) in pts {
            x1 = x1.min(x);
            y1 = y1.min(y);
            x2 = x2.max(x);
            y2 = y2.max(y);
        }
        (x1, y1, x2 - x1, y2 - y1)
    }

    pub(super) fn center(&self) -> P {
        let (x, y, w, h) = self.bounds();
        (x + w / 2.0, y + h / 2.0)
    }

    pub(super) fn rename(&mut self, name: String) {
        self.name = name;
    }

    pub(super) fn children(&self) -> &[Item] {
        match &self.body {
            Body::Board { children, .. } | Body::Group { children } => children,
            _ => &[],
        }
    }

    /// Mark every shape as part of component `comp`'s main.
    pub(super) fn mark_src(&mut self, comp: &str, path: &mut Vec<usize>) {
        self.link.src = Some((comp.to_string(), path.clone()));
        if let Some(ch) = self.children_mut() {
            for (i, c) in ch.iter_mut().enumerate() {
                path.push(i);
                c.mark_src(comp, path);
                path.pop();
            }
        }
    }

    /// Turn a copy of `comp`'s main into a copy pointing at it. Nested
    /// copies keep their component but now point into this main.
    pub(super) fn relink(&mut self, comp: &str, path: &mut Vec<usize>) {
        self.link.shape_ref = Some((comp.to_string(), path.clone()));
        self.link.src = None;
        self.link.main = false;
        self.link.root = false;
        self.link.touched.clear();
        if let Some(ch) = self.children_mut() {
            for (i, c) in ch.iter_mut().enumerate() {
                path.push(i);
                c.relink(comp, path);
                path.pop();
            }
        }
    }

    /// First shape below this one with that name (depth first).
    /// The shape a `Child` or `Child/Grandchild` override names.
    pub(super) fn find_mut(&mut self, target: &str) -> Option<&mut Item> {
        let mut path = Vec::new();
        let mut at: &Item = self;
        for part in target.split('/') {
            let p = at.find_path(part)?;
            for &i in &p {
                at = &at.children()[i];
            }
            path.extend(p);
        }
        let mut cur = self;
        for i in path {
            cur = &mut cur.children_mut()?[i];
        }
        Some(cur)
    }

    /// Child-index path to the first shape below with that name: direct
    /// children first, then deeper.
    pub(super) fn find_path(&self, name: &str) -> Option<Vec<usize>> {
        let ch = self.children();
        if let Some(i) = ch.iter().position(|c| c.name == name) {
            return Some(vec![i]);
        }
        ch.iter().enumerate().find_map(|(i, c)| {
            let mut p = c.find_path(name)?;
            p.insert(0, i);
            Some(p)
        })
    }

    pub(super) fn descendant_names(&self, out: &mut Vec<String>) {
        for c in self.children() {
            out.push(c.name.clone());
            c.descendant_names(out);
        }
    }
}

pub(super) fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub(super) fn matrix_json(m: &Matrix) -> Value {
    json!({"a": m.a, "b": m.b, "c": m.c, "d": m.d, "e": m.e, "f": m.f})
}

pub(super) fn geom_json(m: &mut Map<String, Value>, x: f64, y: f64, w: f64, h: f64, rot: f64) {
    let c = (x + w / 2.0, y + h / 2.0);
    let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|p| rotate_point(p, c, rot));
    let rot = rot.rem_euclid(360.0);
    m.insert("x".into(), json!(x));
    m.insert("y".into(), json!(y));
    m.insert("width".into(), json!(w));
    m.insert("height".into(), json!(h));
    m.insert("rotation".into(), json!(rot));
    m.insert(
        "selrect".into(),
        json!({"x": x, "y": y, "width": w, "height": h, "x1": x, "y1": y, "x2": x + w, "y2": y + h}),
    );
    m.insert(
        "points".into(),
        Value::Array(
            corners
                .iter()
                .map(|p| json!({"x": p.0, "y": p.1}))
                .collect(),
        ),
    );
    m.insert("transform".into(), matrix_json(&Matrix::rotate(rot)));
    m.insert(
        "transformInverse".into(),
        matrix_json(&Matrix::rotate(-rot)),
    );
}

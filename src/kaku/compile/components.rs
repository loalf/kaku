//! Components, their copies (`use`) and the overrides on them.

use super::item::{Body, Item};
use super::options::{CHILD_KEYS, usage};
use super::paint::recolor;
use super::*;

/// Splits `Button/Primary` into Penpot's (path, name, full name).
pub(super) fn component_names(raw: &str) -> (String, String, String) {
    let parts: Vec<&str> = raw
        .split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let name = parts.last().copied().unwrap_or(raw).to_string();
    let path = parts[..parts.len().saturating_sub(1)].join(" / ");
    (path, name, parts.join(" / "))
}

/// What the library entry of a compiled component says.
#[derive(Debug, Clone)]
pub(super) struct CompMeta {
    pub(super) name: String,
    /// A variant's property names and values.
    pub(super) variant: Option<Vec<(String, String)>>,
}

pub(super) fn component_id(file_id: &str, name: &str) -> String {
    make_id(&format!("{file_id}|component|{name}"))
}

/// Whether `key` is an option some shape takes (so `use Card padding=24`
/// means the option, not a shape named `padding`).
pub(super) fn is_shape_option(key: &str) -> bool {
    [Kind::Board, Kind::Rect, Kind::Text, Kind::Image, Kind::Path]
        .into_iter()
        .any(|k| allowed_keys(k, true).contains(&key))
}

/// The options a copy takes itself (besides its variant's properties).
pub(super) const COPY_KEYS: &[&str] = &[
    "w",
    "h",
    "name",
    "hide",
    "repeat",
    "align-self",
    "justify-self",
    "col",
    "row",
    "span",
];

/// What a copy can change, for errors about what it can't.
const COPY_CAN: &str = "a copy takes w=, h=, name=, hide= and repeat=, and overrides texts (Label=\"Go\"), text colours (Label.color=C), fills and images (Back=C)";

/// `use Card padding=24`: an option the copy itself doesn't take.
pub(super) fn copy_option_error(comp: &str, key: &str, value: &str) -> String {
    format!(
        "a copy can't set '{key}=': {COPY_CAN}; for another {key}, give '{comp}' a variant with {key}={value} and pick it on the copy"
    )
}

/// `use Bar Fill.w=20`: an option of a part that copies can't override.
pub(super) fn part_option_error(comp: &str, target: &str, attr: &str, value: &str) -> String {
    let variant =
        format!("give '{comp}' a variant with {target}.{attr}={value} and pick it on the copy");
    let fix = match attr {
        "w" | "h" => format!(
            "for another size, size the copy itself ({attr}={value}) with '{target}' set to {attr}=fill in a component with layout=, or {variant}"
        ),
        _ => format!("for another {attr}, {variant}"),
    };
    format!("a copy can't change '{target}.{attr}=': {COPY_CAN}; {fix}")
}

impl Compiler<'_> {
    /// A component whose variant lines have errors (reported once, on them).
    pub(super) fn broken_set(&self, name: &str) -> bool {
        self.comp_nodes
            .get(name)
            .is_some_and(|n| !n.variants.is_empty())
            && !self.sets.contains_key(name)
    }

    /// The key a compiled component is known by: its name, and for a
    /// variant its property values.
    pub(super) fn comp_key(&self, name: &str, variant: Option<usize>) -> String {
        match (variant, self.sets.get(name)) {
            (Some(i), Some(set)) => format!("{name}|{}", set.values[i].join("|")),
            _ => name.to_string(),
        }
    }

    /// The main of component `name` (for a component with variants, of
    /// variant `variant`, by default the first), compiled at the origin
    /// (cached).
    pub(super) fn component(
        &mut self,
        name: &str,
        variant: Option<usize>,
        line: usize,
    ) -> Option<Item> {
        if self.broken_set(name) {
            return None;
        }
        let variant = self.sets.contains_key(name).then(|| variant.unwrap_or(0));
        let key = self.comp_key(name, variant);
        if let Some(c) = self.comp_cache.get(&key) {
            return c.clone();
        }
        if self.comp_stack.iter().any(|c| c == name) {
            self.err(
                line,
                format!(
                    "component '{name}' contains a copy of itself ({} -> {name})",
                    self.comp_stack.join(" -> ")
                ),
            );
            return None;
        }
        let Some(node) = self.comp_nodes.get(name).copied() else {
            let names: Vec<&str> = self.comp_nodes.keys().map(String::as_str).collect();
            let known = if names.is_empty() {
                "no components defined".to_string()
            } else {
                format!("components: {}", known_names(names, name))
            };
            self.err(line, format!("unknown component '{name}' ({known})"));
            return None;
        };
        let mut tmp = match variant {
            Some(i) => {
                let (n, errs) = variant::apply(node, i, &self.sets[name]);
                self.errors.extend(errs);
                n
            }
            None => node.clone(),
        };
        tmp.args.retain(|a| !matches!(a, Arg::Point(..)));
        self.comp_stack.push(name.to_string());
        self.in_component += 1;
        let items = self.node(&tmp, (0.0, 0.0), (0.0, 0.0), false, None);
        self.in_component -= 1;
        self.comp_stack.pop();
        let main = items.into_iter().next().map(|mut it| {
            it.name = component_names(name).2;
            it.mark_src(&key, &mut Vec::new());
            it.link.comp = Some(key.clone());
            it.link.root = true;
            it.link.main = true;
            it
        });
        let props = variant.map(|i| {
            let set = &self.sets[name];
            set.props
                .iter()
                .cloned()
                .zip(set.values[i].iter().cloned())
                .collect()
        });
        self.comp_meta.insert(
            key.clone(),
            CompMeta {
                name: name.to_string(),
                variant: props,
            },
        );
        self.comp_cache.insert(key, main.clone());
        main
    }

    /// A top-level `component` line: its main, placed on the page. The
    /// mains of a component's variants go in a board that holds them in a
    /// row, as in Penpot.
    pub(super) fn place_component(&mut self, n: &Node) -> Vec<Item> {
        let at = n.args.iter().find_map(|a| match a {
            Arg::Point(x, y) => Some((*x, *y)),
            _ => None,
        });
        let mut it = match self.sets.get(&n.name).map(|s| s.values.len()) {
            None => match self.component(&n.name, None, n.line) {
                Some(it) => it,
                None => return vec![],
            },
            Some(count) => {
                let mains: Vec<Item> = (0..count)
                    .filter_map(|i| self.component(&n.name, Some(i), n.line))
                    .collect();
                if mains.len() != count {
                    return vec![];
                }
                let mut c = Item::new(
                    n,
                    Body::Board {
                        clip: true,
                        children: mains,
                    },
                );
                c.name = component_names(&n.name).2;
                let mut lay = Lay::new(Mode::Row);
                lay.col_gap = 20.0;
                lay.pad = [30.0; 4];
                c.lay = Some(Box::new(lay));
                (c.flow.w, c.flow.h) = (Sizing::Hug, Sizing::Hug);
                c.radii = [20.0; 4];
                c.strokes = vec![
                    json!({"strokeColor": "#bb97d8", "strokeOpacity": 1, "strokeWidth": 2,
                                        "strokeAlignment": "inner", "strokeStyle": "solid"}),
                ];
                c.variant_container = true;
                flow::refresh(&mut c, self);
                c
            }
        };
        let (x, y) = at.unwrap_or((self.next_board_x, 0.0));
        self.next_board_x = self.next_board_x.max(x + it.w + BOARD_GAP);
        it.translate(x - it.x, y - it.y);
        vec![it]
    }

    pub(super) fn use_node(&mut self, n: &Node, origin: P, parent: Option<Mode>) -> Vec<Item> {
        let line = n.line;
        let (mut point, mut absolute, mut hidden, mut bad) = (None, false, false, false);
        for a in &n.args {
            match a {
                Arg::Point(x, y) if point.is_none() => point = Some((*x, *y)),
                Arg::Word(w) if w == "absolute" => absolute = true,
                Arg::Word(w) if w == "hidden" => hidden = true,
                _ => bad = true,
            }
        }
        if bad {
            self.err(line, format!("usage: {}", usage(Kind::Use)));
            return vec![];
        }
        let in_flow = parent.is_some() && !absolute;
        let at = match (point, in_flow) {
            (Some((x, y)), false) => (origin.0 + x, origin.1 + y),
            (None, true) => origin,
            (Some(_), true) => {
                self.err(
                    line,
                    format!(
                        "this copy of '{}' is in its board's layout, which places it: remove X,Y, or add 'absolute' to place it yourself",
                        n.name
                    ),
                );
                return vec![];
            }
            (None, false) => {
                self.err(line, format!("usage: {}", usage(Kind::Use)));
                return vec![];
            }
        };
        if self.broken_set(&n.name) {
            return vec![];
        }
        // A component with variants: its properties pick one.
        let set = self.sets.get(&n.name).cloned();
        let is_prop = |k: &str| set.as_ref().is_some_and(|s| s.props.iter().any(|p| p == k));
        let variant = match &set {
            Some(s) => {
                let given: Vec<(String, String)> = n
                    .props
                    .iter()
                    .filter(|(k, _)| is_prop(k))
                    .cloned()
                    .collect();
                match s.choose(&given) {
                    Ok(i) => Some(i),
                    Err(e) => {
                        self.err(line, format!("component '{}': {e}", n.name));
                        return vec![];
                    }
                }
            }
            None => None,
        };
        let Some(mut it) = self.component(&n.name, variant, line) else {
            return vec![];
        };
        let key = self.comp_key(&n.name, variant);
        it.relink(&key, &mut Vec::new());
        it.link.comp = Some(key);
        it.link.root = self.in_component == 0;
        if hidden {
            it.hidden = true;
            it.link.touch("visibility-group");
        }
        it.translate(at.0 - it.x, at.1 - it.y);
        let mut flow = Flow {
            w: it.flow.w,
            h: it.flow.h,
            absolute,
            ..Flow::default()
        };
        if absolute && parent.is_none() {
            self.err(
                line,
                "'absolute' is for a shape in a board with layout= (shapes elsewhere are always placed with X,Y)",
            );
        }
        let mut repeat = None;
        for (k, v) in &n.props {
            match k.as_str() {
                "name" => it.name = v.clone(),
                "repeat" => repeat = Some(v.clone()),
                "w" | "h" => {
                    let has_lay = it.lay.is_some();
                    let (size, sizing) = if k == "w" {
                        (&mut it.w, &mut flow.w)
                    } else {
                        (&mut it.h, &mut flow.h)
                    };
                    match v.as_str() {
                        "fill" if in_flow => *sizing = Sizing::Fill,
                        "hug" if has_lay => *sizing = Sizing::Hug,
                        "fill" | "hug" => self.err(
                            line,
                            if v == "fill" {
                                format!("{k}=fill only works for a copy in a board with layout= (and not 'absolute')")
                            } else {
                                format!("{k}=hug needs a component with layout=")
                            },
                        ),
                        _ => {
                            let attr = if k == "w" { "width" } else { "height" };
                            match self.num_or_token(v, attr, line) {
                                Ok(Some((val, t))) if val >= 0.0 => {
                                    *size = val;
                                    *sizing = Sizing::Fix;
                                    if let Some(t) = t {
                                        it.tokens.insert(attr.into(), t);
                                    }
                                }
                                Err(e) => self.errors.push(e),
                                _ => self.err(
                                    line,
                                    format!("{k} must be a number, a token, fill or hug, not '{v}'"),
                                ),
                            }
                        }
                    }
                }
                key if CHILD_KEYS.contains(&key) => {
                    self.child_opt(&mut flow, key, v, line, parent);
                }
                key if is_prop(key) => {}
                "hide" => {
                    for target in v.split(',').map(str::trim) {
                        match it.find_mut(target) {
                            Some(c) => {
                                c.hidden = true;
                                c.link.touch("visibility-group");
                            }
                            None => self.no_child(&it, &n.name, target, line),
                        }
                    }
                }
                _ => self.override_child(&mut it, &n.name, k, v, line),
            }
        }
        // How the copy sits in its layout is its own, not its component's.
        for (changed, group) in [
            (flow.w != it.flow.w, "layout-item-h-sizing"),
            (flow.h != it.flow.h, "layout-item-v-sizing"),
            (flow.absolute, "layout-item-absolute"),
            (flow.align_self.is_some(), "layout-item-align-self"),
        ] {
            if changed {
                it.link.touch(group);
            }
        }
        it.flow = flow;
        // Overrides and hidden shapes change what layouts inside the copy
        // place; a copy in a layout is laid out with it.
        if parent.is_none() {
            flow::refresh(&mut it, self);
        }
        // The copy has its component's lines, on its head and on the shapes
        // inside; the copy's own come next.
        mark_inherited(&mut it);
        self.annotate(&mut it, n);
        let mut items = vec![it];
        if let Some(r) = repeat {
            self.repeat(&mut items, &r, line, in_flow);
        }
        items
    }

    pub(super) fn no_child(&mut self, it: &Item, comp: &str, target: &str, line: usize) {
        let mut names = Vec::new();
        it.descendant_names(&mut names);
        names.dedup();
        let props = match self.sets.get(comp) {
            Some(set) => format!("; its variants' properties: {}", set.props.join(", ")),
            None => String::new(),
        };
        self.err(
            line,
            format!(
                "component '{comp}' has no shape named '{target}' (it has: {}{props})",
                names.join(", ")
            ),
        );
    }

    pub(super) fn override_child(
        &mut self,
        it: &mut Item,
        comp: &str,
        key: &str,
        value: &str,
        line: usize,
    ) {
        let (target, attr) = key.split_once('.').unwrap_or((key, ""));
        if it.find_mut(target).is_none() {
            if attr.is_empty() && is_shape_option(target) {
                self.err(line, copy_option_error(comp, key, value));
            } else {
                self.no_child(it, comp, target, line);
            }
            return;
        }
        let c = it.find_mut(target).unwrap();
        let is_text = matches!(c.body, Body::Text { .. });
        let is_image = c.fills.iter().any(|f| f.get("fillImage").is_some());
        match attr {
            "" if is_text => self.set_text(c, value, line),
            "color" if is_text => match self.color(value, line) {
                Ok(col) => {
                    let fill = self.color_fill(&col);
                    if let Body::Text { content, .. } = &mut c.body {
                        recolor(content, &fill);
                    }
                    match self.color_token(value, line) {
                        Some(t) => c.tokens.insert("fill".into(), t),
                        None => c.tokens.remove("fill"),
                    };
                    c.link.touch("content-group");
                }
                Err(e) => self.errors.push(e),
            },
            "" if is_image => {
                let keep = c
                    .fills
                    .iter()
                    .find_map(|f| f["fillImage"]["keepAspectRatio"].as_bool());
                match self.image_fill(value, keep.unwrap_or(true), line) {
                    Ok(f) => {
                        c.fills = vec![f];
                        c.link.touch("fill-group");
                    }
                    Err(e) => self.errors.push(e),
                }
            }
            "" | "fill" if !is_text => match self.fill(value, line) {
                Ok(f) => {
                    c.fills = f.into_iter().collect();
                    match self.color_token(value, line) {
                        Some(t) => c.tokens.insert("fill".into(), t),
                        None => c.tokens.remove("fill"),
                    };
                    c.link.touch("fill-group");
                }
                Err(e) => self.errors.push(e),
            },
            "fill" => self.err(
                line,
                format!("'{target}' is a text: set its colour with {target}.color=C"),
            ),
            "color" => self.err(
                line,
                format!(
                    "'{key}=' is for a text, and '{target}' isn't one: set its fill with {target}=C"
                ),
            ),
            _ => self.err(line, part_option_error(comp, target, attr, value)),
        }
    }

    pub(super) fn set_text(&mut self, c: &mut Item, value: &str, line: usize) {
        let Body::Text { content, grow } = &mut c.body else {
            return;
        };
        // On more than one line, the text's alignment matters.
        if value.contains('\n')
            && let Some(noop) = self.align_noop.get_mut(&c.line)
        {
            *noop = None;
        }
        let para = content["children"][0]["children"][0].clone();
        let mut attrs = para.clone();
        if let Some(m) = attrs.as_object_mut() {
            for k in ["type", "key", "children"] {
                m.remove(k);
            }
        }
        let paragraphs: Vec<Value> = value
            .split('\n')
            .enumerate()
            .map(|(i, t)| {
                let mut p = para.clone();
                p["children"] = Value::Array(self.runs(t, &attrs, line));
                p["key"] = json!(format!("p{i}"));
                p
            })
            .collect();
        content["children"][0]["children"] = Value::Array(paragraphs);
        let (grow, content) = (*grow, content.clone());
        c.link.touch("content-group");
        if grow != "fixed"
            && let Some((w, h)) = self.measure_text(c.w, c.h, grow, &content)
        {
            if (w - c.w).abs() > 0.01 || (h - c.h).abs() > 0.01 {
                c.link.touch("geometry-group");
            }
            (c.w, c.h) = (w, h);
        }
    }
}

/// Mark the lines on a copy and the shapes inside it as its component's.
fn mark_inherited(it: &mut Item) {
    for a in &mut it.notes {
        a.inherited = true;
    }
    if let Some(children) = it.children_mut() {
        children.iter_mut().for_each(mark_inherited);
    }
}

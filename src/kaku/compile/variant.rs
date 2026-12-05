//! Component variants: the `variant` lines under a component.
//!
//! A variant is the component's own definition with the changes its line
//! makes: options of the component, and edits to the shapes in it. Both are
//! applied to the source tree, so a variant compiles like any component.

use super::components::{COPY_KEYS, is_shape_option};
use super::{Arg, Diag, Kind, Node, allowed_keys, component_names, flag_names};
use crate::kaku::parse::VariantDef;

/// A component's variants: its property names, in the order of the first
/// variant line, and every variant's values for them.
#[derive(Debug, Clone)]
pub struct Set {
    pub props: Vec<String>,
    pub values: Vec<Vec<String>>,
}

impl Set {
    /// `View=Grid, Size=L`.
    pub fn label(&self, i: usize) -> String {
        self.props
            .iter()
            .zip(&self.values[i])
            .map(|(p, v)| format!("{p}={v}"))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The variant a copy asks for: the first variant's values, with the
    /// properties it gives.
    pub fn choose(&self, given: &[(String, String)]) -> Result<usize, String> {
        let mut want = self.values[0].clone();
        for (k, v) in given {
            let j = self.props.iter().position(|p| p == k).expect("a property");
            want[j] = v.clone();
        }
        self.values.iter().position(|v| *v == want).ok_or_else(|| {
            let asked: Vec<String> = self
                .props
                .iter()
                .zip(&want)
                .map(|(p, v)| format!("{p}={v}"))
                .collect();
            let have: Vec<String> = (0..self.values.len()).map(|i| self.label(i)).collect();
            format!(
                "no variant has {} (variants: {})",
                asked.join(", "),
                have.join("; ")
            )
        })
    }
}

/// The layer name a shape gets, as override targets see it.
pub fn layer_name(n: &Node) -> String {
    if n.kind == Kind::Use {
        if let Some((_, v)) = n.props.iter().rev().find(|(k, _)| k == "name") {
            return v.clone();
        }
        return component_names(&n.name).2;
    }
    n.name.clone()
}

/// Child-index paths to the shapes below `n` with that name: its children
/// with that name, or else those deeper down (in every branch). A variant
/// changes them all, so one line turns every `Card` into a row.
fn find(n: &Node, name: &str) -> Vec<Vec<usize>> {
    let direct: Vec<Vec<usize>> = n
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| layer_name(c) == name)
        .map(|(i, _)| vec![i])
        .collect();
    if !direct.is_empty() {
        return direct;
    }
    n.children
        .iter()
        .enumerate()
        .flat_map(|(i, c)| {
            find(c, name).into_iter().map(move |mut p| {
                p.insert(0, i);
                p
            })
        })
        .collect()
}

fn at<'a>(n: &'a mut Node, path: &[usize]) -> &'a mut Node {
    path.iter().fold(n, |n, &i| &mut n.children[i])
}

fn names(n: &Node, out: &mut Vec<String>) {
    for c in &n.children {
        out.push(layer_name(c));
        names(c, out);
    }
}

/// Options a variant line may set on the component itself.
fn is_option(k: &str) -> bool {
    k == "hide" || k == "show" || allowed_keys(Kind::Component, false).contains(&k)
}

/// The property values of a variant line, in the order written: keys that
/// are neither options nor shapes of the component.
fn properties<'a>(comp: &Node, v: &'a VariantDef) -> Vec<(&'a str, &'a str)> {
    v.props
        .iter()
        .filter(|(k, _)| !k.contains(['.', '/']) && !is_option(k) && find(comp, k).is_empty())
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect()
}

/// The component's variants, checked: every variant gives the same
/// properties, and no two the same values.
pub fn set(comp: &Node) -> Result<Option<Set>, Vec<Diag>> {
    if comp.variants.is_empty() {
        return Ok(None);
    }
    let mut errs = Vec::new();
    let mut props: Vec<String> = Vec::new();
    let mut values = Vec::new();
    for (i, v) in comp.variants.iter().enumerate() {
        let given = properties(comp, v);
        if given.is_empty() {
            errs.push(Diag::error(
                v.line,
                "a variant needs a property value first, e.g. 'variant View=Grid' (property names can't be options or names of shapes in the component)",
            ));
            continue;
        }
        if i == 0 || props.is_empty() {
            props = given.iter().map(|(k, _)| k.to_string()).collect();
        }
        let mut row = Vec::new();
        for p in &props {
            match given.iter().find(|(k, _)| k == p) {
                Some((_, val)) => row.push(val.to_string()),
                None => errs.push(Diag::error(
                    v.line,
                    format!("this variant gives no value for property '{p}', which the first variant has"),
                )),
            }
        }
        for (k, val) in &given {
            if !props.iter().any(|p| p == k) {
                let mut known = Vec::new();
                names(comp, &mut known);
                errs.push(Diag::error(
                    v.line,
                    format!(
                        "'{k}={val}' is neither an option, a shape of '{}' (it has: {}) nor a property of the first variant ({})",
                        comp.name,
                        known.join(", "),
                        props.join(", ")
                    ),
                ));
            }
            if val.contains(',') || val.is_empty() {
                errs.push(Diag::error(
                    v.line,
                    format!("property value '{val}' must not be empty or contain ','"),
                ));
            }
        }
        if row.len() == props.len() {
            if let Some(j) = values.iter().position(|r| *r == row) {
                errs.push(Diag::error(
                    v.line,
                    format!(
                        "two variants have the same values ({}): variant {} is the same",
                        props
                            .iter()
                            .zip(&row)
                            .map(|(p, v)| format!("{p}={v}"))
                            .collect::<Vec<_>>()
                            .join(", "),
                        j + 1
                    ),
                ));
            }
            values.push(row);
        }
    }
    if errs.is_empty() {
        Ok(Some(Set { props, values }))
    } else {
        Err(errs)
    }
}

/// Replace option `k` of `n` (all its occurrences). A fill, or a text's
/// colour, also replaces the colours written as bare words.
fn set_opt(n: &mut Node, k: &str, v: &str) {
    let colour_keys: &[&str] = if n.kind == Kind::Text {
        &["color", "fill"]
    } else {
        &["fill"]
    };
    if colour_keys.contains(&k) {
        let flags = flag_names(n.kind);
        n.args
            .retain(|a| !matches!(a, Arg::Word(w) if !flags.contains(&w.as_str())));
        n.props
            .retain(|(key, _)| !colour_keys.contains(&key.as_str()));
    } else {
        n.props.retain(|(key, _)| key != k);
    }
    n.props.push((k.to_string(), v.to_string()));
    if k == "layout" {
        prune(n);
    }
}

/// Drop the options that don't go with the board's (new) layout, on it and
/// its shapes: a grid's columns in a row, a shape's cell outside a grid.
fn prune(n: &mut Node) {
    let mode = n
        .props
        .iter()
        .rev()
        .find(|(k, _)| k == "layout")
        .map(|(_, v)| v.clone());
    let grid = mode.as_deref() == Some("grid");
    let drop: &[&str] = if grid {
        &["justify-content"]
    } else {
        &["cols", "rows", "justify-items"]
    };
    n.props.retain(|(k, _)| !drop.contains(&k.as_str()));
    if grid || mode.as_deref() == Some("column") {
        n.args.retain(|a| !matches!(a, Arg::Word(w) if w == "wrap"));
    }
    if !grid {
        for c in &mut n.children {
            c.props
                .retain(|(k, _)| !["col", "row", "span", "justify-self"].contains(&k.as_str()));
        }
    }
}

/// Variant `i` of `comp`: the component with the changes of its line.
pub fn apply(comp: &Node, i: usize, set: &Set) -> (Node, Vec<Diag>) {
    let v = &comp.variants[i];
    let mut node = comp.clone();
    node.variants.clear();
    let mut errs = Vec::new();
    let line = v.line;
    let mut coloured = false;
    for a in &v.args {
        match a {
            Arg::Word(w) if flag_names(Kind::Component).contains(&w.as_str()) => {
                node.args.push(a.clone());
            }
            Arg::Word(w) => {
                if !coloured {
                    set_opt(&mut node, "fill", w);
                    coloured = true;
                } else {
                    node.props.push(("fill".into(), w.clone()));
                }
            }
            _ => errs.push(Diag::error(
                line,
                "a variant line takes no position or size: use w= and h= to change the size",
            )),
        }
    }
    for (k, val) in &v.props {
        if set.props.contains(k) {
            continue;
        }
        if k == "hide" {
            for target in val.split(',').map(str::trim) {
                match target_paths(&node, target) {
                    Ok(edits) => {
                        for edit in edits {
                            match edit {
                                Edit::Shape(p) => {
                                    at(&mut node, &p).args.push(Arg::Word("hidden".into()))
                                }
                                Edit::InCopy(p, rest) => add_hide(at(&mut node, &p), &rest),
                            }
                        }
                    }
                    Err(e) => errs.push(Diag::error(line, e)),
                }
            }
        } else if k == "show" {
            for target in val.split(',').map(str::trim) {
                match target_paths(&node, target) {
                    Ok(edits) => {
                        for edit in edits {
                            if let Err(e) = show(&mut node, edit, target) {
                                errs.push(Diag::error(line, e));
                            }
                        }
                    }
                    Err(e) => errs.push(Diag::error(line, e)),
                }
            }
        } else if is_option(k) {
            set_opt(&mut node, k, val);
        } else if let Err(e) = child_edit(&mut node, k, val) {
            errs.push(Diag::error(line, e));
        }
    }
    (node, errs)
}

/// `show=Target`: a shape written `hidden` in the component, or hidden by
/// `hide=` on a copy in it, is visible in this variant.
fn show(node: &mut Node, edit: Edit, target: &str) -> Result<(), String> {
    let comp = node.name.clone();
    match edit {
        Edit::Shape(p) => {
            let n = at(node, &p);
            let before = n.args.len();
            n.args
                .retain(|a| !matches!(a, Arg::Word(w) if w == "hidden"));
            if n.args.len() == before {
                return Err(format!(
                    "show={target}: '{target}' isn't hidden in '{comp}'; write it with 'hidden' and show it in the variants that have it"
                ));
            }
        }
        Edit::InCopy(p, rest) => {
            let copy = at(node, &p);
            let mut found = false;
            if let Some(i) = copy.props.iter().position(|(k, _)| k == "hide") {
                let kept: Vec<&str> = copy.props[i]
                    .1
                    .split(',')
                    .map(str::trim)
                    .filter(|t| {
                        let hit = *t == rest;
                        found |= hit;
                        !hit
                    })
                    .collect();
                if kept.is_empty() {
                    copy.props.remove(i);
                } else {
                    copy.props[i].1 = kept.join(",");
                }
            }
            if !found {
                return Err(format!(
                    "show={target}: '{rest}' isn't hidden by hide= on the copy '{}' in '{comp}' (show= can't show a shape hidden in the copied component itself)",
                    layer_name(copy)
                ));
            }
        }
    }
    Ok(())
}

fn add_hide(copy: &mut Node, target: &str) {
    match copy.props.iter_mut().find(|(k, _)| k == "hide") {
        Some((_, v)) => {
            v.push(',');
            v.push_str(target);
        }
        None => copy.props.push(("hide".into(), target.to_string())),
    }
}

enum Edit {
    /// A shape of the component's source.
    Shape(Vec<usize>),
    /// A shape inside a copy: the copy, and the rest of the path.
    InCopy(Vec<usize>, String),
}

impl Edit {
    fn path(&self) -> &[usize] {
        match self {
            Edit::Shape(p) | Edit::InCopy(p, _) => p,
        }
    }
}

/// Where a target path (`A/B`) leads in the source: every shape it names.
fn target_paths(node: &Node, target: &str) -> Result<Vec<Edit>, String> {
    let parts: Vec<&str> = target.split('/').collect();
    let mut out = Vec::new();
    // Paths reached so far, with the index of the next part to follow.
    let mut todo: Vec<(Vec<usize>, usize)> = vec![(Vec::new(), 0)];
    while let Some((path, i)) = todo.pop() {
        let cur = path.iter().fold(node, |n, &j| &n.children[j]);
        if i == parts.len() {
            out.push(Edit::Shape(path));
            continue;
        }
        if i > 0 && cur.kind == Kind::Use {
            out.push(Edit::InCopy(path, parts[i..].join("/")));
            continue;
        }
        for p in find(cur, parts[i]) {
            let mut next = path.clone();
            next.extend(p);
            todo.push((next, i + 1));
        }
    }
    if out.is_empty() {
        let mut known = Vec::new();
        names(node, &mut known);
        let missing = parts
            .iter()
            .find(|p| !known.iter().any(|k| k == *p))
            .unwrap_or(&parts[0]);
        known.sort();
        known.dedup();
        return Err(format!(
            "component '{}' has no shape named '{missing}' (it has: {})",
            node.name,
            known.join(", ")
        ));
    }
    out.sort_by(|a, b| a.path().cmp(b.path()));
    Ok(out)
}

/// `Target=value` or `Target.option=value` on a variant line: a change to
/// every shape the target names.
fn child_edit(node: &mut Node, key: &str, val: &str) -> Result<(), String> {
    let (target, attr) = key.split_once('.').unwrap_or((key, ""));
    for edit in target_paths(node, target)? {
        one_edit(node, edit, target, attr, val)?;
    }
    Ok(())
}

fn one_edit(
    node: &mut Node,
    edit: Edit,
    target: &str,
    attr: &str,
    val: &str,
) -> Result<(), String> {
    let path = match edit {
        Edit::InCopy(p, rest) => {
            // The copy's own override: `Rest[.attr]=value`.
            let k = if attr.is_empty() {
                rest
            } else {
                format!("{rest}.{attr}")
            };
            let copy = at(node, &p);
            copy.props.retain(|(key, _)| *key != k);
            copy.props.push((k, val.to_string()));
            return Ok(());
        }
        Edit::Shape(p) => p,
    };
    let n = at(node, &path);
    match (n.kind, attr) {
        (Kind::Use, "") => Err(format!(
            "'{target}' is a copy: change a shape in it ({target}/Shape=...) or one of its options or properties ({target}.w=fill, {target}.Size=L)"
        )),
        (Kind::Use, _) if is_shape_option(attr) && !COPY_KEYS.contains(&attr) => {
            let of = if n.name == target {
                String::new()
            } else {
                format!(" of '{}'", n.name)
            };
            Err(format!(
                "'{target}' is a copy{of}, and a copy can't set '{attr}=' (only w=, h=, hide=, its properties and overrides): give component '{}' a variant with {attr}={val}, and pick it here with {target}.PROPERTY=VALUE",
                n.name
            ))
        }
        (Kind::Use, _) => {
            n.props.retain(|(k, _)| k != attr);
            n.props.push((attr.to_string(), val.to_string()));
            Ok(())
        }
        (Kind::Text | Kind::Image, "") => {
            for a in &mut n.args {
                if let Arg::Str(s) = a {
                    *s = val.to_string();
                }
            }
            Ok(())
        }
        (Kind::Group, "") => Err(format!(
            "group '{target}' has no fill: change the shapes in it"
        )),
        (_, "") => {
            set_opt(n, "fill", val);
            Ok(())
        }
        (kind, attr) => {
            if !allowed_keys(kind, true).contains(&attr) {
                return Err(format!(
                    "{} '{target}' doesn't take '{attr}=' (options: {})",
                    kind.keyword(),
                    allowed_keys(kind, true).join(" ")
                ));
            }
            set_opt(n, attr, val);
            Ok(())
        }
    }
}

//! Design tokens as Figma variables and text styles.
//!
//! Penpot keeps tokens in sets that themes switch on and off. Figma has
//! variable collections with modes. A set that every theme of a group uses
//! (or that is used without themes) becomes a collection of its own with one
//! mode; the sets that differ between the themes of a group become one
//! collection named after the group, with a mode per theme. A token whose
//! value is just `{another}` becomes an alias of that token's variable, so
//! the chain from roles to primitives stays. Typography tokens become text
//! styles.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde_json::{Value, json};

use crate::kaku::tokens::{self, Class, Resolved, TType, TValue, ThemeDef, TokenSet};

use super::{r, rgba};

/// What the tokens became, and which tokens layers can be linked to.
pub struct Library {
    /// `{ collections: [...], textStyles: [...] }`.
    pub json: Value,
    pub variables: HashSet<String>,
    pub styles: HashSet<String>,
}

/// Where a token's variable lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Home {
    /// The collection of this set.
    Set(usize),
    /// The collection of this theme group.
    Group(usize),
}

pub fn convert(root: &Value, warnings: &mut Vec<String>) -> Option<Library> {
    let (sets, themes, skipped) = tokens::from_json(root);
    if !skipped.is_empty() {
        warnings.push(format!(
            "tokens of types Figma has no variables for were left out: {}",
            skipped.join(", ")
        ));
    }
    if sets.iter().all(|s| s.tokens.is_empty()) {
        return None;
    }

    // Theme groups, in the order their first theme appears.
    let mut groups: Vec<(String, Vec<&ThemeDef>)> = Vec::new();
    for t in &themes {
        match groups.iter_mut().find(|(g, _)| *g == t.group) {
            Some((_, list)) => list.push(t),
            None => groups.push((t.group.clone(), vec![t])),
        }
    }
    // A set some but not all themes of a group use varies with that group.
    let group_of: Vec<Option<usize>> = sets
        .iter()
        .map(|s| {
            groups.iter().position(|(_, ts)| {
                let n = ts.iter().filter(|t| t.sets.contains(&s.name)).count();
                n > 0 && n < ts.len()
            })
        })
        .collect();
    let used: Vec<bool> = sets
        .iter()
        .map(|s| themes.is_empty() || themes.iter().any(|t| t.sets.contains(&s.name)))
        .collect();
    for (s, u) in sets.iter().zip(&used) {
        if !u {
            warnings.push(format!(
                "token set '{}' is used by no theme; its tokens were left out",
                s.name
            ));
        }
    }

    let (active, _) = tokens::resolve(&sets, &themes, &[]);
    let per_theme: Vec<Vec<HashMap<String, (TType, Resolved)>>> = groups
        .iter()
        .map(|(_, ts)| {
            ts.iter()
                .map(|t| tokens::resolve(&sets, &themes, &[t.path()]).0.map)
                .collect()
        })
        .collect();

    // Each token's variable goes in the collection of the last set that
    // defines it, unless a theme group changes it.
    let mut home: HashMap<&str, Home> = HashMap::new();
    let mut types: HashMap<&str, TType> = HashMap::new();
    let mut order: Vec<&str> = Vec::new();
    for (si, s) in sets.iter().enumerate() {
        if !used[si] {
            continue;
        }
        for t in &s.tokens {
            if t.ty.class == Class::Typography {
                continue;
            }
            if !home.contains_key(t.name.as_str()) {
                order.push(&t.name);
            }
            types.insert(&t.name, t.ty);
            match group_of[si] {
                Some(g) => {
                    home.insert(&t.name, Home::Group(g));
                }
                None if !matches!(home.get(t.name.as_str()), Some(Home::Group(_))) => {
                    home.insert(&t.name, Home::Set(si));
                }
                None => {}
            }
        }
    }

    let ctx = Ctx {
        home: &home,
        types: &types,
    };
    let mut collections = Vec::new();
    for (si, s) in sets.iter().enumerate() {
        let vars: Vec<Value> = order
            .iter()
            .filter(|n| home[**n] == Home::Set(si))
            .filter_map(|n| {
                let raw = raw_in(&sets, &[si], n);
                let Some((_, v)) = active.map.get(*n) else {
                    warnings.push(format!("token '{n}' could not be resolved; left out"));
                    return None;
                };
                ctx.variable(n, &[(raw, v)])
            })
            .collect();
        if !vars.is_empty() {
            collections.push(json!({ "name": s.name, "modes": ["Value"], "variables": vars }));
        }
    }
    for (g, (group, ts)) in groups.iter().enumerate() {
        let vars: Vec<Value> = order
            .iter()
            .filter(|n| home[**n] == Home::Group(g))
            .filter_map(|n| {
                let values: Vec<(Option<&TValue>, &Resolved)> = ts
                    .iter()
                    .zip(&per_theme[g])
                    .filter_map(|(t, map)| {
                        let enabled: Vec<usize> = sets
                            .iter()
                            .enumerate()
                            .filter(|(_, s)| t.sets.contains(&s.name))
                            .map(|(i, _)| i)
                            .collect();
                        Some((raw_in(&sets, &enabled, n), &map.get(*n)?.1))
                    })
                    .collect();
                if values.len() < ts.len() {
                    warnings.push(format!(
                        "token '{n}' is missing from some themes of {}; left out",
                        group_name(group)
                    ));
                    return None;
                }
                ctx.variable(n, &values)
            })
            .collect();
        if !vars.is_empty() {
            let modes: Vec<&str> = ts.iter().map(|t| t.name.as_str()).collect();
            let current = ts
                .iter()
                .find(|t| active.active_themes.contains(&t.path()))
                .map(|t| t.name.as_str());
            collections.push(json!({
                "name": group_name(group),
                "modes": modes,
                "active": current,
                "variables": vars,
            }));
        }
    }

    // Typography tokens, with the values of the active themes.
    let mut styles = Vec::new();
    let mut style_names = HashSet::new();
    let mut seen = BTreeSet::new();
    for (si, s) in sets.iter().enumerate() {
        for t in &s.tokens {
            if !used[si] || t.ty.class != Class::Typography || !seen.insert(t.name.clone()) {
                continue;
            }
            let Some((_, Resolved::Typo(typo))) = active.map.get(&t.name) else {
                continue;
            };
            if active.varies.contains(&t.name) {
                warnings.push(format!(
                    "typography '{}' changes with the theme; its text style has the active theme's values",
                    t.name
                ));
            }
            let mut bindings = serde_json::Map::new();
            for (part, field) in [
                ("font-size", "fontSize"),
                ("font-family", "fontFamily"),
                ("font-weight", "fontWeight"),
                ("letter-spacing", "letterSpacing"),
            ] {
                if let Some(target) = typo.refs.get(part)
                    && home.contains_key(target.as_str())
                {
                    bindings.insert(field.into(), json!(target));
                }
            }
            styles.push(json!({
                "name": t.name.replace('.', "/"),
                "token": t.name,
                "fontFamily": typo.font.clone().unwrap_or_else(|| "Source Sans Pro".into()),
                "fontWeight": typo.weight.as_deref().and_then(|w| w.parse::<f64>().ok()).unwrap_or(400.0),
                "italic": false,
                "fontSize": r(typo.size.unwrap_or(14.0)),
                "lineHeight": r(typo.lh.unwrap_or(1.2)),
                "letterSpacing": r(typo.ls.unwrap_or(0.0)),
                "textCase": super::text_case(typo.case.as_deref()),
                "textDecoration": match typo.decoration.as_deref() {
                    Some("underline") => "UNDERLINE",
                    Some("strike-through") => "STRIKETHROUGH",
                    _ => "NONE",
                },
                "bindings": bindings,
            }));
            style_names.insert(t.name.clone());
        }
    }

    Some(Library {
        json: json!({ "collections": collections, "textStyles": styles }),
        variables: home.keys().map(|k| k.to_string()).collect(),
        styles: style_names,
    })
}

fn group_name(group: &str) -> &str {
    if group.is_empty() { "Theme" } else { group }
}

/// The definition of `name` that wins among the sets `among`: the last.
fn raw_in<'a>(sets: &'a [TokenSet], among: &[usize], name: &str) -> Option<&'a TValue> {
    among
        .iter()
        .rev()
        .find_map(|i| sets[*i].tokens.iter().find(|t| t.name == name))
        .map(|t| &t.value)
}

struct Ctx<'a> {
    home: &'a HashMap<&'a str, Home>,
    types: &'a HashMap<&'a str, TType>,
}

impl Ctx<'_> {
    /// A variable for token `name`, with one (definition, value) per mode.
    fn variable(&self, name: &str, modes: &[(Option<&TValue>, &Resolved)]) -> Option<Value> {
        let ty = *self.types.get(name)?;
        let kind = var_type(ty.class)?;
        let values: Option<Vec<Value>> = modes
            .iter()
            .map(|(raw, v)| self.alias(ty, *raw).or_else(|| literal(ty, v)))
            .collect();
        let mut var = json!({
            "name": name.replace('.', "/"),
            "token": name,
            "type": kind,
            "values": values?,
        });
        if let Some(scopes) = scopes(ty) {
            var["scopes"] = json!(scopes);
        }
        Some(var)
    }

    /// `{ alias }` when the definition is just a reference to a token whose
    /// variable holds the same kind of value.
    fn alias(&self, ty: TType, raw: Option<&TValue>) -> Option<Value> {
        let TValue::Str(s) = raw? else { return None };
        let target = tokens::reference(s.trim())?;
        self.home.get(target)?;
        let tt = self.types.get(target)?;
        let same = var_type(tt.class) == var_type(ty.class)
            && (tt.dtcg == "opacity") == (ty.dtcg == "opacity");
        same.then(|| json!({ "alias": target }))
    }
}

fn var_type(class: Class) -> Option<&'static str> {
    Some(match class {
        Class::Color => "COLOR",
        Class::Number | Class::FontWeight => "FLOAT",
        Class::FontFamily | Class::TextCase | Class::TextDecoration => "STRING",
        Class::Typography => return None,
    })
}

fn literal(ty: TType, v: &Resolved) -> Option<Value> {
    Some(match v {
        Resolved::Color(hex, alpha) => {
            let (mut c, a) = rgba(hex)?;
            c["a"] = json!(r(a * alpha));
            c
        }
        // Figma's opacity variables are percentages.
        Resolved::Num(n) if ty.dtcg == "opacity" => json!(r(n * 100.0)),
        Resolved::Num(n) => json!(r(*n)),
        Resolved::Text(s) if ty.class == Class::FontWeight => json!(s.parse::<f64>().ok()?),
        Resolved::Text(s) => json!(s),
        Resolved::Typo(_) => return None,
    })
}

/// Where Figma offers the variable, by token type.
fn scopes(ty: TType) -> Option<&'static [&'static str]> {
    Some(match ty.dtcg {
        "borderRadius" => &["CORNER_RADIUS"],
        "borderWidth" => &["STROKE_FLOAT"],
        "opacity" => &["OPACITY"],
        "spacing" => &["GAP"],
        "sizing" => &["WIDTH_HEIGHT"],
        "fontSizes" => &["FONT_SIZE"],
        "fontFamilies" => &["FONT_FAMILY"],
        "fontWeights" => &["FONT_WEIGHT"],
        "letterSpacing" => &["LETTER_SPACING"],
        _ => return None,
    })
}

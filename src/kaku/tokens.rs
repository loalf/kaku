//! Design tokens: sets, themes, resolving references and maths, and the
//! `tokens.json` Penpot stores them in (the W3C design-tokens layout Penpot
//! exports: one key per set, `$themes`, `$metadata`).

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Map, Value, json};

use crate::diag::Diag;

/// What kind of value a token type holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Color,
    Number,
    FontFamily,
    FontWeight,
    TextCase,
    TextDecoration,
    Typography,
}

/// A token type: the .kaku keyword(s), Penpot's internal name and its
/// `$type` in tokens.json.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TType {
    pub keyword: &'static str,
    pub dtcg: &'static str,
    pub class: Class,
}

pub const TYPES: &[(&[&str], TType)] = &[
    (
        &["color"],
        TType {
            keyword: "color",
            dtcg: "color",
            class: Class::Color,
        },
    ),
    (
        &["border-radius", "radius"],
        TType {
            keyword: "border-radius",
            dtcg: "borderRadius",
            class: Class::Number,
        },
    ),
    (
        &["dimension", "dimensions"],
        TType {
            keyword: "dimension",
            dtcg: "dimension",
            class: Class::Number,
        },
    ),
    (
        &["sizing"],
        TType {
            keyword: "sizing",
            dtcg: "sizing",
            class: Class::Number,
        },
    ),
    (
        &["spacing"],
        TType {
            keyword: "spacing",
            dtcg: "spacing",
            class: Class::Number,
        },
    ),
    (
        &["stroke-width", "border-width"],
        TType {
            keyword: "stroke-width",
            dtcg: "borderWidth",
            class: Class::Number,
        },
    ),
    (
        &["opacity"],
        TType {
            keyword: "opacity",
            dtcg: "opacity",
            class: Class::Number,
        },
    ),
    (
        &["rotation"],
        TType {
            keyword: "rotation",
            dtcg: "rotation",
            class: Class::Number,
        },
    ),
    (
        &["number"],
        TType {
            keyword: "number",
            dtcg: "number",
            class: Class::Number,
        },
    ),
    (
        &["font-size"],
        TType {
            keyword: "font-size",
            dtcg: "fontSizes",
            class: Class::Number,
        },
    ),
    (
        &["letter-spacing"],
        TType {
            keyword: "letter-spacing",
            dtcg: "letterSpacing",
            class: Class::Number,
        },
    ),
    (
        &["font-family"],
        TType {
            keyword: "font-family",
            dtcg: "fontFamilies",
            class: Class::FontFamily,
        },
    ),
    (
        &["font-weight"],
        TType {
            keyword: "font-weight",
            dtcg: "fontWeights",
            class: Class::FontWeight,
        },
    ),
    (
        &["text-case"],
        TType {
            keyword: "text-case",
            dtcg: "textCase",
            class: Class::TextCase,
        },
    ),
    (
        &["text-decoration"],
        TType {
            keyword: "text-decoration",
            dtcg: "textDecoration",
            class: Class::TextDecoration,
        },
    ),
    (
        &["typography"],
        TType {
            keyword: "typography",
            dtcg: "typography",
            class: Class::Typography,
        },
    ),
];

pub fn type_for(keyword: &str) -> Option<TType> {
    TYPES
        .iter()
        .find(|(names, _)| names.contains(&keyword))
        .map(|(_, t)| *t)
}

pub fn type_keywords() -> String {
    TYPES
        .iter()
        .map(|(n, _)| n[0])
        .collect::<Vec<_>>()
        .join(", ")
}

/// Parts of a typography token: (.kaku key, its token type, tokens.json key).
pub const TYPO_PARTS: &[(&str, &str, &str)] = &[
    ("font", "font-family", "fontFamilies"),
    ("size", "font-size", "fontSizes"),
    ("weight", "font-weight", "fontWeights"),
    ("lh", "number", "lineHeights"),
    ("ls", "letter-spacing", "letterSpacing"),
    ("case", "text-case", "textCase"),
    ("decoration", "text-decoration", "textDecoration"),
];

#[derive(Debug, Clone)]
pub enum TValue {
    Str(String),
    /// Typography parts, keyed by .kaku key (`font`, `size`...).
    Typo(Vec<(String, String)>),
}

#[derive(Debug, Clone)]
pub struct TokenDef {
    pub name: String,
    pub ty: TType,
    pub value: TValue,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct TokenSet {
    pub name: String,
    pub line: usize,
    pub tokens: Vec<TokenDef>,
}

#[derive(Debug, Clone)]
pub struct ThemeDef {
    pub group: String,
    pub name: String,
    pub sets: Vec<String>,
    pub active: bool,
    pub line: usize,
}

impl ThemeDef {
    /// `Group/Name`, or just `Name`.
    pub fn path(&self) -> String {
        if self.group.is_empty() {
            self.name.clone()
        } else {
            format!("{}/{}", self.group, self.name)
        }
    }
}

/// The theme names as `--theme` takes them (`Group/Name`), each once, and
/// the one applied when none is chosen: the first marked `active`, else the
/// first.
pub fn theme_names(themes: &[ThemeDef]) -> (Vec<String>, Option<String>) {
    let mut names: Vec<String> = Vec::new();
    for t in themes {
        let path = t.path();
        if !names.contains(&path) {
            names.push(path);
        }
    }
    let active = themes
        .iter()
        .find(|t| t.active)
        .or(themes.first())
        .map(|t| t.path());
    (names, active)
}

/// Penpot's token name rule: dot-separated parts of letters, digits, `_`,
/// `-` and `$` (not leading).
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.split('.').all(|p| {
            !p.is_empty()
                && !p.starts_with('$')
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '$'))
        })
}

/// `{name}` as a whole value -> `name`.
pub fn reference(spec: &str) -> Option<&str> {
    let inner = spec.strip_prefix('{')?.strip_suffix('}')?;
    (!inner.contains(['{', '}'])).then_some(inner)
}

// ---------------------------------------------------------------- values

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Typo {
    pub font: Option<String>,
    pub size: Option<f64>,
    pub weight: Option<String>,
    pub lh: Option<f64>,
    pub ls: Option<f64>,
    pub case: Option<String>,
    pub decoration: Option<String>,
    /// Parts given as a `{reference}`: Penpot attribute -> token name.
    pub refs: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Resolved {
    /// `#RRGGBB` and alpha.
    Color(String, f64),
    Num(f64),
    /// Font family, weight (`"700"`), text case or decoration.
    Text(String),
    Typo(Typo),
}

/// The tokens of the active sets, resolved.
#[derive(Debug, Default)]
pub struct Tokens {
    pub map: HashMap<String, (TType, Resolved)>,
    /// Set names in order, and the sets and themes that are active.
    pub active_sets: Vec<String>,
    pub active_themes: Vec<String>,
    /// Tokens whose value is different (or missing) in another theme.
    pub varies: HashSet<String>,
}

impl Tokens {
    pub fn get(&self, name: &str) -> Option<&(TType, Resolved)> {
        self.map.get(name)
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Colour tokens with exactly this value (for "use the token" hints).
    pub fn colors_matching(&self, hex: &str, alpha: f64) -> Vec<&str> {
        let mut names: Vec<&str> = self
            .map
            .iter()
            .filter(|(_, (_, v))| {
                matches!(v, Resolved::Color(h, a) if h.eq_ignore_ascii_case(hex) && (a - alpha).abs() < 0.002)
            })
            // A literal that matches only in this theme is not a token use:
            // linking it would change it in the other themes.
            .filter(|(k, _)| !self.varies.contains(k.as_str()))
            .map(|(k, _)| k.as_str())
            .collect();
        names.sort();
        names
    }
}

fn hex_color(s: &str) -> Option<(String, f64)> {
    let h = s.strip_prefix('#')?;
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let full: String = match h.len() {
        3 | 4 => h.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => h.to_string(),
        _ => return None,
    };
    let alpha = if full.len() == 8 {
        u8::from_str_radix(&full[6..8], 16).ok()? as f64 / 255.0
    } else {
        1.0
    };
    Some((format!("#{}", full[..6].to_ascii_uppercase()), alpha))
}

pub fn weight_name(s: &str) -> Option<String> {
    let w = match s.trim().to_ascii_lowercase().as_str() {
        "thin" => 100,
        "extralight" | "extra-light" => 200,
        "light" => 300,
        "regular" | "normal" => 400,
        "medium" => 500,
        "semibold" | "semi-bold" => 600,
        "bold" => 700,
        "extrabold" | "extra-bold" => 800,
        "black" => 900,
        other => {
            let n: u32 = other.parse().ok()?;
            if !(1..=1000).contains(&n) {
                return None;
            }
            n
        }
    };
    Some(w.to_string())
}

// ---------------------------------------------------------------- maths

/// Evaluates `+ - * /` and parentheses over numbers with an optional `px`
/// (ignored) or `%` (divided by 100) unit.
pub fn eval(expr: &str) -> Result<f64, String> {
    struct P<'a> {
        s: &'a [u8],
        i: usize,
    }
    impl P<'_> {
        fn ws(&mut self) {
            while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
        }
        fn peek(&mut self) -> Option<u8> {
            self.ws();
            self.s.get(self.i).copied()
        }
        fn sum(&mut self) -> Result<f64, String> {
            let mut v = self.product()?;
            while let Some(op @ (b'+' | b'-')) = self.peek() {
                self.i += 1;
                let r = self.product()?;
                v = if op == b'+' { v + r } else { v - r };
            }
            Ok(v)
        }
        fn product(&mut self) -> Result<f64, String> {
            let mut v = self.unary()?;
            while let Some(op @ (b'*' | b'/')) = self.peek() {
                self.i += 1;
                let r = self.unary()?;
                if op == b'/' && r == 0.0 {
                    return Err("division by zero".into());
                }
                v = if op == b'*' { v * r } else { v / r };
            }
            Ok(v)
        }
        fn unary(&mut self) -> Result<f64, String> {
            match self.peek() {
                Some(b'-') => {
                    self.i += 1;
                    Ok(-self.unary()?)
                }
                Some(b'+') => {
                    self.i += 1;
                    self.unary()
                }
                Some(b'(') => {
                    self.i += 1;
                    let v = self.sum()?;
                    if self.peek() != Some(b')') {
                        return Err("missing ')'".into());
                    }
                    self.i += 1;
                    Ok(v)
                }
                Some(c) if c.is_ascii_digit() || c == b'.' => {
                    let start = self.i;
                    while self.i < self.s.len()
                        && (self.s[self.i].is_ascii_digit() || self.s[self.i] == b'.')
                    {
                        self.i += 1;
                    }
                    let text = std::str::from_utf8(&self.s[start..self.i]).unwrap_or("");
                    let mut v: f64 = text.parse().map_err(|_| format!("bad number '{text}'"))?;
                    let rest = &self.s[self.i..];
                    if rest.starts_with(b"px") {
                        self.i += 2;
                    } else if rest.starts_with(b"%") {
                        self.i += 1;
                        v /= 100.0;
                    } else if rest.first().is_some_and(|c| c.is_ascii_alphabetic()) {
                        return Err("only px and % units are supported".into());
                    }
                    Ok(v)
                }
                Some(c) => Err(format!("unexpected '{}'", c as char)),
                None => Err("expression ends early".into()),
            }
        }
    }
    let mut p = P {
        s: expr.as_bytes(),
        i: 0,
    };
    let v = p.sum()?;
    if p.peek().is_some() {
        return Err(format!("unexpected '{}'", &expr[p.i..]));
    }
    if !v.is_finite() {
        return Err("result is not a number".into());
    }
    Ok(v)
}

// ---------------------------------------------------------------- resolve

struct Resolver<'a> {
    defs: HashMap<&'a str, &'a TokenDef>,
    done: HashMap<String, Result<Resolved, String>>,
    stack: Vec<String>,
}

impl<'a> Resolver<'a> {
    fn token(&mut self, name: &str) -> Result<Resolved, String> {
        if let Some(r) = self.done.get(name) {
            return r.clone();
        }
        let Some(def) = self.defs.get(name).copied() else {
            return Err(format!("unknown token '{{{name}}}'"));
        };
        if self.stack.iter().any(|s| s == name) {
            return Err(format!(
                "tokens refer to each other in a loop ({} -> {name})",
                self.stack.join(" -> ")
            ));
        }
        self.stack.push(name.to_string());
        let r = match &def.value {
            TValue::Str(s) => self.value(def.ty.class, s),
            TValue::Typo(parts) => self.typo(parts),
        };
        self.stack.pop();
        self.done.insert(name.to_string(), r.clone());
        r
    }

    fn typo(&mut self, parts: &[(String, String)]) -> Result<Resolved, String> {
        let mut t = Typo::default();
        for (k, v) in parts {
            let ty = TYPO_PARTS
                .iter()
                .find(|(key, _, _)| key == k)
                .and_then(|(_, ty, _)| type_for(ty))
                .ok_or_else(|| format!("typography doesn't take '{k}='"))?;
            let r = self.value(ty.class, v)?;
            if let Some(name) = reference(v.trim()) {
                let attr = if k == "lh" { "line-height" } else { ty.keyword };
                t.refs.insert(attr.to_string(), name.to_string());
            }
            match (k.as_str(), r) {
                ("font", Resolved::Text(s)) => t.font = Some(s),
                ("size", Resolved::Num(n)) if n > 0.0 => t.size = Some(n),
                ("weight", Resolved::Text(s)) => t.weight = Some(s),
                ("lh", Resolved::Num(n)) => t.lh = Some(n),
                ("ls", Resolved::Num(n)) => t.ls = Some(n),
                ("case", Resolved::Text(s)) => t.case = Some(s),
                ("decoration", Resolved::Text(s)) => t.decoration = Some(s),
                (k, _) => return Err(format!("bad typography {k} '{v}'")),
            }
        }
        Ok(Resolved::Typo(t))
    }

    /// A value of `class`: a literal, a `{reference}`, or (numbers) maths
    /// over numbers and references.
    fn value(&mut self, class: Class, s: &str) -> Result<Resolved, String> {
        let s = s.trim();
        if let Some(r) = reference(s) {
            let v = self.token(r)?;
            return match (class, &v) {
                (Class::Color, Resolved::Color(..))
                | (Class::Number, Resolved::Num(_))
                | (Class::Typography, Resolved::Typo(_)) => Ok(v),
                (Class::FontWeight, Resolved::Num(n)) => weight_name(&crate::geom::fmt_num(*n))
                    .map(Resolved::Text)
                    .ok_or_else(|| format!("'{s}' is not a font weight")),
                (
                    Class::FontFamily | Class::FontWeight | Class::TextCase | Class::TextDecoration,
                    Resolved::Text(_),
                ) => Ok(v),
                _ => Err(format!("'{s}' is not a {} value", class_name(class))),
            };
        }
        match class {
            Class::Color => hex_color(s)
                .map(|(h, a)| Resolved::Color(h, a))
                .ok_or_else(|| {
                    format!("'{s}' is not a colour (use #RRGGBB, #RRGGBBAA or a {{reference}})")
                }),
            Class::Number => {
                let mut expr = String::new();
                let mut rest = s;
                while let Some(start) = rest.find('{') {
                    expr.push_str(&rest[..start]);
                    let Some(end) = rest[start..].find('}') else {
                        return Err(format!("missing '}}' in '{s}'"));
                    };
                    let name = &rest[start + 1..start + end];
                    match self.token(name)? {
                        Resolved::Num(n) => expr.push_str(&format!("({n})")),
                        _ => {
                            return Err(format!(
                                "'{{{name}}}' is not a number, so it can't be used in '{s}'"
                            ));
                        }
                    }
                    rest = &rest[start + end + 1..];
                }
                expr.push_str(rest);
                eval(&expr)
                    .map(Resolved::Num)
                    .map_err(|e| format!("can't work out '{s}': {e}"))
            }
            Class::FontFamily => {
                let first = s
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .trim_matches(['"', '\'']);
                if first.is_empty() {
                    Err("empty font family".into())
                } else {
                    Ok(Resolved::Text(first.to_string()))
                }
            }
            Class::FontWeight => weight_name(s).map(Resolved::Text).ok_or_else(|| {
                format!("'{s}' is not a font weight (100..900 or bold, semibold...)")
            }),
            Class::TextCase => match s {
                "none" | "uppercase" | "lowercase" | "capitalize" => Ok(Resolved::Text(s.into())),
                _ => Err(format!(
                    "text case '{s}' must be none, uppercase, lowercase or capitalize"
                )),
            },
            Class::TextDecoration => match s {
                "none" | "underline" | "strike-through" => Ok(Resolved::Text(s.into())),
                _ => Err(format!(
                    "text decoration '{s}' must be none, underline or strike-through"
                )),
            },
            Class::Typography => {
                Err("a typography token's value goes in options (size= font= ...)".into())
            }
        }
    }
}

pub fn class_name(c: Class) -> &'static str {
    match c {
        Class::Color => "colour",
        Class::Number => "number",
        Class::FontFamily => "font family",
        Class::FontWeight => "font weight",
        Class::TextCase => "text case",
        Class::TextDecoration => "text decoration",
        Class::Typography => "typography",
    }
}

/// Which sets are active for the given themes: the selected ones (`pick`,
/// each replacing the active theme of its group), else those marked
/// `active` (the first theme when none is), else every set.
fn active(
    sets: &[TokenSet],
    themes: &[ThemeDef],
    pick: &[String],
) -> Result<(Vec<String>, Vec<String>), String> {
    if themes.is_empty() {
        if let Some(p) = pick.first() {
            return Err(format!("--theme {p}: the drawing defines no themes"));
        }
        return Ok((sets.iter().map(|s| s.name.clone()).collect(), Vec::new()));
    }
    let mut on: Vec<&ThemeDef> = themes.iter().filter(|t| t.active).collect();
    if on.is_empty() {
        on.push(&themes[0]);
    }
    for p in pick {
        let Some(t) = themes.iter().find(|t| t.path() == *p || t.name == *p) else {
            let names: Vec<String> = themes.iter().map(ThemeDef::path).collect();
            return Err(format!(
                "--theme {p}: no such theme (themes: {})",
                names.join(", ")
            ));
        };
        on.retain(|o| o.group != t.group);
        on.push(t);
    }
    let wanted: HashSet<&str> = on
        .iter()
        .flat_map(|t| t.sets.iter().map(String::as_str))
        .collect();
    let sets = sets
        .iter()
        .filter(|s| wanted.contains(s.name.as_str()))
        .map(|s| s.name.clone())
        .collect();
    let mut names: Vec<String> = on.iter().map(|t| t.path()).collect();
    names.sort();
    Ok((sets, names))
}

fn resolve_sets(
    sets: &[TokenSet],
    names: &[String],
    errors: &mut Vec<Diag>,
) -> HashMap<String, (TType, Resolved)> {
    let mut defs: HashMap<&str, &TokenDef> = HashMap::new();
    for s in sets.iter().filter(|s| names.contains(&s.name)) {
        for t in &s.tokens {
            defs.insert(t.name.as_str(), t);
        }
    }
    let mut r = Resolver {
        defs: defs.clone(),
        done: HashMap::new(),
        stack: Vec::new(),
    };
    let mut out = HashMap::new();
    let mut ordered: Vec<&&TokenDef> = defs.values().collect();
    ordered.sort_by_key(|d| d.line);
    for d in ordered {
        match r.token(&d.name) {
            Ok(v) => {
                out.insert(d.name.clone(), (d.ty, v));
            }
            Err(e) => errors.push(Diag::error(d.line, format!("token '{}': {e}", d.name))),
        }
    }
    out
}

/// Checks every theme's tokens, and resolves the ones that apply (`pick`:
/// themes chosen on the command line).
pub fn resolve(sets: &[TokenSet], themes: &[ThemeDef], pick: &[String]) -> (Tokens, Vec<Diag>) {
    let mut errors = Vec::new();
    // Names must not be both a token and a group (`color.red` and
    // `color.red.dark`), since tokens.json nests groups.
    for s in sets {
        if s.tokens.is_empty() {
            errors.push(Diag::error(
                s.line,
                format!(
                    "token set '{}' has no tokens (indent them under it)",
                    s.name
                ),
            ));
        }
        let names: HashSet<&str> = s.tokens.iter().map(|t| t.name.as_str()).collect();
        for t in &s.tokens {
            let mut prefix = t.name.as_str();
            while let Some((head, _)) = prefix.rsplit_once('.') {
                if names.contains(head) {
                    errors.push(Diag::error(
                        t.line,
                        format!(
                            "token '{}' sits inside token '{head}': a token can't also be a group, so rename '{head}' to a leaf of it, such as '{head}.default'",
                            t.name
                        ),
                    ));
                }
                prefix = head;
            }
        }
    }
    for th in themes {
        for name in &th.sets {
            if !sets.iter().any(|s| s.name == *name) {
                let all: Vec<&str> = sets.iter().map(|s| s.name.as_str()).collect();
                errors.push(Diag::error(
                    th.line,
                    format!(
                        "theme '{}' uses unknown token set '{name}' (sets: {})",
                        th.path(),
                        all.join(", ")
                    ),
                ));
            }
        }
    }
    let (active_sets, active_themes) = match active(sets, themes, pick) {
        Ok(a) => a,
        Err(e) => {
            let mut d = Diag::error(0, e);
            d.line = None;
            errors.push(d);
            return (Tokens::default(), errors);
        }
    };
    let map = resolve_sets(sets, &active_sets, &mut errors);
    let mut varies = HashSet::new();
    // The other themes must resolve too: they are a click away in Penpot.
    for th in themes {
        let names: Vec<String> = sets
            .iter()
            .filter(|s| th.sets.contains(&s.name))
            .map(|s| s.name.clone())
            .collect();
        if names == active_sets {
            continue;
        }
        let mut errs = Vec::new();
        let other = resolve_sets(sets, &names, &mut errs);
        for (k, (_, v)) in &map {
            if other.get(k).map(|(_, o)| o) != Some(v) {
                varies.insert(k.clone());
            }
        }
        for mut e in errs {
            e.msg = format!("{} (theme {})", e.msg, th.path());
            errors.push(e);
        }
    }
    let mut seen = HashSet::new();
    errors.retain(|e| seen.insert((e.line, e.msg.clone())));
    (
        Tokens {
            map,
            active_sets,
            active_themes,
            varies,
        },
        errors,
    )
}

// ---------------------------------------------------------------- tokens.json

fn json_value(def: &TokenDef) -> Value {
    let family_list = |s: &str| -> Value {
        if reference(s.trim()).is_some() {
            json!([s.trim()])
        } else {
            Value::Array(
                s.split(',')
                    .map(|f| json!(f.trim().trim_matches(['"', '\''])))
                    .filter(|v| v != "")
                    .collect(),
            )
        }
    };
    match &def.value {
        TValue::Str(s) if def.ty.class == Class::FontFamily => family_list(s),
        TValue::Str(s) => json!(s),
        TValue::Typo(parts) => {
            let mut m = Map::new();
            for (k, v) in parts {
                if let Some((_, _, key)) = TYPO_PARTS.iter().find(|(p, _, _)| p == k) {
                    let v = if *k == "font" {
                        family_list(v)
                    } else {
                        json!(v)
                    };
                    m.insert((*key).to_string(), v);
                }
            }
            Value::Object(m)
        }
    }
}

/// The contents of `tokens.json`, or `None` when there are no tokens.
pub fn to_json(
    file_id: &str,
    sets: &[TokenSet],
    themes: &[ThemeDef],
    tokens: &Tokens,
) -> Option<Value> {
    if sets.is_empty() {
        return None;
    }
    let mut root = Map::new();
    for s in sets {
        let mut tree = Map::new();
        for t in &s.tokens {
            let mut node = &mut tree;
            let parts: Vec<&str> = t.name.split('.').collect();
            for p in &parts[..parts.len() - 1] {
                node = node
                    .entry((*p).to_string())
                    .or_insert_with(|| json!({}))
                    .as_object_mut()
                    .expect("groups are objects");
            }
            node.insert(
                parts[parts.len() - 1].to_string(),
                json!({"$value": json_value(t), "$type": t.ty.dtcg, "$description": ""}),
            );
        }
        root.insert(s.name.clone(), Value::Object(tree));
    }
    let theme_list: Vec<Value> = themes
        .iter()
        .map(|t| {
            let selected: BTreeMap<&str, &str> =
                t.sets.iter().map(|s| (s.as_str(), "enabled")).collect();
            json!({
                "id": super::compile::make_id(&format!("{file_id}|theme|{}", t.path())),
                "name": t.name, "group": t.group, "description": "", "isSource": false,
                "selectedTokenSets": selected,
            })
        })
        .collect();
    root.insert("$themes".into(), Value::Array(theme_list));
    // Penpot writes active themes as "group/name" ("/name" without a group).
    let active_themes: Vec<String> = tokens
        .active_themes
        .iter()
        .map(|p| {
            if p.contains('/') {
                p.clone()
            } else {
                format!("/{p}")
            }
        })
        .collect();
    root.insert(
        "$metadata".into(),
        json!({
            "tokenSetOrder": sets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            "activeThemes": active_themes,
            "activeSets": tokens.active_sets,
        }),
    );
    Some(Value::Object(root))
}

/// Sets and themes read back from a `tokens.json` (one Penpot wrote, or
/// `to_json`). Tokens of types kaku doesn't know are left out, and listed in
/// the third value.
pub fn from_json(root: &Value) -> (Vec<TokenSet>, Vec<ThemeDef>, Vec<String>) {
    let mut skipped = Vec::new();
    let Some(obj) = root.as_object() else {
        return (Vec::new(), Vec::new(), skipped);
    };
    let meta = root.get("$metadata");
    let strings = |v: Option<&Value>| -> Vec<String> {
        v.and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut order = strings(meta.and_then(|m| m.get("tokenSetOrder")));
    order.retain(|n| obj.get(n).is_some_and(Value::is_object));
    for k in obj.keys() {
        if !k.starts_with('$') && !order.contains(k) && obj[k].is_object() {
            order.push(k.clone());
        }
    }
    let text = |v: &Value| -> Option<String> {
        match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            Value::Array(a) => Some(
                a.iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            _ => None,
        }
    };
    let mut line = 0;
    let mut sets = Vec::new();
    for name in &order {
        let mut tokens = Vec::new();
        let mut stack: Vec<(String, &Value)> = vec![(String::new(), &obj[name])];
        while let Some((prefix, node)) = stack.pop() {
            let Some(map) = node.as_object() else {
                continue;
            };
            if let Some(value) = map.get("$value") {
                let dtcg = map.get("$type").and_then(|t| t.as_str()).unwrap_or("");
                let Some(ty) = TYPES.iter().map(|(_, t)| *t).find(|t| t.dtcg == dtcg) else {
                    skipped.push(format!("{prefix} ({dtcg})"));
                    continue;
                };
                let value = if ty.class == Class::Typography {
                    let parts = value
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter_map(|(k, v)| {
                            let (key, _, _) = TYPO_PARTS.iter().find(|(_, _, j)| j == k)?;
                            Some(((*key).to_string(), text(v)?))
                        })
                        .collect();
                    TValue::Typo(parts)
                } else {
                    match text(value) {
                        Some(v) => TValue::Str(v),
                        None => continue,
                    }
                };
                line += 1;
                tokens.push(TokenDef {
                    name: prefix,
                    ty,
                    value,
                    line,
                });
                continue;
            }
            // A group: its members, in reverse so they pop in order.
            for (k, v) in map.iter().rev() {
                if k.starts_with('$') {
                    continue;
                }
                let full = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                stack.push((full, v));
            }
        }
        line += 1;
        sets.push(TokenSet {
            name: name.clone(),
            line,
            tokens,
        });
    }
    let active = strings(meta.and_then(|m| m.get("activeThemes")));
    let themes = root
        .get("$themes")
        .and_then(|t| t.as_array())
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let name = t.get("name")?.as_str()?.to_string();
            // Penpot's stand-in for "no theme".
            if name.starts_with("__PENPOT__HIDDEN") {
                return None;
            }
            let group = t
                .get("group")
                .and_then(|g| g.as_str())
                .unwrap_or("")
                .to_string();
            let selected = t.get("selectedTokenSets").and_then(|s| s.as_object());
            let theme_sets = order
                .iter()
                .filter(|s| {
                    selected
                        .and_then(|m| m.get(*s))
                        .is_some_and(|v| v == "enabled")
                })
                .cloned()
                .collect();
            line += 1;
            Some(ThemeDef {
                active: active.contains(&format!("{group}/{name}")),
                group,
                name,
                sets: theme_sets,
                line,
            })
        })
        .collect();
    (sets, themes, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_names_in_order_with_the_active_one() {
        let theme = |group: &str, name: &str, active| ThemeDef {
            group: group.into(),
            name: name.into(),
            sets: Vec::new(),
            active,
            line: 1,
        };
        let themes = [
            theme("Mode", "Light", false),
            theme("Mode", "Dark", true),
            theme("", "Plain", false),
        ];
        let (names, active) = theme_names(&themes);
        assert_eq!(names, ["Mode/Light", "Mode/Dark", "Plain"]);
        assert_eq!(active.as_deref(), Some("Mode/Dark"));
        let (_, first) = theme_names(&themes[2..]);
        assert_eq!(first.as_deref(), Some("Plain"));
        assert_eq!(theme_names(&[]), (Vec::new(), None));
    }

    fn def(name: &str, ty: &str, v: &str, line: usize) -> TokenDef {
        TokenDef {
            name: name.into(),
            ty: type_for(ty).unwrap(),
            value: TValue::Str(v.into()),
            line,
        }
    }

    #[test]
    fn maths() {
        assert_eq!(eval("16 * 1.25").unwrap(), 20.0);
        assert_eq!(eval("(2 + 2) * -3px").unwrap(), -12.0);
        assert_eq!(eval("150%").unwrap(), 1.5);
        assert!(eval("2 rem").is_err());
        assert!(eval("1 / 0").is_err());
        assert!(eval("2 +").is_err());
    }

    #[test]
    fn references_themes_and_errors() {
        let sets = vec![
            TokenSet {
                name: "Base".into(),
                line: 1,
                tokens: vec![
                    def("size.base", "font-size", "16", 2),
                    def("size.h2", "font-size", "{size.base} * 1.5", 3),
                    def("red", "color", "#d02425", 4),
                ],
            },
            TokenSet {
                name: "Light".into(),
                line: 5,
                tokens: vec![
                    def("bg", "color", "#FFFFFF", 6),
                    def("accent", "color", "{red}", 7),
                ],
            },
            TokenSet {
                name: "Dark".into(),
                line: 8,
                tokens: vec![
                    def("bg", "color", "#0B1921", 9),
                    def("accent", "color", "{blue}", 10),
                ],
            },
        ];
        let themes = vec![
            ThemeDef {
                group: String::new(),
                name: "Light".into(),
                sets: vec!["Base".into(), "Light".into()],
                active: false,
                line: 11,
            },
            ThemeDef {
                group: String::new(),
                name: "Dark".into(),
                sets: vec!["Base".into(), "Dark".into()],
                active: false,
                line: 12,
            },
        ];
        let (t, errors) = resolve(&sets, &themes, &[]);
        assert_eq!(t.get("size.h2").unwrap().1, Resolved::Num(24.0));
        assert_eq!(
            t.get("accent").unwrap().1,
            Resolved::Color("#D02425".into(), 1.0)
        );
        assert_eq!(t.active_themes, vec!["Light"]);
        // Dark is checked too, though it isn't active.
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].msg.contains("unknown token '{blue}'")
                && errors[0].msg.contains("theme Dark")
        );
        let (t, _) = resolve(&sets, &themes, &["Dark".into()]);
        assert_eq!(
            t.get("bg").unwrap().1,
            Resolved::Color("#0B1921".into(), 1.0)
        );

        let json = to_json("f", &sets, &themes, &t).unwrap();
        assert_eq!(json["Base"]["size"]["h2"]["$value"], "{size.base} * 1.5");
        assert_eq!(json["Base"]["size"]["h2"]["$type"], "fontSizes");
        assert_eq!(json["$metadata"]["activeThemes"], json!(["/Dark"]));
        assert_eq!(
            json["$themes"][0]["selectedTokenSets"],
            json!({"Base": "enabled", "Light": "enabled"})
        );
    }

    #[test]
    fn loops_and_wrong_kinds() {
        let sets = vec![TokenSet {
            name: "S".into(),
            line: 1,
            tokens: vec![
                def("a", "number", "{b} + 1", 2),
                def("b", "number", "{a}", 3),
                def("c", "color", "#fff", 4),
                def("d", "spacing", "{c} * 2", 5),
                def("c.x", "color", "#000", 6),
            ],
        }];
        let (_, errors) = resolve(&sets, &[], &[]);
        let msgs: Vec<&str> = errors.iter().map(|e| e.msg.as_str()).collect();
        assert!(msgs.iter().any(|m| m.contains("loop")), "{msgs:?}");
        assert!(
            msgs.iter().any(|m| m.contains("'{c}' is not a number")),
            "{msgs:?}"
        );
        assert!(
            msgs.iter().any(|m| m.contains("can't also be a group")),
            "{msgs:?}"
        );
    }

    #[test]
    fn tokens_json_reads_back() {
        let sets = vec![
            TokenSet {
                name: "Core".into(),
                line: 1,
                tokens: vec![
                    def("color.blue", "color", "#3B6FF6", 2),
                    def("size.md", "font-size", "16", 3),
                    TokenDef {
                        name: "type.body".into(),
                        ty: type_for("typography").unwrap(),
                        value: TValue::Typo(vec![
                            ("font".into(), "Inter".into()),
                            ("size".into(), "{size.md}".into()),
                        ]),
                        line: 4,
                    },
                ],
            },
            TokenSet {
                name: "Dark".into(),
                line: 5,
                tokens: vec![def("bg", "color", "{color.blue}", 6)],
            },
        ];
        let themes = vec![ThemeDef {
            group: "Mode".into(),
            name: "Dark".into(),
            sets: vec!["Core".into(), "Dark".into()],
            active: true,
            line: 7,
        }];
        let (tokens, _) = resolve(&sets, &themes, &[]);
        let json = to_json("f", &sets, &themes, &tokens).unwrap();
        let (back, back_themes, skipped) = from_json(&json);
        assert!(skipped.is_empty());
        let names: Vec<Vec<&str>> = back
            .iter()
            .map(|s| s.tokens.iter().map(|t| t.name.as_str()).collect())
            .collect();
        assert_eq!(
            names,
            [vec!["color.blue", "size.md", "type.body"], vec!["bg"]]
        );
        let (again, errors) = resolve(&back, &back_themes, &[]);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(again.map, tokens.map);
        assert_eq!(back_themes[0].path(), "Mode/Dark");
        assert!(back_themes[0].active);
        assert_eq!(back_themes[0].sets, ["Core", "Dark"]);
    }
}

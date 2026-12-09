//! A drawing's design tokens as the preview's Tokens drawer shows them, and
//! a change to one of their values written back into the source.
//!
//! Each token is listed once, with every line that defines it (one per
//! token set: `Light` and `Dark` each give `color.bg` a value), its value
//! in each theme, the tokens it refers to, and its value in the theme
//! shown. A change ([`plan_edit`]) is checked first, as the whole drawing's
//! tokens would resolve with it, and then made to the one value on its
//! line, in the drawing or in the file it imports the token from.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Map, Value, json};

use crate::kaku::Doc;
use crate::kaku::tokens::{
    self, Class, Override, Resolved, TValue, TYPES, ThemeDef, TokenDef, TokenSet,
};

/// The drawing's tokens, with their values in `themes` (the theme shown;
/// the active ones when empty) and in each theme, as JSON:
///
/// ```json
/// { "themes": ["Mode/Light", "Mode/Dark"], "shown": ["Mode/Light"],
///   "tokens": [ { "name": "color.bg", "type": "color", "class": "color",
///                 "value": "#FFFFFF", "written": "#FFFFFF",
///                 "values": { "Mode/Light": "#FFFFFF", ... },
///                 "varies": true, "refs": [], "error": null,
///                 "defs": [ { "set": "Light", "file": null, "line": 12,
///                             "value": "#FFFFFF", "themes": ["Mode/Light"] }, ... ],
///                 "usedOn": { "Page 1": 3 } } ] }
/// ```
///
/// `file` is the imported file a definition is in (`line` is then that
/// file's), `null` for the drawing's own lines. A colour is `#RRGGBB`, or
/// `#RRGGBBAA` when it is see-through; a typography value is an object of
/// its parts. A token that doesn't resolve in the theme shown has a `null`
/// value and its `error`. `written` is the value as the line that gives
/// the value shown writes it (`{color.gray.50}`). `usedOn` counts, by page, the layers that take a
/// value from the token ([`usage`]): `{}` when none does, `null` when the
/// drawing has errors and doesn't build.
pub fn list(doc: &Doc, themes: &[String]) -> Value {
    let used = usage(doc, themes);
    let sets = &doc.token_sets;
    let (theme_paths, _) = tokens::theme_names(&doc.themes);
    let (shown, errors) = tokens::resolve(sets, &doc.themes, themes);
    let per_theme: Vec<(String, tokens::Tokens)> = theme_paths
        .iter()
        .map(|t| {
            let pick = [t.clone()];
            (t.clone(), tokens::resolve(sets, &doc.themes, &pick).0)
        })
        .collect();

    // Each name once, in the order of its first line.
    let mut names: Vec<(&str, usize)> = Vec::new();
    for set in sets {
        for t in &set.tokens {
            match names.iter_mut().find(|(n, _)| *n == t.name) {
                Some((_, line)) => *line = (*line).min(t.line),
                None => names.push((&t.name, t.line)),
            }
        }
    }
    names.sort_by_key(|(_, line)| *line);

    let tokens: Vec<Value> = names
        .iter()
        .map(|(name, _)| {
            let defs: Vec<(&TokenSet, &TokenDef)> = sets
                .iter()
                .flat_map(|s| {
                    s.tokens
                        .iter()
                        .filter(|t| t.name == *name)
                        .map(move |t| (s, t))
                })
                .collect();
            let ty = defs[0].1.ty;
            let defs_json: Vec<Value> = defs
                .iter()
                .map(|(set, def)| {
                    // The themes in which this line gives the value: the
                    // last of the theme's sets that defines the token.
                    let in_themes: Vec<&str> = per_theme
                        .iter()
                        .filter(|(_, t)| {
                            effective_set(sets, &t.active_sets, name) == Some(&set.name)
                        })
                        .map(|(p, _)| p.as_str())
                        .collect();
                    let (file, line) = match doc.sources.locate(def.line) {
                        Some((file, line, _)) => (Value::from(file), line),
                        None => (Value::Null, def.line),
                    };
                    json!({
                        "set": set.name,
                        "file": file,
                        "line": line,
                        "value": written(&def.value),
                        "themes": in_themes,
                    })
                })
                .collect();
            let refs: BTreeSet<String> = defs
                .iter()
                .flat_map(|(_, d)| references(&d.value))
                .collect();
            let value = shown.get(name).map(|(_, v)| resolved(v));
            // As written on the line that gives the value shown.
            let shown_def = effective_set(sets, &shown.active_sets, name)
                .and_then(|set| defs.iter().find(|(s, _)| s.name == *set))
                .map(|(_, d)| written(&d.value));
            let error = errors
                .iter()
                .find(|e| e.msg.starts_with(&format!("token '{name}':")))
                .map(|e| e.msg.clone());
            let mut values = Map::new();
            for (path, t) in &per_theme {
                values.insert(
                    path.clone(),
                    t.get(name).map_or(Value::Null, |(_, v)| resolved(v)),
                );
            }
            json!({
                "name": name,
                "type": ty.keyword,
                "class": class_key(ty.class),
                "value": value,
                "written": shown_def,
                "values": values,
                "varies": shown.varies.contains(*name),
                "refs": refs,
                "error": error,
                "defs": defs_json,
                "usedOn": used
                    .as_ref()
                    .map(|u| u.get(*name).cloned().unwrap_or_default()),
            })
        })
        .collect();
    json!({
        "themes": theme_paths,
        "shown": shown.active_themes,
        "tokens": tokens,
        "types": TYPES.iter().map(|(_, t)| t.keyword).collect::<Vec<_>>(),
    })
}

/// Where each token is used: by token, the pages and how many layers on
/// each take a value straight from it (a shape's applied tokens, as the
/// drawing builds in `themes`). A layer that takes two of its values from
/// one token counts once. `None` when the drawing doesn't build (an
/// error anywhere in it): then nothing is known.
pub fn usage(doc: &Doc, themes: &[String]) -> Option<BTreeMap<String, BTreeMap<String, usize>>> {
    let mut used: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    if doc.token_sets.is_empty() {
        return Some(used);
    }
    let ctx = crate::kaku::Ctx {
        base_dir: doc.sources.base_dir().unwrap_or(Path::new(".")),
        name: "drawing",
        res: &Unmeasured,
        themes,
    };
    let built = crate::kaku::compile(doc, &ctx).ok()?;
    for page in &built.pages {
        for shape in page.shapes() {
            let Some(applied) = shape["appliedTokens"].as_object() else {
                continue;
            };
            let names: BTreeSet<&str> = applied.values().filter_map(Value::as_str).collect();
            for name in names {
                *used
                    .entry(name.to_string())
                    .or_default()
                    .entry(page.name.clone())
                    .or_default() += 1;
            }
        }
    }
    Some(used)
}

/// Text measured roughly: which tokens a layer takes doesn't depend on
/// the fonts, so they are not loaded.
struct Unmeasured;

impl crate::render::Resources for Unmeasured {
    fn image_data_uri(&self, _: &str) -> Option<String> {
        None
    }
    fn font_family(&self, family: &str, _: &str, _: &str) -> String {
        family.to_string()
    }
    fn measure_text(&self, _: &str, _: &str, _: &str, size: f64, text: &str) -> f64 {
        size * 0.5 * text.chars().count() as f64
    }
    fn font_metrics(&self, _: &str, _: &str, _: &str) -> (f64, f64) {
        (0.8, 0.2)
    }
}

/// The set whose line gives `name` its value when `active` are the active
/// sets: the last of them that defines it.
fn effective_set<'a>(sets: &'a [TokenSet], active: &[String], name: &str) -> Option<&'a String> {
    sets.iter()
        .filter(|s| active.contains(&s.name) && s.tokens.iter().any(|t| t.name == name))
        .map(|s| &s.name)
        .next_back()
}

fn class_key(c: Class) -> &'static str {
    match c {
        Class::Color => "color",
        Class::Number => "number",
        Class::FontFamily => "font-family",
        Class::FontWeight => "font-weight",
        Class::TextCase => "text-case",
        Class::TextDecoration => "text-decoration",
        Class::Typography => "typography",
    }
}

/// A value as written: a string, or a typography token's parts.
fn written(v: &TValue) -> Value {
    match v {
        TValue::Str(s) => s.as_str().into(),
        TValue::Typo(parts) => {
            let mut m = Map::new();
            for (k, v) in parts {
                m.insert(k.clone(), v.as_str().into());
            }
            Value::Object(m)
        }
    }
}

/// The tokens a value refers to: each `{name}` in it.
fn references(v: &TValue) -> Vec<String> {
    let texts: Vec<&str> = match v {
        TValue::Str(s) => vec![s],
        TValue::Typo(parts) => parts.iter().map(|(_, v)| v.as_str()).collect(),
    };
    let mut out = Vec::new();
    for t in texts {
        let mut rest = t;
        while let Some(start) = rest.find('{') {
            let Some(len) = rest[start..].find('}') else {
                break;
            };
            out.push(rest[start + 1..start + len].to_string());
            rest = &rest[start + len + 1..];
        }
    }
    out
}

fn resolved(v: &Resolved) -> Value {
    match v {
        Resolved::Color(hex, alpha) if *alpha < 1.0 => {
            format!("{hex}{:02X}", (alpha * 255.0).round() as u8).into()
        }
        Resolved::Color(hex, _) => hex.as_str().into(),
        Resolved::Num(n) => json!(n),
        Resolved::Text(s) => s.as_str().into(),
        Resolved::Typo(t) => {
            let mut m = Map::new();
            let mut put = |k: &str, v: Value| {
                if !v.is_null() {
                    m.insert(k.to_string(), v);
                }
            };
            put("font", json!(t.font));
            put("size", json!(t.size));
            put("weight", json!(t.weight));
            put("lh", json!(t.lh));
            put("ls", json!(t.ls));
            put("case", json!(t.case));
            put("decoration", json!(t.decoration));
            Value::Object(m)
        }
    }
}

/// A change to one token's value, ready to make: the file (the imported
/// one the line is in, `None` for the drawing itself), the line, the range
/// on it to replace, and the text to put there.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    pub file: Option<String>,
    /// The line in `file`, from 1.
    pub line: usize,
    /// The range on the line, in bytes.
    pub start: usize,
    pub end: usize,
    /// The same range in UTF-16 code units, as editors count.
    pub start_utf16: usize,
    pub end_utf16: usize,
    pub text: String,
    /// The text the change replaces: empty when it adds a part.
    pub before: String,
}

impl Edit {
    pub fn to_json(&self) -> Value {
        json!({
            "file": self.file,
            "line": self.line,
            "start": self.start_utf16,
            "end": self.end_utf16,
            "text": self.text,
        })
    }

    /// `source` (the file's text) with the change made.
    pub fn apply(&self, source: &str) -> Result<String, String> {
        let mut at = 0;
        for (n, line) in source.split_inclusive('\n').enumerate() {
            if n + 1 == self.line {
                let body = line.trim_end_matches(['\n', '\r']);
                if self.end > body.len()
                    || !body.is_char_boundary(self.start)
                    || !body.is_char_boundary(self.end)
                {
                    return Err(format!("line {} has changed", self.line));
                }
                let (from, to) = (at + self.start, at + self.end);
                return Ok(format!("{}{}{}", &source[..from], self.text, &source[to..]));
            }
            at += line.len();
        }
        Err(format!("there is no line {}", self.line))
    }
}

/// How to give a token the value `o` says: checked against every theme
/// first, then the range on its line. `read` gives the text of a file
/// (`None`: the drawing's own). Without a set in `o`, the token must be
/// defined in one set only.
pub fn plan_edit(
    doc: &Doc,
    o: &Override,
    read: &dyn Fn(Option<&str>) -> Result<String, String>,
) -> Result<Edit, String> {
    let defs: Vec<(&TokenSet, &TokenDef)> = doc
        .token_sets
        .iter()
        .filter(|s| o.set.as_deref().is_none_or(|n| n == s.name))
        .flat_map(|s| {
            s.tokens
                .iter()
                .filter(|t| t.name == o.name)
                .map(move |t| (s, t))
        })
        .collect();
    let (_, def) = match defs.as_slice() {
        [] => {
            let place = o
                .set
                .as_ref()
                .map_or(String::new(), |s| format!(" in set '{s}'"));
            let mean = tokens::did_you_mean(
                &o.name,
                doc.token_sets
                    .iter()
                    .filter(|s| o.set.as_deref().is_none_or(|n| n == s.name))
                    .flat_map(|s| s.tokens.iter().map(|t| t.name.as_str())),
            );
            return Err(format!("no token '{}'{place}{mean}", o.name));
        }
        [one] => *one,
        many => {
            let sets: Vec<&str> = many.iter().map(|(s, _)| s.name.as_str()).collect();
            return Err(format!(
                "'{}' is defined in sets {}: say which one (SET:NAME=VALUE)",
                o.name,
                sets.join(", ")
            ));
        }
    };
    let exact = Override {
        set: Some(defs[0].0.name.clone()),
        ..o.clone()
    };
    tokens::check(&doc.token_sets, &doc.themes, &exact)?;
    let (file, line) = match doc.sources.locate(def.line) {
        Some((file, line, _)) => (Some(file.to_string()), line),
        None => (None, def.line),
    };
    let source = read(file.as_deref())?;
    let text = source
        .lines()
        .nth(line - 1)
        .ok_or_else(|| format!("there is no line {line}"))?;
    let (range, new) = tokens::edit_line(text, def, o.part.as_deref(), &o.value)?;
    let utf16 = |b: usize| text[..b].encode_utf16().count();
    Ok(Edit {
        file,
        line,
        start: range.start,
        end: range.end,
        start_utf16: utf16(range.start),
        end_utf16: utf16(range.end),
        before: text[range.clone()].to_string(),
        text: new,
    })
}

/// The themes as `list` names them, for a drawing with none: empty.
pub fn theme_paths(themes: &[ThemeDef]) -> Vec<String> {
    tokens::theme_names(themes).0
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "tokens Base
  color color brand=#4338CA focus={color.brand} veil=#00000080
  typography type.h font=Inter size=52 weight=800
tokens Light
  color color bg=#FFFFFF
tokens Dark
  color color bg=#0B1220
theme Mode/Light sets=Base,Light
theme Mode/Dark sets=Base,Dark
board B 10x10 {color.bg}
";

    fn token<'a>(list: &'a Value, name: &str) -> &'a Value {
        list["tokens"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap()
    }

    #[test]
    fn lists_each_token_once_with_its_values_and_lines() {
        let doc = crate::kaku::parse(SRC).unwrap();
        let list = list(&doc, &[]);
        assert_eq!(list["themes"], json!(["Mode/Light", "Mode/Dark"]));
        assert_eq!(list["shown"], json!(["Mode/Light"]));
        let names: Vec<&str> = list["tokens"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "color.brand",
                "color.focus",
                "color.veil",
                "type.h",
                "color.bg"
            ]
        );

        let bg = token(&list, "color.bg");
        assert_eq!(bg["value"], "#FFFFFF");
        assert_eq!(bg["values"]["Mode/Dark"], "#0B1220");
        assert_eq!(bg["varies"], true);
        assert_eq!(bg["defs"][0]["set"], "Light");
        assert_eq!(bg["defs"][0]["line"], 5);
        assert_eq!(bg["defs"][0]["themes"], json!(["Mode/Light"]));
        assert_eq!(bg["defs"][1]["themes"], json!(["Mode/Dark"]));

        let focus = token(&list, "color.focus");
        assert_eq!(focus["refs"], json!(["color.brand"]));
        assert_eq!(focus["value"], "#4338CA");
        assert_eq!(focus["defs"][0]["value"], "{color.brand}");
        assert_eq!(focus["written"], "{color.brand}");
        assert_eq!(bg["written"], "#FFFFFF");
        assert_eq!(token(&list, "color.veil")["value"], "#00000080");

        let h = token(&list, "type.h");
        assert_eq!(h["class"], "typography");
        assert_eq!(
            h["value"],
            json!({"font": "Inter", "size": 52.0, "weight": "800"})
        );
        assert_eq!(
            h["defs"][0]["value"],
            json!({"font": "Inter", "size": "52", "weight": "800"})
        );

        // The other theme, when the page shows it.
        let dark = super::list(&doc, &["Mode/Dark".into()]);
        assert_eq!(token(&dark, "color.bg")["value"], "#0B1220");
    }

    #[test]
    fn usage_counts_layers_by_page() {
        let src = format!(
            "{SRC}  rect R 0,0 5x5 {{color.brand}} stroke={{color.brand}}/1\n  rect S 5,5 5x5 {{color.brand}}\npage \"Two\"\nboard C 10x10 {{color.bg}}\n"
        );
        let doc = crate::kaku::parse(&src).unwrap();
        let used = usage(&doc, &[]).unwrap();
        // R takes two values from color.brand: one layer.
        assert_eq!(used["color.brand"].values().sum::<usize>(), 2);
        assert_eq!(used["color.bg"].len(), 2);
        assert_eq!(used["color.bg"]["Two"], 1);
        assert!(!used.contains_key("color.veil"));
        let list = list(&doc, &[]);
        assert_eq!(token(&list, "color.veil")["usedOn"], json!({}));
        assert_eq!(token(&list, "color.bg")["usedOn"]["Two"], 1);
        // A drawing that doesn't build: not known.
        let broken =
            crate::kaku::parse(&format!("{src}  rect X 0,0 1x1 {{color.nope}}\n")).unwrap();
        assert_eq!(
            token(&super::list(&broken, &[]), "color.bg")["usedOn"],
            Value::Null
        );
    }

    #[test]
    fn an_unknown_name_is_answered_with_the_closest() {
        let doc = crate::kaku::parse(SRC).unwrap();
        let read = |_: Option<&str>| Ok(SRC.to_string());
        let err =
            plan_edit(&doc, &Override::parse("color.brnd=#000000").unwrap(), &read).unwrap_err();
        assert_eq!(err, "no token 'color.brnd' (did you mean color.brand?)");
    }

    #[test]
    fn an_edit_is_checked_then_made_on_its_line() {
        let doc = crate::kaku::parse(SRC).unwrap();
        let read = |_: Option<&str>| Ok(SRC.to_string());
        let plan = |spec: &str| plan_edit(&doc, &Override::parse(spec).unwrap(), &read);

        let e = plan("Dark:color.bg=#000000").unwrap();
        assert_eq!(
            (e.file.as_deref(), e.line, e.text.as_str()),
            (None, 7, "#000000")
        );
        assert_eq!(e.before, "#0B1220");
        let changed = e.apply(SRC).unwrap();
        assert!(changed.contains("  color color bg=#000000\ntheme"));
        assert!(changed.contains("  color color bg=#FFFFFF\n"));

        let e = plan("type.h/lh=1.1").unwrap();
        assert_eq!(e.before, "");
        assert!(
            e.apply(SRC)
                .unwrap()
                .contains("size=52 weight=800 lh=1.1\n")
        );

        assert!(
            plan("color.bg=#000000")
                .unwrap_err()
                .contains("sets Light, Dark")
        );
        assert!(
            plan("color.brand=blue")
                .unwrap_err()
                .contains("not a colour")
        );
        assert!(plan("color.nope=#000000").unwrap_err().contains("no token"));
    }

    #[test]
    fn utf16_columns_count_as_editors_do() {
        let src =
            "tokens Base\n  font-family font sans=\"Café Sans\" mono=JetBrains\nboard B 10x10\n";
        let doc = crate::kaku::parse(src).unwrap();
        let e = plan_edit(
            &doc,
            &Override::parse("font.mono=Iosevka").unwrap(),
            &|_| Ok(src.to_string()),
        )
        .unwrap();
        assert_eq!(e.end - e.start, "JetBrains".len());
        // é is two bytes but one UTF-16 unit.
        assert_eq!(e.start - e.start_utf16, 1);
        assert!(e.apply(src).unwrap().contains("mono=Iosevka\n"));
    }

    #[test]
    fn imported_tokens_are_edited_in_their_file() {
        let dir = std::env::temp_dir().join(format!("kaku-token-list-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("ds.kaku"),
            "tokens Brand\n  color color brand=#4338CA\n",
        )
        .unwrap();
        let src = "import \"ds.kaku\"\nboard B 10x10 {color.brand}\n";
        let doc = crate::kaku::load(src, None, &dir).unwrap();
        let list = list(&doc, &[]);
        let def = &token(&list, "color.brand")["defs"][0];
        assert!(def["file"].as_str().unwrap().ends_with("ds.kaku"));
        assert_eq!(def["line"], 2);
        let read =
            |file: Option<&str>| std::fs::read_to_string(file.unwrap()).map_err(|e| e.to_string());
        let e = plan_edit(
            &doc,
            &Override::parse("color.brand=#0F766E").unwrap(),
            &read,
        )
        .unwrap();
        assert_eq!(e.line, 2);
        assert!(e.file.unwrap().ends_with("ds.kaku"));
        std::fs::remove_dir_all(&dir).ok();
    }
}

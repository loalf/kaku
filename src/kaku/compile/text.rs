//! Texts: styles, typographies, runs and the fonts they need.

use super::components::component_names;
use super::item::{Body, Item, round2};
use super::options::{Props, parse_num};
use super::paint::Color;
use super::*;

pub(super) fn weight_value(s: &str) -> Option<String> {
    let w = match s.to_ascii_lowercase().as_str() {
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

pub(super) fn font_ids(family: &str) -> (String, String) {
    let lower = family.to_ascii_lowercase();
    if lower == DEFAULT_FONT || lower == "source sans pro" {
        return (DEFAULT_FONT.into(), DEFAULT_FONT.into());
    }
    let slug: String = lower
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    (format!("gfont-{slug}"), family.to_string())
}

pub(super) fn variant_id(weight: &str, italic: bool) -> String {
    match (weight, italic) {
        ("400", false) => "regular".to_string(),
        ("400", true) => "italic".to_string(),
        (w, false) => w.to_string(),
        (w, true) => format!("{w}italic"),
    }
}

/// The runs of one paragraph: `**bold**` parts get weight 700.
pub(super) fn text_runs(line: &str, attrs: &Value) -> Vec<Value> {
    let parts: Vec<&str> = line.split("**").collect();
    let mut out = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        let mut leaf = attrs.clone();
        if i % 2 == 1 {
            let italic = attrs["fontStyle"] == "italic";
            leaf["fontWeight"] = json!("700");
            leaf["fontVariantId"] = json!(variant_id("700", italic));
            if let Some(m) = leaf.as_object_mut() {
                m.remove("typographyRefId");
                m.remove("typographyRefFile");
            }
        }
        leaf["text"] = json!(part);
        out.push(leaf);
    }
    if out.is_empty() {
        let mut leaf = attrs.clone();
        leaf["text"] = json!("");
        out.push(leaf);
    }
    out
}

/// Style options that make a style a library typography.
pub(super) const TYPO_KEYS: &[&str] = &["size", "font", "weight", "lh", "ls"];

/// Fonts used by the document's texts, so they can be loaded before compiling.
pub fn text_fonts(doc: &Doc, themes: &[String]) -> (Vec<(String, String, String)>, Vec<String>) {
    fn lookup<'a>(doc: &'a Doc, n: &'a Node, key: &str) -> Option<&'a str> {
        if let Some((_, v)) = n.props.iter().rev().find(|(k, _)| k == key) {
            return Some(v);
        }
        let (_, styles) = n.props.iter().rev().find(|(k, _)| k == "style")?;
        styles
            .split(',')
            .filter_map(|s| doc.styles.get(s))
            .flat_map(|s| s.props.iter().rev())
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    fn has_word(doc: &Doc, n: &Node, w: &str) -> bool {
        let own = n.args.iter().any(|a| matches!(a, Arg::Word(x) if x == w));
        let styled = lookup(doc, n, "style").is_some_and(|names| {
            names
                .split(',')
                .filter_map(|s| doc.styles.get(s))
                .any(|s| s.args.iter().any(|a| matches!(a, Arg::Word(x) if x == w)))
        });
        own || styled
    }
    fn walk(
        doc: &Doc,
        tk: &Tokens,
        n: &Node,
        fonts: &mut Vec<(String, String, String)>,
        texts: &mut Vec<String>,
    ) {
        if n.kind == Kind::Text {
            let token_text = |v: &str| match tokens::reference(v).and_then(|r| tk.get(r)) {
                Some((_, Resolved::Text(t))) => Some(t.clone()),
                _ => None,
            };
            let typo = match lookup(doc, n, "typo")
                .and_then(tokens::reference)
                .and_then(|r| tk.get(r))
            {
                Some((_, Resolved::Typo(t))) => t.clone(),
                _ => tokens::Typo::default(),
            };
            let family = match lookup(doc, n, "font") {
                Some(f) => token_text(f).unwrap_or_else(|| f.to_string()),
                None => typo.font.clone().unwrap_or_else(|| DEFAULT_FONT.into()),
            };
            let weight = match lookup(doc, n, "weight") {
                Some(w) => token_text(w).or_else(|| weight_value(w)),
                None => typo.weight.clone(),
            }
            .unwrap_or_else(|| "400".into());
            let style = if has_word(doc, n, "italic") {
                "italic"
            } else {
                "normal"
            };
            fonts.push((family, weight, style.into()));
            texts.extend(n.args.iter().filter_map(|a| match a {
                Arg::Str(s) => Some(s.clone()),
                _ => None,
            }));
        }
        if n.kind == Kind::Use {
            texts.extend(n.props.iter().map(|(_, v)| v.clone()));
        }
        for c in &n.children {
            walk(doc, tk, c, fonts, texts);
        }
    }
    let (tk, _) = tokens::resolve(&doc.token_sets, &doc.themes, themes);
    let mut fonts = Vec::new();
    let mut texts = Vec::new();
    for page in &doc.pages {
        for n in &page.nodes {
            walk(doc, &tk, n, &mut fonts, &mut texts);
            // A variant can change a text's style or font.
            if let Ok(Some(set)) = variant::set(n) {
                for i in 0..set.values.len() {
                    walk(
                        doc,
                        &tk,
                        &variant::apply(n, i, &set).0,
                        &mut fonts,
                        &mut texts,
                    );
                }
            }
        }
    }
    // `**bold**` runs need the bold face of every family in use.
    if texts.iter().any(|t| t.contains("**")) {
        let families: Vec<(String, String)> = fonts
            .iter()
            .map(|(f, _, s)| (f.clone(), s.clone()))
            .collect();
        for (f, st) in families {
            fonts.push((f, "700".into(), st));
        }
    }
    fonts.sort();
    fonts.dedup();
    (fonts, texts)
}

impl Compiler<'_> {
    /// Size of a text box after layout (auto-width and auto-height grow).
    /// Where the box is does not change it.
    pub(super) fn measure_text(
        &self,
        w: f64,
        h: f64,
        grow: &'static str,
        content: &Value,
    ) -> Option<(f64, f64)> {
        let key = (content.to_string(), grow, w.to_bits(), h.to_bits());
        if let Some(&size) = self.text_sizes.borrow().get(&key) {
            return size;
        }
        let probe_w = if grow == "auto-width" { 1.0e6 } else { w };
        let probe = json!({"id": "probe", "type": "text", "width": probe_w, "height": h,
                           "growType": grow, "content": content});
        let size = Shape::from_json(probe).ok().map(|shape| {
            let m = layout::measure(&shape, self.ctx.res);
            match grow {
                "auto-width" => (round2(m.width.ceil()), round2(m.height)),
                "auto-height" => (w, round2(m.height)),
                _ => (w, h),
            }
        });
        self.text_sizes.borrow_mut().insert(key, size);
        size
    }

    /// Library typographies from text styles (styles with font options).
    pub(super) fn build_typographies(&mut self) -> Vec<Value> {
        let mut names: Vec<&String> = self.doc.styles.keys().collect();
        names.sort();
        let mut out = Vec::new();
        for name in names {
            let st = &self.doc.styles[name];
            let get = |k: &str| {
                st.props
                    .iter()
                    .rev()
                    .find(|(key, _)| key == k)
                    .map(|(_, v)| v.clone())
            };
            if !TYPO_KEYS.iter().any(|k| get(k).is_some()) {
                continue;
            }
            // Styles using design tokens get their type from the tokens.
            if get("typo").is_some()
                || TYPO_KEYS
                    .iter()
                    .any(|k| get(k).is_some_and(|v| v.starts_with('{')))
            {
                continue;
            }
            let words: Vec<&str> = st
                .args
                .iter()
                .filter_map(|a| match a {
                    Arg::Word(w) => Some(w.as_str()),
                    _ => None,
                })
                .collect();
            let italic = words.contains(&"italic");
            let weight = get("weight")
                .and_then(|w| weight_value(&w))
                .unwrap_or_else(|| "400".into());
            let (font_id, family) = font_ids(&get("font").unwrap_or_else(|| DEFAULT_FONT.into()));
            let transform = if words.contains(&"upper") {
                "uppercase"
            } else if words.contains(&"lower") {
                "lowercase"
            } else if words.contains(&"capitalize") {
                "capitalize"
            } else {
                "none"
            };
            let id = make_id(&format!("{}|typography|{name}", self.file_id));
            let (path, short, _) = component_names(name);
            out.push(json!({
                "id": id, "name": short, "path": path,
                "fontId": font_id, "fontFamily": family,
                "fontVariantId": variant_id(&weight, italic),
                "fontSize": get("size").unwrap_or_else(|| "14".into()),
                "fontWeight": weight,
                "fontStyle": if italic { "italic" } else { "normal" },
                "lineHeight": get("lh").unwrap_or_else(|| "1.2".into()),
                "letterSpacing": get("ls").unwrap_or_else(|| "0".into()),
                "textTransform": transform,
            }));
            self.typos.insert(name.clone(), id);
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn text(
        &mut self,
        n: &Node,
        p: &mut Props,
        (x, y): P,
        size: Option<P>,
        content: &str,
        colors: &[String],
        flags: &[String],
        in_flow: bool,
    ) -> Option<Item> {
        let line = n.line;
        let mut toks: BTreeMap<String, String> = BTreeMap::new();
        let typo = match p.get("typo") {
            Some(spec) => {
                let Some(name) = tokens::reference(&spec) else {
                    self.err(line, format!("typo= takes a typography token, e.g. typo={{typography.h2}}, not '{spec}'"));
                    return None;
                };
                match self.token(name, "typography", line) {
                    Ok(Resolved::Typo(t)) => {
                        let t = t.clone();
                        toks.insert("typography".into(), name.to_string());
                        t
                    }
                    Ok(_) => tokens::Typo::default(),
                    Err(e) => {
                        self.errors.push(e);
                        return None;
                    }
                }
            }
            None => tokens::Typo::default(),
        };
        // A text option's value: its own, or a {token} (also recorded).
        let mut text_token =
            |this: &mut Self, spec: &str, attr: &str| -> Result<Option<Resolved>, ()> {
                let Some(name) = tokens::reference(spec) else {
                    return Ok(None);
                };
                match this.token(name, attr, line) {
                    Ok(v) => {
                        let v = v.clone();
                        toks.insert(attr.into(), name.to_string());
                        Ok(Some(v))
                    }
                    Err(e) => {
                        this.errors.push(e);
                        Err(())
                    }
                }
            };
        let font_size = match p.get("size") {
            Some(s) => match text_token(self, &s, "font-size") {
                Ok(Some(Resolved::Num(v))) if v > 0.0 => v,
                Err(()) => return None,
                _ => match parse_num(&s).filter(|v| *v > 0.0) {
                    Some(v) => v,
                    None => {
                        self.err(line, format!("size must be a positive number, not '{s}'"));
                        return None;
                    }
                },
            },
            None => typo.size.unwrap_or(14.0),
        };
        let family = match p.get("font") {
            Some(f) => match text_token(self, &f, "font-family") {
                Ok(Some(Resolved::Text(v))) => v,
                Err(()) => return None,
                _ => f,
            },
            None => typo.font.clone().unwrap_or_else(|| DEFAULT_FONT.into()),
        };
        if p.get("font").is_some() || typo.font.is_some() {
            self.font_set.insert(line, family.clone());
        } else {
            let styles = n
                .props
                .iter()
                .rev()
                .find(|(k, _)| k == "style")
                .map(|(_, v)| v.clone());
            self.font_default.insert(line, styles);
        }
        let weight = match p.get("weight") {
            Some(w) => match text_token(self, &w, "font-weight") {
                Ok(Some(Resolved::Text(v))) => v,
                Err(()) => return None,
                _ => match weight_value(&w) {
                    Some(v) => v,
                    None => {
                        self.err(
                            line,
                            format!("weight must be 100..900 or a name like bold, not '{w}'"),
                        );
                        return None;
                    }
                },
            },
            None => typo.weight.clone().unwrap_or_else(|| "400".into()),
        };
        let italic = flags.iter().any(|f| f == "italic");
        let mut num_opt =
            |this: &mut Self, p: &mut Props, k: &str, attr: &str, default: f64| -> f64 {
                match p.get(k) {
                    Some(s) => match text_token(this, &s, attr) {
                        Ok(Some(Resolved::Num(v))) => v,
                        Err(()) => default,
                        _ => parse_num(&s).unwrap_or_else(|| {
                            this.err(line, format!("{k} must be a number, not '{s}'"));
                            default
                        }),
                    },
                    None => default,
                }
            };
        let lh = num_opt(self, p, "lh", "line-height", typo.lh.unwrap_or(1.2));
        let ls = num_opt(self, p, "ls", "letter-spacing", typo.ls.unwrap_or(0.0));
        // Changing part of a typography unlinks it in Penpot; the parts that
        // stay as they are keep their own tokens.
        if toks.contains_key("typography") {
            let differs = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() > 1e-9);
            let overridden: Vec<&str> = [
                ("font-size", differs(typo.size, font_size)),
                (
                    "font-family",
                    typo.font.as_ref().is_some_and(|f| *f != family),
                ),
                (
                    "font-weight",
                    typo.weight.as_ref().is_some_and(|w| *w != weight),
                ),
                ("line-height", differs(typo.lh, lh)),
                ("letter-spacing", differs(typo.ls, ls)),
            ]
            .into_iter()
            .filter(|(_, o)| *o)
            .map(|(a, _)| a)
            .collect();
            if !overridden.is_empty() {
                toks.remove("typography");
                for (attr, t) in &typo.refs {
                    if !overridden.contains(&attr.as_str()) {
                        toks.entry(attr.clone()).or_insert_with(|| t.clone());
                    }
                }
            }
        }
        let align = p.get("align").unwrap_or_else(|| "left".into());
        if !["left", "center", "right", "justify"].contains(&align.as_str()) {
            self.err(
                line,
                format!("align must be left, center, right or justify, not '{align}'"),
            );
        }
        let valign = p.get("valign");
        if let Some(v) = &valign
            && !["top", "center", "bottom"].contains(&v.as_str())
        {
            self.err(
                line,
                format!("valign must be top, center or bottom, not '{v}'"),
            );
        }
        let transform = if flags.iter().any(|f| f == "upper") {
            "uppercase"
        } else if flags.iter().any(|f| f == "lower") {
            "lowercase"
        } else if flags.iter().any(|f| f == "capitalize") {
            "capitalize"
        } else {
            match typo.case.as_deref() {
                Some("uppercase") => "uppercase",
                Some("lowercase") => "lowercase",
                Some("capitalize") => "capitalize",
                _ => "none",
            }
        };
        let decoration = if flags.iter().any(|f| f == "underline") {
            "underline"
        } else if flags.iter().any(|f| f == "strike") {
            "line-through"
        } else {
            match typo.decoration.as_deref() {
                Some("underline") => "underline",
                Some("strike-through") => "line-through",
                _ => "none",
            }
        };
        let color = match colors.last() {
            Some(c) => match self.color(c, line) {
                Ok(col) => {
                    if let Some(t) = self.color_token(c, line) {
                        toks.insert("fill".into(), t);
                    }
                    col
                }
                Err(e) => {
                    self.errors.push(e);
                    return None;
                }
            },
            None => Color {
                hex: "#000000".into(),
                opacity: 1.0,
                lib: None,
            },
        };

        let (font_id, font_family) = font_ids(&family);
        let variant = variant_id(&weight, italic);
        let mut attrs = json!({
            "fontId": font_id, "fontFamily": font_family, "fontVariantId": variant,
            "fontSize": crate::geom::fmt_num(font_size), "fontWeight": weight,
            "fontStyle": if italic { "italic" } else { "normal" },
            "lineHeight": crate::geom::fmt_num(lh), "letterSpacing": crate::geom::fmt_num(ls),
            "textTransform": transform, "textDecoration": decoration, "textDirection": "ltr",
            "textAlign": align,
            "fills": [self.color_fill(&color)],
        });
        // Linked to a library typography when a text style sets the font
        // and the line doesn't change it.
        let lib_typo = n
            .props
            .iter()
            .rev()
            .find(|(k, _)| k == "style")
            .and_then(|(_, names)| names.split(',').find_map(|s| self.typos.get(s).cloned()));
        let own_font = n.props.iter().any(|(k, _)| TYPO_KEYS.contains(&k.as_str()))
            || toks.keys().any(|k| k != "fill");
        if let Some(id) = lib_typo.filter(|_| !own_font) {
            attrs["typographyRefId"] = json!(id);
            attrs["typographyRefFile"] = json!(self.file_id);
        }
        let paragraphs: Vec<Value> = content
            .split('\n')
            .enumerate()
            .map(|(i, text)| {
                let mut para = attrs.clone();
                para["type"] = json!("paragraph");
                para["key"] = json!(format!("p{i}"));
                para["children"] = Value::Array(text_runs(text, &attrs));
                para
            })
            .collect();
        let mut root = json!({"type": "root", "children": [{"type": "paragraph-set", "children": paragraphs}]});
        if let Some(v) = &valign {
            root["verticalAlign"] = json!(v);
        }

        let fixed_w = p.get("w");
        let (grow, w, h) = match (size, fixed_w.clone()) {
            (Some(_), Some(_)) => {
                self.err(
                    line,
                    "give either WxH (fixed box) or w= (auto height), not both",
                );
                return None;
            }
            (Some((w, h)), None) => ("fixed", w, h),
            (None, Some(w)) if w == "hug" => ("auto-width", 1.0e6, 0.0),
            (None, Some(w)) if w == "fill" => {
                if !in_flow {
                    self.err(
                        line,
                        "w=fill only works for a shape in a board with layout= (and not 'absolute')",
                    );
                    return None;
                }
                // As wide as it is unwrapped, until the layout says otherwise.
                let (mw, _) = self.measure_text(1.0e6, 0.0, "auto-width", &root)?;
                ("auto-height", mw.max(1.0), 0.0)
            }
            (None, Some(w)) => match parse_num(&w).filter(|v| *v > 0.0) {
                Some(w) => ("auto-height", w, 0.0),
                None => {
                    self.err(
                        line,
                        format!("w must be a positive number, fill or hug, not '{w}'"),
                    );
                    return None;
                }
            },
            (None, None) => ("auto-width", 1.0e6, 0.0),
        };
        if align != "left" && n.props.iter().any(|(k, _)| k == "align") {
            let noop = grow == "auto-width" && !content.contains('\n');
            let entry = self
                .align_noop
                .entry(line)
                .or_insert(Some((align.clone(), in_flow)));
            if !noop {
                *entry = None;
            }
        }
        let (w, h) = self.measure_text(w, h, grow, &root)?;
        let mut it = Item::new(
            n,
            Body::Text {
                content: root,
                grow,
            },
        );
        (it.x, it.y, it.w, it.h) = (x, y, w, h);
        it.tokens = toks;
        (it.flow.w, it.flow.h) = match grow {
            "auto-width" => (Sizing::Hug, Sizing::Hug),
            "auto-height" if fixed_w.as_deref() == Some("fill") => (Sizing::Fill, Sizing::Hug),
            "auto-height" => (Sizing::Fix, Sizing::Hug),
            _ => (Sizing::Fix, Sizing::Fix),
        };
        Some(it)
    }
}

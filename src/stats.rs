//! `kaku stats`: how a drawing is built, in counts. The things that make a
//! design easy to change: colours that come from tokens or the palette
//! rather than hex values written out, components and their copies,
//! variants, boards that lay out their contents, texts that take a style
//! or a typography, and the pages and boards there are.
//!
//! The counts are of the `.kaku` source as written (a `style` is counted
//! once, where it is defined, not on every shape that uses it); the sizes
//! of the boards are those of the compiled drawing.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};
use serde::Serialize;

use crate::diag::Diag;
use crate::document::Document;
use crate::kaku::tokens::{self, Resolved};
use crate::kaku::{self, Arg, Doc, Kind, Node};
use crate::open::{self, Input};

/// How a drawing is built.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Stats {
    /// The drawing, as findings name it.
    pub file: String,
    /// The files it imports (and those they import), whose definitions the
    /// counts include.
    pub imports: Vec<String>,
    pub shapes: Shapes,
    /// Layers in the compiled drawing: copies, repeats and variants
    /// included.
    pub layers: usize,
    pub colours: Colours,
    /// The palette: name -> colour as written.
    pub palette: BTreeMap<String, String>,
    /// `style` definitions.
    pub styles: usize,
    pub tokens: TokenStats,
    pub components: Components,
    pub layout: Layout,
    pub texts: Texts,
    pub pages: Vec<PageStats>,
}

/// Shape lines, by keyword (`variant` lines are counted with the
/// components).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Shapes {
    pub total: usize,
    pub by_kind: BTreeMap<String, usize>,
}

/// The colours written as fills, strokes and text colours (on shapes,
/// styles, variants and the overrides of copies), by where they come from.
/// Each stop of a gradient counts as one.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Colours {
    pub total: usize,
    /// `{token}` references.
    pub token: usize,
    /// Palette names (library colours).
    pub palette: usize,
    /// Hex values, `white` and `black`.
    pub literal: usize,
    /// `token / total`, to three decimals; `None` without colours.
    pub token_share: Option<f64>,
    /// The literal colours, each once, as `#RRGGBB` (or `#RRGGBBAA`).
    pub literals: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TokenStats {
    pub total: usize,
    /// Token definitions by type (`color`, `spacing`...), over all sets.
    pub by_type: BTreeMap<String, usize>,
    pub sets: Vec<String>,
    /// Theme names as `--theme` takes them (`Group/Name`).
    pub themes: Vec<String>,
    /// The theme applied when none is chosen.
    pub active_theme: Option<String>,
    /// Every value a colour token takes in some theme, each once, as
    /// `#RRGGBB` (or `#RRGGBBAA`).
    pub colour_values: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Components {
    pub defined: usize,
    /// `use` lines.
    pub uses: usize,
    /// The copies those lines make (`repeat=N` makes N).
    pub copies: usize,
    pub list: Vec<ComponentStats>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ComponentStats {
    pub name: String,
    pub uses: usize,
    pub copies: usize,
    /// Its variant lines (0 for a component without variants).
    pub variants: usize,
    pub properties: Vec<Property>,
}

/// A variant property and its values, in the order the variants give them.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Property {
    pub name: String,
    pub values: Vec<String>,
}

/// How shapes are placed.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Layout {
    /// Boards and components.
    pub containers: usize,
    /// Those with `layout=` (on their line or in a style).
    pub with_layout: usize,
    pub without_layout: usize,
    /// Shapes in a layout, placed by it.
    pub in_flow: usize,
    /// Shapes in a layout that place themselves (`absolute`).
    pub absolute: usize,
    /// Shapes outside layouts, placed by their coordinates (groups, which
    /// have none, are not counted).
    pub positioned: usize,
}

/// Texts by where their font settings come from.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Texts {
    pub total: usize,
    /// A `style=` or `typo=`, and no font options of their own.
    pub styled: usize,
    /// A style or typography, and font options of their own on top.
    pub mixed: usize,
    /// Only font options of their own (`size= font= weight= lh= ls=`).
    pub inline: usize,
    /// Neither: the default font and size.
    pub default: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PageStats {
    pub name: String,
    /// Every shape at its top level is a component: a component library.
    pub library: bool,
    pub boards: Vec<BoardStats>,
}

/// A board at the top level of a page, with its box on the page.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct BoardStats {
    pub name: String,
    /// `board`, or `component` (also for a component's set of variants).
    pub kind: &'static str,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The stats of a .kaku drawing, or the errors that stop it compiling.
/// Font warnings go to `warn`.
pub fn stats_file(
    input: &Input,
    opts: &open::Options,
    warn: &mut dyn FnMut(&str),
) -> Result<std::result::Result<Stats, Vec<Diag>>> {
    if !input.is_kaku() {
        bail!(
            "stats reads .kaku drawings, and {} is not one",
            input.label()
        );
    }
    let ast = match input.load()? {
        Ok(d) => d,
        Err(e) => return Ok(Err(e)),
    };
    let drawing = match open::compile(input, opts, warn)? {
        Ok(d) => d,
        Err(e) => return Ok(Err(e)),
    };
    let (opened, _) = drawing.open();
    Ok(Ok(stats(&input.label(), &ast, &opened.doc)?))
}

/// The stats of a drawing: `ast` is its source, parsed, and `doc` the same
/// drawing compiled.
pub fn stats(file: &str, ast: &Doc, doc: &Document) -> Result<Stats> {
    let mut s = Stats {
        file: file.to_string(),
        imports: ast.sources.files().map(String::from).collect(),
        styles: ast.styles.len(),
        palette: ast
            .palette
            .iter()
            .map(|(k, (v, _))| (k.clone(), v.clone()))
            .collect(),
        ..Stats::default()
    };
    let mut w = Walker {
        ast,
        colours: Colours::default(),
        literals: BTreeSet::new(),
    };
    for style in ast.styles.values() {
        w.words(&style.args);
        w.paint_props(&style.props);
    }
    let comps: Vec<&Node> = ast
        .pages
        .iter()
        .flat_map(|p| &p.nodes)
        .filter(|n| n.kind == Kind::Component)
        .collect();
    let mut list: Vec<ComponentStats> = comps
        .iter()
        .map(|c| {
            let set = kaku::component_variants(c);
            let properties = set
                .map(|set| {
                    set.props
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            let mut values: Vec<String> = Vec::new();
                            for row in &set.values {
                                if !values.contains(&row[i]) {
                                    values.push(row[i].clone());
                                }
                            }
                            Property {
                                name: p.clone(),
                                values,
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            ComponentStats {
                name: c.name.clone(),
                variants: c.variants.len(),
                properties,
                ..ComponentStats::default()
            }
        })
        .collect();
    for page in &ast.pages {
        for n in &page.nodes {
            w.node(n, None, &mut s, &mut list);
        }
    }
    s.colours = w.colours;
    s.colours.literals = w.literals.into_iter().collect();
    s.colours.token_share = (s.colours.total > 0)
        .then(|| (s.colours.token as f64 / s.colours.total as f64 * 1000.0).round() / 1000.0);
    s.components.defined = list.len();
    s.components.list = list;
    s.layout.without_layout = s.layout.containers - s.layout.with_layout;
    s.shapes.total = s.shapes.by_kind.values().sum();
    s.tokens = token_stats(ast);

    for info in doc.pages() {
        let page = doc.load_page(info)?;
        s.layers += page.objects.values().filter(|o| !o.is_root()).count();
        let roots = page.root_shapes();
        let boards: Vec<BoardStats> = roots
            .iter()
            .filter(|r| r.is_frame())
            .map(|r| {
                let b = r.selrect();
                BoardStats {
                    name: r.name.clone(),
                    kind: if r.main_instance || r.is_variant_container {
                        "component"
                    } else {
                        "board"
                    },
                    x: round2(b.x),
                    y: round2(b.y),
                    w: round2(b.width),
                    h: round2(b.height),
                }
            })
            .collect();
        s.pages.push(PageStats {
            name: info.name.clone(),
            library: !boards.is_empty()
                && boards.len() == roots.len()
                && boards.iter().all(|b| b.kind == "component"),
            boards,
        });
    }
    Ok(s)
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn token_stats(ast: &Doc) -> TokenStats {
    let mut t = TokenStats {
        sets: ast.token_sets.iter().map(|s| s.name.clone()).collect(),
        ..TokenStats::default()
    };
    for def in ast.token_sets.iter().flat_map(|s| &s.tokens) {
        t.total += 1;
        *t.by_type.entry(def.ty.keyword.to_string()).or_default() += 1;
    }
    (t.themes, t.active_theme) = tokens::theme_names(&ast.themes);
    let picks: Vec<Vec<String>> = if t.themes.is_empty() {
        vec![Vec::new()]
    } else {
        t.themes.iter().map(|n| vec![n.clone()]).collect()
    };
    let mut values = BTreeSet::new();
    for pick in picks {
        let (resolved, _) = tokens::resolve(&ast.token_sets, &ast.themes, &pick);
        for (_, v) in resolved.map.values() {
            if let Resolved::Color(hex, alpha) = v {
                values.insert(with_alpha(hex, *alpha));
            }
        }
    }
    t.colour_values = values.into_iter().collect();
    t
}

/// `#RRGGBB`, with the alpha as two more digits when it isn't opaque.
fn with_alpha(hex: &str, alpha: f64) -> String {
    let hex = hex.to_ascii_uppercase();
    if alpha < 1.0 {
        format!("{hex}{:02X}", (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
    } else {
        hex
    }
}

/// A hex colour as written, in full and in capitals: `#fff` -> `#FFFFFF`.
fn full_hex(spec: &str) -> String {
    let h = spec.trim_start_matches('#').to_ascii_uppercase();
    let h: String = match h.len() {
        3 | 4 => h.chars().flat_map(|c| [c, c]).collect(),
        _ => h,
    };
    match h.strip_suffix("FF").filter(|_| h.len() == 8) {
        Some(opaque) => format!("#{opaque}"),
        None => format!("#{h}"),
    }
}

/// The text options that set a font.
const FONT_KEYS: &[&str] = &["size", "font", "weight", "lh", "ls"];

/// Options of a copy that aren't overrides of the shapes in it.
const USE_KEYS: &[&str] = &[
    "name",
    "repeat",
    "hide",
    "w",
    "h",
    "align-self",
    "justify-self",
    "col",
    "row",
    "span",
];

struct Walker<'a> {
    ast: &'a Doc,
    colours: Colours,
    literals: BTreeSet<String>,
}

impl Walker<'_> {
    /// Count the colours in `spec`; false when it is no colour.
    fn colour(&mut self, spec: &str) -> bool {
        let spec = spec.trim();
        if let Some(inner) = ["linear(", "radial("]
            .iter()
            .find_map(|p| spec.strip_prefix(p))
            .and_then(|s| s.strip_suffix(')'))
        {
            let mut any = false;
            for part in inner.split(',') {
                any |= self.colour(part);
            }
            return any;
        }
        let base = spec.split('@').next().unwrap_or(spec);
        let c = &mut self.colours;
        if tokens::reference(base).is_some() {
            c.token += 1;
        } else if base.starts_with('#') {
            c.literal += 1;
            self.literals.insert(full_hex(base));
        } else if self.ast.palette.contains_key(base) {
            c.palette += 1;
        } else if base == "white" || base == "black" {
            c.literal += 1;
            self.literals.insert(if base == "white" {
                "#FFFFFF".into()
            } else {
                "#000000".into()
            });
        } else {
            return false;
        }
        c.total += 1;
        true
    }

    /// Colours written as bare words (fills, a text's colour); flags are
    /// no colours and count as nothing.
    fn words(&mut self, args: &[Arg]) {
        for a in args {
            if let Arg::Word(w) = a {
                self.colour(w);
            }
        }
    }

    /// `fill=`, `color=` and the colour of `stroke=`.
    fn paint_props(&mut self, props: &[(String, String)]) {
        for (k, v) in props {
            match k.as_str() {
                "fill" | "color" => {
                    self.colour(v);
                }
                "stroke" => {
                    self.colour(v.split('/').next().unwrap_or(v));
                }
                _ => {}
            }
        }
    }

    /// Overrides of the shapes in a copy, or a variant's changes to them:
    /// `Shape=colour`, `Shape.color=` and `Shape.fill=`. `skip` says which
    /// keys are something else.
    fn overrides(&mut self, props: &[(String, String)], skip: &dyn Fn(&str) -> bool) {
        for (k, v) in props {
            if skip(k) {
                continue;
            }
            match k.split_once('.') {
                Some((_, "color" | "fill")) => {
                    self.colour(v);
                }
                Some(_) => {}
                // A text's new content, an image, or a colour.
                None => {
                    self.colour(v);
                }
            }
        }
    }

    /// An option of `n`: its own, or else from its styles.
    fn opt<'n>(&'n self, n: &'n Node, key: &str) -> Option<&'n str> {
        if let Some((_, v)) = n.props.iter().rev().find(|(k, _)| k == key) {
            return Some(v);
        }
        let (_, styles) = n.props.iter().rev().find(|(k, _)| k == "style")?;
        styles
            .split(',')
            .filter_map(|s| self.ast.styles.get(s))
            .flat_map(|s| s.props.iter().rev())
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Whether `n` has the flag `w`, itself or from its styles.
    fn flag(&self, n: &Node, w: &str) -> bool {
        let is = |a: &Arg| matches!(a, Arg::Word(x) if x == w);
        n.args.iter().any(is)
            || self.opt(n, "style").is_some_and(|names| {
                names
                    .split(',')
                    .filter_map(|s| self.ast.styles.get(s))
                    .any(|s| s.args.iter().any(is))
            })
    }

    /// `parent_layout`: `None` at the top level of a page, else whether the
    /// board `n` is in lays out its contents.
    fn node(
        &mut self,
        n: &Node,
        parent_layout: Option<bool>,
        s: &mut Stats,
        comps: &mut [ComponentStats],
    ) {
        *s.shapes.by_kind.entry(n.kind.keyword().into()).or_default() += 1;
        match parent_layout {
            None => {}
            Some(true) if self.flag(n, "absolute") => s.layout.absolute += 1,
            Some(true) => s.layout.in_flow += 1,
            Some(false) if n.kind == Kind::Group => {}
            Some(false) => s.layout.positioned += 1,
        }
        let has_layout = self.opt(n, "layout").is_some();
        if matches!(n.kind, Kind::Board | Kind::Component) {
            s.layout.containers += 1;
            if has_layout {
                s.layout.with_layout += 1;
            }
        }
        match n.kind {
            Kind::Use => {
                let copies = n
                    .props
                    .iter()
                    .rev()
                    .find(|(k, _)| k == "repeat")
                    .and_then(|(_, v)| v.split(',').next()?.trim().parse::<usize>().ok())
                    .unwrap_or(1);
                s.components.uses += 1;
                s.components.copies += copies;
                let comp = comps.iter_mut().find(|c| c.name == n.name);
                let props: Vec<String> = comp
                    .as_ref()
                    .map(|c| c.properties.iter().map(|p| p.name.clone()).collect())
                    .unwrap_or_default();
                if let Some(c) = comp {
                    c.uses += 1;
                    c.copies += copies;
                }
                self.overrides(&n.props, &|k| {
                    USE_KEYS.contains(&k) || props.iter().any(|p| p == k)
                });
            }
            _ => {
                self.words(&n.args);
                self.paint_props(&n.props);
            }
        }
        if n.kind == Kind::Text {
            s.texts.total += 1;
            let own = |k: &str| n.props.iter().any(|(key, _)| key == k);
            let styled = own("style") || own("typo");
            let inline = FONT_KEYS.iter().any(|k| own(k));
            match (styled, inline) {
                (true, false) => s.texts.styled += 1,
                (true, true) => s.texts.mixed += 1,
                (false, true) => s.texts.inline += 1,
                (false, false) => s.texts.default += 1,
            }
        }
        if n.kind == Kind::Component {
            let props: Vec<String> = comps
                .iter()
                .find(|c| c.name == n.name)
                .map(|c| c.properties.iter().map(|p| p.name.clone()).collect())
                .unwrap_or_default();
            for v in &n.variants {
                self.words(&v.args);
                self.paint_props(&v.props);
                self.overrides(&v.props, &|k| {
                    matches!(k, "fill" | "color" | "stroke") || props.iter().any(|p| p == k)
                });
            }
        }
        // A group's shapes are placed by their coordinates, also when the
        // group is in a layout.
        let inner = n.kind != Kind::Group && has_layout;
        for c in &n.children {
            self.node(c, Some(inner), s, comps);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats_of(src: &str) -> Stats {
        let input = Input::bytes(src.as_bytes().to_vec(), Some("t.kaku".into()));
        let opts = open::Options::default();
        stats_file(&input, &opts, &mut |_| {})
            .unwrap()
            .unwrap_or_else(|d| panic!("{d:?}"))
    }

    #[test]
    fn colours_by_where_they_come_from() {
        let s = stats_of(
            "palette ink=#222222\n\
             tokens Base\n  color color bg=#FFFFFF red=#D02425\n\
             style title size=18 ink\n\
             board B 200x100 {color.bg}\n\
             \x20 rect R 0,0 10x10 #fff stroke={color.red}/2\n\
             \x20 rect G 20,0 10x10 fill=linear(#000,ink,90)\n\
             \x20 text T 40,0 \"Hi\" style=title\n\
             \x20 rect N 60,0 10x10 none hidden\n",
        );
        let c = &s.colours;
        // bg, red; ink (style), ink (gradient); #fff, #000.
        assert_eq!((c.token, c.palette, c.literal, c.total), (2, 2, 2, 6));
        assert_eq!(c.token_share, Some(0.333));
        assert_eq!(c.literals, ["#000000", "#FFFFFF"]);
        assert_eq!(s.palette["ink"], "#222222");
        assert_eq!(s.styles, 1);
        assert_eq!(s.tokens.colour_values, ["#D02425", "#FFFFFF"]);
    }

    #[test]
    fn components_variants_and_copies() {
        let s = stats_of(
            "component Button 100x40 #0055CC\n\
             \x20 variant Kind=Primary Size=M\n\
             \x20 variant Kind=Secondary Size=M fill=white\n\
             \x20 variant Kind=Primary Size=S w=80\n\
             \x20 text Label 0,0 100x40 \"Go\" white\n\
             component Card 200x100 white\n\
             \x20 use Button 10,10 Kind=Secondary Label.color=#111111\n\
             board Home 400x300\n\
             \x20 use Card 0,0 repeat=3,0,110\n\
             \x20 use Button 250,10 Label=\"Next\"\n",
        );
        let c = &s.components;
        assert_eq!((c.defined, c.uses, c.copies), (2, 3, 5));
        let b = &c.list[0];
        assert_eq!(
            (b.name.as_str(), b.uses, b.copies, b.variants),
            ("Button", 2, 2, 3)
        );
        assert_eq!(
            b.properties,
            [
                Property {
                    name: "Kind".into(),
                    values: vec!["Primary".into(), "Secondary".into()]
                },
                Property {
                    name: "Size".into(),
                    values: vec!["M".into(), "S".into()]
                }
            ]
        );
        assert_eq!((c.list[1].uses, c.list[1].copies), (1, 3));
        // #0055CC, white (variant), white (label), white (card), #111111 (override).
        assert_eq!((s.colours.literal, s.colours.total), (5, 5));
        let pages = &s.pages;
        assert_eq!(pages.len(), 1);
        assert!(!pages[0].library);
        let kinds: Vec<(&str, &str)> = pages[0]
            .boards
            .iter()
            .map(|b| (b.name.as_str(), b.kind))
            .collect();
        assert_eq!(
            kinds,
            [
                ("Button", "component"),
                ("Card", "component"),
                ("Home", "board")
            ]
        );
        let home = &pages[0].boards[2];
        assert_eq!((home.w, home.h), (400.0, 300.0));
        // Boards without a position are placed left to right, 100 apart.
        assert!(home.x > pages[0].boards[1].x + pages[0].boards[1].w);
    }

    #[test]
    fn layouts_texts_and_pages() {
        let s = stats_of(
            "style body size=14\n\
             page Screens\n\
             board Home w=390 h=hug layout=column gap=8 padding=16\n\
             \x20 text A \"One\" style=body\n\
             \x20 text B \"Two\" style=body weight=700\n\
             \x20 text C \"Three\" size=20\n\
             \x20 rect Badge 4,4 20x20 absolute\n\
             \x20 group G\n\
             \x20   rect R 0,0 10x10\n\
             board Plain 100x100\n\
             \x20 text D 0,0 \"Four\"\n\
             page Library\n\
             component Chip 60x24\n",
        );
        let l = &s.layout;
        assert_eq!((l.containers, l.with_layout, l.without_layout), (3, 1, 2));
        // A, B, C and G in Home's flow; R and D placed by X,Y.
        assert_eq!((l.in_flow, l.absolute, l.positioned), (4, 1, 2));
        let t = &s.texts;
        assert_eq!(
            (t.total, t.styled, t.mixed, t.inline, t.default),
            (4, 1, 1, 1, 1)
        );
        assert_eq!(s.shapes.by_kind["text"], 4);
        assert_eq!(s.shapes.total, 10);
        let names: Vec<(&str, bool)> = s
            .pages
            .iter()
            .map(|p| (p.name.as_str(), p.library))
            .collect();
        assert_eq!(names, [("Screens", false), ("Library", true)]);
        assert_eq!(s.pages[0].boards[0].w, 390.0);
    }

    #[test]
    fn themes_and_token_types() {
        let s = stats_of(
            "tokens Base\n  spacing space s=4 m=8\n  color color brand=#0B5FFF\n\
             tokens Light\n  color color bg=#FFFFFF\n\
             tokens Dark\n  color color bg=#000000\n\
             theme Mode/Light sets=Base,Light\n\
             theme Mode/Dark sets=Base,Dark\n\
             board B 10x10 {color.bg}\n",
        );
        let t = &s.tokens;
        // Definitions: bg is defined in two sets.
        assert_eq!(t.total, 5);
        assert_eq!(t.by_type["spacing"], 2);
        assert_eq!(t.by_type["color"], 3);
        assert_eq!(t.sets, ["Base", "Light", "Dark"]);
        assert_eq!(t.themes, ["Mode/Light", "Mode/Dark"]);
        assert_eq!(t.active_theme.as_deref(), Some("Mode/Light"));
        assert_eq!(t.colour_values, ["#000000", "#0B5FFF", "#FFFFFF"]);
    }

    #[test]
    fn only_kaku_drawings() {
        let input = Input::file(std::path::Path::new("design.penpot"));
        assert!(stats_file(&input, &open::Options::default(), &mut |_| {}).is_err());
        let input = Input::bytes(b"rect".to_vec(), Some("t.kaku".into()));
        assert!(
            stats_file(&input, &open::Options::default(), &mut |_| {})
                .unwrap()
                .is_err()
        );
    }
}

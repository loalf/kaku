//! Turning lexed lines into a document tree (pages, palette, styles, shapes).

use std::collections::HashMap;

use super::import::Sources;
use super::lex::{self, Tok};
use super::notes::{self, Annotation};
use super::tokens::{self, TValue, ThemeDef, TokenDef, TokenSet};
use crate::diag::Diag;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Board,
    Group,
    Rect,
    Ellipse,
    Circle,
    Path,
    Line,
    Poly,
    Text,
    Image,
    /// A main component: a board others can place copies of.
    Component,
    /// A copy of a component.
    Use,
}

impl Kind {
    fn from_keyword(k: &str) -> Option<Kind> {
        Some(match k {
            "board" => Kind::Board,
            "group" => Kind::Group,
            "rect" => Kind::Rect,
            "ellipse" => Kind::Ellipse,
            "circle" => Kind::Circle,
            "path" => Kind::Path,
            "line" => Kind::Line,
            "poly" => Kind::Poly,
            "text" => Kind::Text,
            "image" => Kind::Image,
            "component" => Kind::Component,
            "use" => Kind::Use,
            _ => return None,
        })
    }

    pub fn keyword(self) -> &'static str {
        match self {
            Kind::Board => "board",
            Kind::Group => "group",
            Kind::Rect => "rect",
            Kind::Ellipse => "ellipse",
            Kind::Circle => "circle",
            Kind::Path => "path",
            Kind::Line => "line",
            Kind::Poly => "poly",
            Kind::Text => "text",
            Kind::Image => "image",
            Kind::Component => "component",
            Kind::Use => "use",
        }
    }

    pub fn is_container(self) -> bool {
        matches!(self, Kind::Board | Kind::Group | Kind::Component)
    }
}

/// A positional argument after the shape name.
#[derive(Debug, Clone, PartialEq)]
pub enum Arg {
    Point(f64, f64),
    Size(f64, f64),
    Num(f64),
    Str(String),
    Word(String),
}

fn num(s: &str) -> Option<f64> {
    let v: f64 = s.parse().ok()?;
    v.is_finite().then_some(v)
}

pub fn classify(word: &str) -> Arg {
    if let Some(v) = num(word) {
        return Arg::Num(v);
    }
    if let Some((a, b)) = word.split_once(',')
        && let (Some(a), Some(b)) = (num(a), num(b))
    {
        return Arg::Point(a, b);
    }
    if let Some((a, b)) = word.split_once('x')
        && let (Some(a), Some(b)) = (num(a), num(b))
    {
        return Arg::Size(a, b);
    }
    Arg::Word(word.to_string())
}

#[derive(Debug, Clone)]
pub struct Node {
    pub kind: Kind,
    pub name: String,
    pub line: usize,
    pub args: Vec<Arg>,
    pub props: Vec<(String, String)>,
    pub children: Vec<Node>,
    /// A component's `variant` lines.
    pub variants: Vec<VariantDef>,
    /// The `note`, `on` and `when` lines under the shape.
    pub notes: Vec<Annotation>,
    /// `start="Flow"` on a top-level board: a flow starts there.
    pub start: Option<String>,
}

/// A `variant` line: property values, and what the variant changes.
#[derive(Debug, Clone)]
pub struct VariantDef {
    pub line: usize,
    pub args: Vec<Arg>,
    pub props: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct Style {
    pub args: Vec<Arg>,
    pub props: Vec<(String, String)>,
    pub line: usize,
}

/// An `import` line: the file it names, as written.
#[derive(Debug, Clone)]
pub struct Import {
    pub path: String,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct PageDef {
    pub name: String,
    pub line: usize,
    pub background: Option<String>,
    pub nodes: Vec<Node>,
    /// `note` lines at the top level: about the page.
    pub notes: Vec<Annotation>,
}

#[derive(Debug, Clone, Default)]
pub struct Doc {
    pub file_name: Option<String>,
    /// name -> colour spec (`#hex` or `#hex@opacity`)
    pub palette: HashMap<String, (String, usize)>,
    pub styles: HashMap<String, Style>,
    pub pages: Vec<PageDef>,
    /// Design tokens, in set order, and the themes that combine sets.
    pub token_sets: Vec<TokenSet>,
    pub themes: Vec<ThemeDef>,
    /// The files the drawing imports, in order.
    pub imports: Vec<Import>,
    /// The imported files the drawing's lines come from, once
    /// [`super::load`] has read them.
    pub sources: Sources,
}

fn split_args(toks: &[Tok]) -> (Vec<Arg>, Vec<(String, String)>) {
    let mut args = Vec::new();
    let mut props = Vec::new();
    for t in toks {
        match t {
            Tok::Word(w) => args.push(classify(w)),
            Tok::Str(s) => args.push(Arg::Str(s.clone())),
            Tok::Kv(k, v) => props.push((k.clone(), v.clone())),
        }
    }
    (args, props)
}

fn name_tok(t: Option<&Tok>) -> Option<String> {
    match t? {
        Tok::Str(s) if !s.is_empty() => Some(s.clone()),
        Tok::Word(w) if matches!(classify(w), Arg::Word(_)) => Some(w.clone()),
        _ => None,
    }
}

struct Builder {
    doc: Doc,
    errors: Vec<Diag>,
    /// Open containers, innermost last: (indent, node).
    stack: Vec<(usize, Node)>,
    /// Inside a `tokens` block: indented lines define tokens of the last set.
    in_tokens: bool,
    /// Indentation of the last `variant` line, until a line at most as
    /// indented: lines indented under it are an error.
    variant_indent: Option<usize>,
}

impl Builder {
    fn page(&mut self) -> &mut PageDef {
        if self.doc.pages.is_empty() {
            self.doc.pages.push(PageDef {
                name: "Page 1".into(),
                line: 0,
                background: None,
                nodes: Vec::new(),
                notes: Vec::new(),
            });
        }
        self.doc.pages.last_mut().unwrap()
    }

    /// Close open nodes whose indent is >= `indent`.
    fn close_to(&mut self, indent: usize) {
        while self.stack.last().is_some_and(|(i, _)| *i >= indent) {
            let (_, node) = self.stack.pop().unwrap();
            match self.stack.last_mut() {
                Some((_, parent)) => parent.children.push(node),
                None => self.page().nodes.push(node),
            }
        }
    }

    fn statement(&mut self, l: &lex::Line) {
        let Tok::Word(keyword) = &l.toks[0] else {
            self.errors.push(Diag::error(
                l.line,
                "a line must start with a keyword (board, component, variant, use, group, rect, ellipse, circle, path, line, poly, text, image, note, on, when, palette, style, tokens, theme, page, file, import)",
            ));
            return;
        };
        let rest = &l.toks[1..];
        if l.indent == 0 {
            self.in_tokens = false;
        } else if self.in_tokens {
            self.token_line(l.line, keyword, rest);
            return;
        }
        match self.variant_indent {
            Some(v) if l.indent > v => {
                let msg = if notes::is_keyword(keyword) {
                    "a 'variant' line has nothing under it: write note, on and when lines under the component, at the level of its variant lines"
                } else {
                    "a 'variant' line has no shapes under it: indent the component's shapes at the level of its variant lines"
                };
                self.errors.push(Diag::error(l.line, msg));
                return;
            }
            Some(_) => self.variant_indent = None,
            None => {}
        }
        if keyword == "variant" {
            self.variant(l.line, l.indent, rest);
            return;
        }
        if notes::is_keyword(keyword) {
            self.annotation(l.line, l.indent, keyword, rest);
            return;
        }
        let top_level = matches!(
            keyword.as_str(),
            "file" | "page" | "palette" | "style" | "tokens" | "theme" | "import"
        );
        if top_level && l.indent > 0 {
            self.errors.push(Diag::error(
                l.line,
                format!("'{keyword}' must not be indented"),
            ));
            return;
        }
        match keyword.as_str() {
            "file" => match name_tok(rest.first()) {
                Some(n) => self.doc.file_name = Some(n),
                None => self.errors.push(Diag::error(l.line, "file needs a name")),
            },
            "import" => {
                self.close_to(0);
                match (name_tok(rest.first()), rest.len()) {
                    (Some(path), 1) => self.doc.imports.push(Import {
                        path,
                        line: l.line,
                    }),
                    _ => self.errors.push(Diag::error(
                        l.line,
                        "usage: import \"FILE.kaku\" (one file per line, quoted if its path has spaces)",
                    )),
                }
            }
            "page" => {
                self.close_to(0);
                let Some(name) = name_tok(rest.first()) else {
                    self.errors.push(Diag::error(l.line, "page needs a name"));
                    return;
                };
                let (_, props) = split_args(&rest[1..]);
                let mut background = None;
                for (k, v) in props {
                    match k.as_str() {
                        "bg" => background = Some(v),
                        _ => self
                            .errors
                            .push(Diag::error(l.line, format!("page doesn't take '{k}='"))),
                    }
                }
                self.doc.pages.push(PageDef {
                    name,
                    line: l.line,
                    background,
                    nodes: Vec::new(),
                    notes: Vec::new(),
                });
            }
            "palette" => {
                for t in rest {
                    match t {
                        Tok::Kv(k, _) if k.contains(char::is_whitespace) => {
                            self.errors.push(Diag::error(
                                l.line,
                                format!("palette names are one word, as shapes use them: '{k}' has a space"),
                            ))
                        }
                        Tok::Kv(k, v) => {
                            self.doc.palette.insert(k.clone(), (v.clone(), l.line));
                        }
                        _ => self.errors.push(Diag::error(
                            l.line,
                            "palette entries are name=#hex, e.g. palette pot=#E4572E",
                        )),
                    }
                }
            }
            "tokens" => {
                self.close_to(0);
                let Some(name) = name_tok(rest.first()) else {
                    self.errors.push(Diag::error(
                        l.line,
                        "tokens needs a set name, e.g. 'tokens Base'",
                    ));
                    return;
                };
                if rest.len() > 1 {
                    self.errors.push(Diag::error(
                        l.line,
                        "put the tokens on indented lines under 'tokens NAME'",
                    ));
                }
                if self.doc.token_sets.iter().any(|s| s.name == name) {
                    self.errors.push(Diag::error(
                        l.line,
                        format!("token set '{name}' is defined twice"),
                    ));
                }
                self.doc.token_sets.push(TokenSet {
                    name,
                    line: l.line,
                    tokens: Vec::new(),
                });
                self.in_tokens = true;
            }
            "theme" => {
                let Some(name) = name_tok(rest.first()) else {
                    self.errors.push(Diag::error(
                        l.line,
                        "theme needs a name, e.g. 'theme Dark sets=Base,Dark'",
                    ));
                    return;
                };
                let (group, name) = match name.rsplit_once('/') {
                    Some((g, n)) => (g.trim().to_string(), n.trim().to_string()),
                    None => (String::new(), name),
                };
                let mut sets = Vec::new();
                let mut active = false;
                for t in &rest[1..] {
                    match t {
                        Tok::Kv(k, v) if k == "sets" => {
                            sets = v
                                .split(',')
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect();
                        }
                        Tok::Word(w) if w == "active" => active = true,
                        _ => self.errors.push(Diag::error(
                            l.line,
                            "usage: theme [GROUP/]NAME sets=SET,SET [active]",
                        )),
                    }
                }
                if sets.is_empty() {
                    self.errors
                        .push(Diag::error(l.line, "theme needs sets=SET,SET"));
                }
                self.doc.themes.push(ThemeDef {
                    group,
                    name,
                    sets,
                    active,
                    line: l.line,
                });
            }
            "style" => {
                let Some(name) = name_tok(rest.first()) else {
                    self.errors.push(Diag::error(l.line, "style needs a name"));
                    return;
                };
                let (args, props) = split_args(&rest[1..]);
                self.doc.styles.insert(
                    name,
                    Style {
                        args,
                        props,
                        line: l.line,
                    },
                );
            }
            kw => {
                let Some(kind) = Kind::from_keyword(kw) else {
                    self.errors
                        .push(Diag::error(l.line, format!("unknown keyword '{kw}'")));
                    return;
                };
                let Some(name) = name_tok(rest.first()) else {
                    self.errors.push(Diag::error(
                        l.line,
                        format!("{kw} needs a name first, e.g. '{kw} Body ...' (quote names with spaces)"),
                    ));
                    return;
                };
                let (args, mut props) = split_args(&rest[1..]);
                let mut start = None;
                if kind == Kind::Board
                    && let Some(i) = props.iter().position(|(k, _)| k == "start")
                {
                    let (_, flow) = props.remove(i);
                    if l.indent > 0 {
                        self.errors.push(Diag::error(
                            l.line,
                            "start= goes on a top-level board: a screen a flow starts on",
                        ));
                    } else if flow.trim().is_empty() {
                        self.errors.push(Diag::error(
                            l.line,
                            "start= needs the flow's name, e.g. start=\"Sign up\"",
                        ));
                    } else {
                        start = Some(flow);
                    }
                }
                if kind == Kind::Component && l.indent > 0 {
                    self.errors.push(Diag::error(
                        l.line,
                        "'component' must not be indented (define components at the top level, then place copies with 'use')",
                    ));
                    return;
                }
                self.close_to(l.indent);
                if let Some((_, parent)) = self.stack.last()
                    && !parent.kind.is_container()
                {
                    self.errors.push(Diag::error(
                        l.line,
                        format!(
                            "'{}' is indented under {} '{}', but only board, component and group can contain shapes",
                            name,
                            parent.kind.keyword(),
                            parent.name
                        ),
                    ));
                    return;
                }
                self.stack.push((
                    l.indent,
                    Node {
                        kind,
                        name,
                        line: l.line,
                        args,
                        props,
                        children: Vec::new(),
                        variants: Vec::new(),
                        notes: Vec::new(),
                        start,
                    },
                ));
            }
        }
    }

    /// A `note`, `on` or `when` line: about the shape it is under, or at
    /// the top level (only `note`), about the page.
    fn annotation(&mut self, line: usize, indent: usize, keyword: &str, rest: &[Tok]) {
        let a = match notes::parse(keyword, rest, line) {
            Ok(a) => a,
            Err(e) => {
                self.errors.push(e);
                return;
            }
        };
        self.close_to(indent);
        match self.stack.last_mut() {
            Some((_, parent)) => parent.notes.push(a),
            None if indent > 0 => self.errors.push(Diag::error(
                line,
                format!("'{keyword}' is indented, but not under a shape"),
            )),
            None if keyword != "note" => self.errors.push(Diag::error(
                line,
                format!("'{keyword}' goes under the shape it is about, indented"),
            )),
            None if a.path.is_some() => self.errors.push(Diag::error(
                line,
                "a note at the top level is about the page: it takes no shape path (indent it under the shape instead)",
            )),
            None => self.page().notes.push(a),
        }
    }

    /// `variant PROP=VALUE ... [options] [overrides]`, under a component.
    fn variant(&mut self, line: usize, indent: usize, rest: &[Tok]) {
        if indent == 0 {
            self.errors.push(Diag::error(
                line,
                "'variant' goes under a component, indented like its shapes",
            ));
            return;
        }
        self.close_to(indent);
        match self.stack.last_mut() {
            Some((_, parent)) if parent.kind == Kind::Component => {
                let (args, props) = split_args(rest);
                parent.variants.push(VariantDef { line, args, props });
                self.variant_indent = Some(indent);
            }
            other => {
                let what = match other {
                    Some((_, n)) => format!("{} '{}'", n.kind.keyword(), n.name),
                    None => "nothing".to_string(),
                };
                self.errors.push(Diag::error(
                    line,
                    format!("'variant' goes directly under a component, not under {what}"),
                ));
            }
        }
    }
}

impl Builder {
    /// `TYPE [PREFIX] name=value ...`, or `typography NAME key=value ...`.
    fn token_line(&mut self, line: usize, keyword: &str, rest: &[Tok]) {
        let Some(ty) = tokens::type_for(keyword) else {
            self.errors.push(Diag::error(
                line,
                format!(
                    "unknown token type '{keyword}' (types: {})",
                    tokens::type_keywords()
                ),
            ));
            return;
        };
        let mut defs = Vec::new();
        let bad = |b: &mut Builder, msg: String| b.errors.push(Diag::error(line, msg));
        if ty.class == tokens::Class::Typography {
            let Some(Tok::Word(name)) = rest.first() else {
                bad(
                    self,
                    "usage: typography NAME font=F size=N weight=W lh=N ls=N".into(),
                );
                return;
            };
            let mut parts = Vec::new();
            for t in &rest[1..] {
                match t {
                    Tok::Kv(k, v) if tokens::TYPO_PARTS.iter().any(|(p, _, _)| p == k) => {
                        parts.push((k.clone(), v.clone()));
                    }
                    _ => bad(
                        self,
                        "typography options are font= size= weight= lh= ls= case= decoration="
                            .into(),
                    ),
                }
            }
            defs.push((name.clone(), TValue::Typo(parts)));
        } else {
            let mut prefix = String::new();
            for (i, t) in rest.iter().enumerate() {
                match t {
                    Tok::Word(w) if i == 0 => prefix = format!("{w}."),
                    Tok::Kv(k, v) => defs.push((format!("{prefix}{k}"), TValue::Str(v.clone()))),
                    _ => bad(
                        self,
                        format!(
                            "usage: {keyword} [GROUP] name=value ... (quote values with spaces)"
                        ),
                    ),
                }
            }
            if defs.is_empty() {
                bad(self, format!("'{keyword}' defines no tokens (name=value)"));
            }
        }
        let set = self.doc.token_sets.last_mut().expect("in a tokens block");
        for (name, value) in defs {
            if !tokens::valid_name(&name) {
                self.errors.push(Diag::error(
                    line,
                    format!("bad token name '{name}' (letters, digits, - and _, groups separated by dots)"),
                ));
                continue;
            }
            if set.tokens.iter().any(|t| t.name == name) {
                self.errors.push(Diag::error(
                    line,
                    format!("token '{name}' is defined twice in set '{}'", set.name),
                ));
                continue;
            }
            set.tokens.push(TokenDef {
                name,
                ty,
                value,
                line,
            });
        }
    }
}

/// Parse a drawing on its own, without reading the files it imports (see
/// [`super::load`]).
pub fn parse(src: &str) -> Result<Doc, Vec<Diag>> {
    parse_from(src, 0, false)
}

/// Parse `src`, numbering its lines from `before + 1`. A `library` (an
/// imported file) may have no shapes: only what others use.
pub(super) fn parse_from(src: &str, before: usize, library: bool) -> Result<Doc, Vec<Diag>> {
    let lines = lex::lex_from(src, before)?;
    let mut b = Builder {
        doc: Doc::default(),
        errors: Vec::new(),
        stack: Vec::new(),
        in_tokens: false,
        variant_indent: None,
    };
    for l in &lines {
        b.statement(l);
    }
    b.close_to(0);
    if b.errors.is_empty() {
        if !library && b.doc.pages.iter().all(|p| p.nodes.is_empty()) {
            return Err(vec![Diag::error(1, "the drawing has no shapes")]);
        }
        Ok(b.doc)
    } else {
        Err(b.errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree() {
        let doc = parse(
            "palette pot=#E4572E\nboard B 400x400\n  group G\n    rect R 1,2 3x4 pot\n  ellipse E 0,0 5x5\n",
        )
        .unwrap();
        let b = &doc.pages[0].nodes[0];
        assert_eq!(b.children.len(), 2);
        assert_eq!(b.children[0].children[0].args[0], Arg::Point(1.0, 2.0));
        assert_eq!(b.children[0].children[0].args[1], Arg::Size(3.0, 4.0));
        assert_eq!(doc.palette["pot"].0, "#E4572E");
    }

    #[test]
    fn errors() {
        assert!(parse("rect 1,2 3x4").is_err());
        assert!(parse("board B 1x1\n  rect R 0,0 1x1\n    rect S 0,0 1x1").is_err());
        assert!(parse("bogus X").is_err());
    }
}

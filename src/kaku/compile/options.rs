//! A line's options: which keys and flags each kind of shape takes, and
//! reading them into `Props`.

use super::*;

pub(super) struct Props {
    pub(super) line: usize,
    pub(super) kind: Kind,
    pub(super) args: Vec<Arg>,
    pub(super) style_words: Vec<String>,
    pub(super) kv: Vec<Opt>,
}

pub(super) struct Opt {
    pub(super) key: String,
    pub(super) value: String,
    pub(super) used: bool,
    /// Came from a `style`, so options the shape kind can't use are ignored.
    pub(super) from_style: bool,
}

impl Props {
    pub(super) fn get(&mut self, k: &str) -> Option<String> {
        let mut out = None;
        for e in &mut self.kv {
            if e.key == k {
                e.used = true;
                out = Some(e.value.clone());
            }
        }
        out
    }

    pub(super) fn all(&mut self, k: &str) -> Vec<String> {
        let mut out = Vec::new();
        for e in &mut self.kv {
            if e.key == k {
                e.used = true;
                out.push(e.value.clone());
            }
        }
        out
    }

    pub(super) fn points(&self) -> Vec<P> {
        self.args
            .iter()
            .filter_map(|a| match a {
                Arg::Point(x, y) => Some((*x, *y)),
                _ => None,
            })
            .collect()
    }
    pub(super) fn sizes(&self) -> Vec<P> {
        self.args
            .iter()
            .filter_map(|a| match a {
                Arg::Size(w, h) => Some((*w, *h)),
                _ => None,
            })
            .collect()
    }
    pub(super) fn nums(&self) -> Vec<f64> {
        self.args
            .iter()
            .filter_map(|a| match a {
                Arg::Num(v) => Some(*v),
                _ => None,
            })
            .collect()
    }
    pub(super) fn strs(&self) -> Vec<String> {
        self.args
            .iter()
            .filter_map(|a| match a {
                Arg::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect()
    }
    pub(super) fn words(&self) -> Vec<String> {
        self.args
            .iter()
            .filter_map(|a| match a {
                Arg::Word(s) => Some(s.clone()),
                _ => None,
            })
            .collect()
    }
}

pub(super) fn usage(kind: Kind) -> &'static str {
    match kind {
        Kind::Board => "board NAME WxH [X,Y] [fill] [options]",
        Kind::Group => "group NAME [options]",
        Kind::Rect => "rect NAME X,Y WxH [fill] [options]",
        Kind::Ellipse => "ellipse NAME X,Y WxH [fill] [options]",
        Kind::Circle => "circle NAME CX,CY R [fill] [options]",
        Kind::Path => "path NAME \"svg path data\" [fill] [options]",
        Kind::Line => "line NAME X1,Y1 X2,Y2 [options]",
        Kind::Poly => "poly NAME X,Y X,Y X,Y ... [fill] [options]",
        Kind::Text => "text NAME X,Y [WxH] \"content\" [colour] [options]",
        Kind::Image => "image NAME X,Y WxH \"file.png\" [options]",
        Kind::Component => "component NAME WxH [X,Y] [fill] [options]",
        Kind::Use => {
            "use COMPONENT X,Y [Child=\"text\"|colour|\"image.png\"] [Child.color=C] [hide=A,B] [name=\"Layer\"] [repeat=N,DX,DY] (in a layout: no X,Y; w=fill)"
        }
    }
}

pub(super) const COMMON_KEYS: &[&str] = &[
    "fill",
    "stroke",
    "cap",
    "start",
    "end",
    "dash",
    "opacity",
    "blend",
    "blur",
    "shadow",
    "inner-shadow",
    "rotate",
    "mirror",
    "mirror-y",
    "repeat",
    "style",
];

/// Options of a board or component that lays out its children.
pub(super) const LAYOUT_KEYS: &[&str] = &[
    "layout",
    "gap",
    "padding",
    "align-items",
    "justify-content",
    "justify-items",
    "cols",
    "rows",
];

/// Options of a shape in a board's layout.
pub(super) const CHILD_KEYS: &[&str] = &["align-self", "justify-self", "col", "row", "span"];

pub(super) fn allowed_keys(kind: Kind, in_layout: bool) -> Vec<&'static str> {
    let mut keys: Vec<&str> = match kind {
        Kind::Group => vec![
            "opacity",
            "blend",
            "blur",
            "shadow",
            "inner-shadow",
            "rotate",
            "mirror",
            "mirror-y",
            "repeat",
            "style",
        ],
        Kind::Use => vec![],
        Kind::Board | Kind::Component => vec![
            "fill",
            "stroke",
            "dash",
            "opacity",
            "blend",
            "blur",
            "shadow",
            "inner-shadow",
            "style",
            "r",
            "clip",
            "w",
            "h",
        ],
        _ => COMMON_KEYS.to_vec(),
    };
    if matches!(kind, Kind::Board | Kind::Component) {
        keys.extend(LAYOUT_KEYS);
    }
    if matches!(kind, Kind::Rect | Kind::Ellipse | Kind::Image) {
        keys.extend(["w", "h"]);
    }
    if in_layout {
        keys.extend(CHILD_KEYS);
    }
    match kind {
        Kind::Rect | Kind::Image => keys.push("r"),
        Kind::Text => keys.extend([
            "size", "font", "weight", "lh", "ls", "typo", "align", "valign", "w", "color",
        ]),
        _ => {}
    }
    if kind == Kind::Image {
        keys.push("fit");
    }
    keys
}

pub(super) fn flag_names(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Text => &[
            "hidden",
            "italic",
            "underline",
            "strike",
            "upper",
            "lower",
            "capitalize",
            "absolute",
        ],
        Kind::Board | Kind::Component => &["hidden", "absolute", "wrap"],
        _ => &["hidden", "absolute"],
    }
}

pub(super) const BLEND_MODES: &[&str] = &[
    "normal",
    "multiply",
    "screen",
    "overlay",
    "darken",
    "lighten",
    "color-dodge",
    "color-burn",
    "hard-light",
    "soft-light",
    "difference",
    "exclusion",
    "hue",
    "saturation",
    "color",
    "luminosity",
];

pub(super) fn parse_num(s: &str) -> Option<f64> {
    let v: f64 = s.trim().parse().ok()?;
    v.is_finite().then_some(v)
}

impl Compiler<'_> {
    /// `unknown style 'logo'`, with the styles there are, and the
    /// typography token the name may have meant (`typo={web.logo}`).
    pub(super) fn unknown_style(&self, name: &str) -> String {
        let styles: Vec<&str> = self.doc.styles.keys().map(String::as_str).collect();
        let known = if styles.is_empty() {
            "no styles are defined".to_string()
        } else {
            format!("styles: {}", super::known_names(styles, name))
        };
        let mut typos: Vec<&str> = self
            .tokens
            .map
            .iter()
            .filter(|(k, (_, v))| {
                matches!(v, Resolved::Typo(_)) && (*k == name || k.ends_with(&format!(".{name}")))
            })
            .map(|(k, _)| k.as_str())
            .collect();
        typos.sort();
        match typos.first() {
            Some(t) => format!(
                "unknown style '{name}' ({known}); for the typography token, write typo={{{t}}}"
            ),
            None => format!("unknown style '{name}' ({known})"),
        }
    }

    pub(super) fn props(&mut self, n: &Node, in_layout: bool) -> Props {
        let own_keys: Vec<&str> = n.props.iter().map(|(k, _)| k.as_str()).collect();
        let mut kv: Vec<Opt> = Vec::new();
        let mut style_words = Vec::new();
        if let Some((_, names)) = n.props.iter().rev().find(|(k, _)| k == "style") {
            for name in names.split(',') {
                match self.doc.styles.get(name) {
                    Some(Style { args, props, .. }) => {
                        for (k, v) in props {
                            if !own_keys.contains(&k.as_str())
                                && allowed_keys(n.kind, in_layout).contains(&k.as_str())
                            {
                                kv.push(Opt {
                                    key: k.clone(),
                                    value: v.clone(),
                                    used: false,
                                    from_style: true,
                                });
                            }
                        }
                        for a in args {
                            match a {
                                Arg::Word(w) => style_words.push(w.clone()),
                                _ => self.err(
                                    n.line,
                                    format!(
                                        "style '{name}' may only hold colours, flags and options"
                                    ),
                                ),
                            }
                        }
                    }
                    None => {
                        let msg = self.unknown_style(name);
                        self.err(n.line, msg);
                    }
                }
            }
        }
        kv.extend(n.props.iter().map(|(k, v)| Opt {
            key: k.clone(),
            value: v.clone(),
            used: false,
            from_style: false,
        }));
        Props {
            line: n.line,
            kind: n.kind,
            args: n.args.clone(),
            style_words,
            kv,
        }
    }

    /// `in_flow`: the shape is placed by its board's layout, so it has no X,Y.
    pub(super) fn check_arity(&mut self, p: &Props, name: &str, in_flow: bool) -> bool {
        let (np, ns, nn, nstr) = (
            p.points().len(),
            p.sizes().len(),
            p.nums().len(),
            p.strs().len(),
        );
        let placed = matches!(
            p.kind,
            Kind::Board | Kind::Component | Kind::Rect | Kind::Ellipse | Kind::Text | Kind::Image
        );
        if in_flow && placed && np > 0 {
            self.err(
                p.line,
                format!(
                    "'{name}' is in its board's layout, which places it: remove X,Y, or add 'absolute' to place it yourself"
                ),
            );
            return false;
        }
        let pos = if in_flow { 0 } else { 1 };
        let ok = match p.kind {
            Kind::Board | Kind::Component => np <= 1 && ns <= 1 && nn == 0 && nstr == 0,
            Kind::Use => np == 1 && ns == 0 && nn == 0 && nstr == 0,
            Kind::Group => np == 0 && ns == 0 && nn == 0 && nstr == 0,
            Kind::Rect | Kind::Ellipse => np == pos && ns <= 1 && nn == 0 && nstr == 0,
            Kind::Circle => np == 1 && ns == 0 && nn == 1 && nstr == 0,
            Kind::Path => np == 0 && ns == 0 && nn == 0 && nstr == 1,
            Kind::Line => np == 2 && ns == 0 && nn == 0 && nstr == 0,
            Kind::Poly => np >= 3 && ns == 0 && nn == 0 && nstr == 0,
            Kind::Text => np == pos && ns <= 1 && nn == 0 && nstr == 1,
            Kind::Image => np == pos && ns <= 1 && nn == 0 && nstr == 1,
        };
        if !ok {
            let mut msg = format!("usage: {}", usage(p.kind));
            if nn > 0 && ns == 0 {
                let n = p.nums()[0];
                match p.kind {
                    Kind::Text => msg.push_str(&format!(
                        " (a bare number is not a size: use w={n} to wrap at that width, or {n}xH for a fixed box)"
                    )),
                    Kind::Board | Kind::Component | Kind::Rect | Kind::Ellipse | Kind::Image => msg
                        .push_str(&format!(" (a bare number is not a size: write it as {n}xH)")),
                    _ => {}
                }
            }
            self.err(p.line, msg);
        }
        ok
    }
}

//! `note`, `on` and `when` lines: what a drawing says about its screens
//! beyond how they look (what a part is for, what happens when it is
//! clicked, which screen shows in which state), for the people and agents
//! who build them. They never change the drawing.

use std::collections::HashMap;

use super::lex::Tok;
use crate::diag::Diag;

/// What sets an `on` line off.
#[derive(Debug, Clone, PartialEq)]
pub enum Trigger {
    Click,
    Hover,
    Press,
    /// `after=2s`: a time after the screen shows, as written.
    After(String),
    /// `key=Escape`.
    Key(String),
}

impl Trigger {
    fn parse(t: &Tok) -> Option<Trigger> {
        match t {
            Tok::Word(w) => match w.as_str() {
                "click" => Some(Trigger::Click),
                "hover" => Some(Trigger::Hover),
                "press" => Some(Trigger::Press),
                _ => None,
            },
            Tok::Kv(k, v) => match k.as_str() {
                "after" => Some(Trigger::After(v.clone())),
                "key" => Some(Trigger::Key(v.clone())),
                _ => None,
            },
            Tok::Str(_) => None,
        }
    }

    /// As written in the line: `click`, `after=2s`.
    pub fn word(&self) -> String {
        match self {
            Trigger::Click => "click".into(),
            Trigger::Hover => "hover".into(),
            Trigger::Press => "press".into(),
            Trigger::After(t) => format!("after={t}"),
            Trigger::Key(k) => format!("key={k}"),
        }
    }
}

/// A board an action leads to.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// As written: a top-level board's name, or `Page/Board`.
    pub name: String,
    /// The board's shape id, once the drawing is compiled.
    pub id: String,
}

/// What an `on` or `when` line does.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// `go BOARD`: the board replaces the screen.
    Go(Target),
    /// `open BOARD`: the board shows over the screen (a sheet, a dialog, a
    /// menu).
    Open(Target),
    /// `close`: what `open` showed goes away.
    Close,
    /// `back`: the screen before this one.
    Back,
    /// `url "https://..."`.
    Url(String),
    /// `set State=Hover`: the copy turns into that variant.
    Set(Vec<(String, String)>),
    /// `none`: a copy doesn't do what its component does on this trigger.
    Nothing,
}

impl Action {
    /// The board the action leads to, if it leads to one.
    pub fn target(&self) -> Option<&Target> {
        match self {
            Action::Go(t) | Action::Open(t) => Some(t),
            _ => None,
        }
    }

    pub fn target_mut(&mut self) -> Option<&mut Target> {
        match self {
            Action::Go(t) | Action::Open(t) => Some(t),
            _ => None,
        }
    }

    /// As written in the line: `go "Pack · added"`, `set State=Hover`.
    pub fn source(&self) -> String {
        match self {
            Action::Go(t) => format!("go {}", quote(&t.name)),
            Action::Open(t) => format!("open {}", quote(&t.name)),
            Action::Close => "close".into(),
            Action::Back => "back".into(),
            Action::Url(u) => format!("url {}", quote(u)),
            Action::Set(props) => {
                let props: Vec<String> = props.iter().map(|(k, v)| format!("{k}={v}")).collect();
                format!("set {}", props.join(" "))
            }
            Action::Nothing => "none".into(),
        }
    }
}

/// What a line says.
#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// `note "text"`.
    Note(String),
    /// `on TRIGGER [ACTION] ["text"]`: what the user does, and what follows.
    On {
        trigger: Trigger,
        action: Option<Action>,
        text: Option<String>,
    },
    /// `when "condition" [ACTION] ["text"]`: what the app does in a state
    /// no user action leads to (no recipes yet, offline, loading).
    When {
        condition: String,
        action: Option<Action>,
        text: Option<String>,
    },
}

/// A `note`, `on` or `when` line, and the shape it is about.
#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    /// The drawing's line; for a line of an imported file, the line of the
    /// `import` that brought it in.
    pub line: usize,
    /// For a line of an imported file: that file and the line in it.
    pub imported: Option<(String, usize)>,
    /// On the head of a component's copy: the line is one of the
    /// component's own (written for its main's head), not for this copy.
    pub inherited: bool,
    /// The shape it is about, below the shape it is written under (`A/B`,
    /// as overrides name shapes in a copy). `None` once it is attached.
    pub path: Option<String>,
    pub what: What,
}

impl Annotation {
    /// `line N`, or `FILE:N` for a line of an imported file.
    pub fn place(&self) -> String {
        match &self.imported {
            Some((file, line)) => format!("{file}:{line}"),
            None => format!("line {}", self.line),
        }
    }

    pub fn action(&self) -> Option<&Action> {
        match &self.what {
            What::Note(_) => None,
            What::On { action, .. } | What::When { action, .. } => action.as_ref(),
        }
    }

    pub fn action_mut(&mut self) -> Option<&mut Action> {
        match &mut self.what {
            What::Note(_) => None,
            What::On { action, .. } | What::When { action, .. } => action.as_mut(),
        }
    }

    /// The free text of the line, if it has some.
    pub fn text(&self) -> Option<&str> {
        match &self.what {
            What::Note(t) => Some(t),
            What::On { text, .. } | What::When { text, .. } => text.as_deref(),
        }
    }

    /// The line as written, without the path: `on click go Home "Signs out"`.
    pub fn source(&self) -> String {
        let (head, action, text) = match &self.what {
            What::Note(t) => return format!("note {}", quote(t)),
            What::On {
                trigger,
                action,
                text,
            } => (format!("on {}", trigger.word()), action, text),
            What::When {
                condition,
                action,
                text,
            } => (format!("when {}", quote(condition)), action, text),
        };
        let mut s = head;
        if let Some(a) = action {
            s.push(' ');
            s.push_str(&a.source());
        }
        if let Some(t) = text {
            s.push(' ');
            s.push_str(&quote(t));
        }
        s
    }
}

/// A name or text as it would be written: bare if it can be, else quoted.
pub fn quote(s: &str) -> String {
    let bare = !s.is_empty()
        && s.chars()
            .all(|c| !c.is_whitespace() && !matches!(c, '"' | '=' | '#' | '\\'))
        && !s.starts_with("//");
    if bare {
        s.to_string()
    } else {
        format!(
            "\"{}\"",
            s.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
        )
    }
}

pub const NOTE_USAGE: &str = "note [PATH] \"text\"";
pub const ON_USAGE: &str = "on [PATH] click|hover|press|after=2s|key=KEY [go BOARD | open BOARD | close | back | url \"…\" | set PROP=VALUE | none] [\"what happens\"]";
pub const WHEN_USAGE: &str = "when \"condition\" [go BOARD | open BOARD | close | back | url \"…\" | set PROP=VALUE] [\"what happens\"]";

/// Whether a line's keyword starts a `note`, `on` or `when` line.
pub fn is_keyword(k: &str) -> bool {
    matches!(k, "note" | "on" | "when")
}

fn text_of(t: &Tok) -> Option<&str> {
    match t {
        Tok::Str(s) | Tok::Word(s) => Some(s),
        Tok::Kv(..) => None,
    }
}

/// A `note`, `on` or `when` line, from the tokens after its keyword.
pub fn parse(keyword: &str, toks: &[Tok], line: usize) -> Result<Annotation, Diag> {
    let what = match keyword {
        "note" => return parse_note(toks, line),
        "on" => parse_on(toks, line)?,
        "when" => parse_when(toks, line)?,
        _ => unreachable!("not an annotation keyword: {keyword}"),
    };
    Ok(Annotation {
        line,
        imported: None,
        inherited: false,
        path: what.0,
        what: what.1,
    })
}

fn parse_note(toks: &[Tok], line: usize) -> Result<Annotation, Diag> {
    let usage = || Diag::error(line, format!("usage: {NOTE_USAGE} (the text in quotes)"));
    let (path, text) = match toks {
        [Tok::Str(t)] => (None, t),
        [p, Tok::Str(t)] => (Some(text_of(p).ok_or_else(usage)?.to_string()), t),
        _ => return Err(usage()),
    };
    if text.trim().is_empty() {
        return Err(Diag::error(line, "the note is empty"));
    }
    Ok(Annotation {
        line,
        imported: None,
        inherited: false,
        path,
        what: What::Note(text.clone()),
    })
}

type Parsed = (Option<String>, What);

fn parse_on(toks: &[Tok], line: usize) -> Result<Parsed, Diag> {
    let usage = |why: &str| Diag::error(line, format!("{why}; usage: {ON_USAGE}"));
    let mut i = 0;
    let path = match toks.first() {
        None => return Err(usage("'on' needs what the user does")),
        Some(t) if Trigger::parse(t).is_some() => None,
        Some(t) => {
            i = 1;
            match text_of(t) {
                Some(p) => Some(p.to_string()),
                None => return Err(usage("'on' starts with what the user does")),
            }
        }
    };
    let trigger = match toks.get(i).and_then(Trigger::parse) {
        Some(t) => t,
        None => {
            let after = match &path {
                Some(p) => format!(" after '{p}'"),
                None => String::new(),
            };
            return Err(usage(&format!(
                "expected click, hover, press, after= or key={after}"
            )));
        }
    };
    if let Trigger::After(t) = &trigger
        && duration_ms(t).is_none()
    {
        return Err(Diag::error(
            line,
            format!("after= takes a time such as 2s or 500ms, not '{t}'"),
        ));
    }
    if let Trigger::Key(k) = &trigger
        && k.is_empty()
    {
        return Err(Diag::error(
            line,
            "key= needs a key, such as Escape or Enter",
        ));
    }
    i += 1;
    let (action, text) = action_and_text(&toks[i..], line, ON_USAGE)?;
    match (&action, &text) {
        (None, None) => Err(usage(
            "say what happens: an action such as 'go BOARD', or a description in quotes",
        )),
        (Some(Action::Nothing), Some(_)) => Err(Diag::error(
            line,
            "'none' takes no description: it removes what the component does on this trigger",
        )),
        _ => Ok((
            path,
            What::On {
                trigger,
                action,
                text,
            },
        )),
    }
}

fn parse_when(toks: &[Tok], line: usize) -> Result<Parsed, Diag> {
    let usage = |why: &str| Diag::error(line, format!("{why}; usage: {WHEN_USAGE}"));
    let condition = match toks.first() {
        Some(Tok::Str(c)) if !c.trim().is_empty() => c.clone(),
        _ => return Err(usage("'when' needs a condition, in quotes")),
    };
    let (action, text) = action_and_text(&toks[1..], line, WHEN_USAGE)?;
    match (&action, &text) {
        (None, None) => Err(usage(
            "say what happens: an action such as 'go BOARD', or a description in quotes",
        )),
        (Some(Action::Nothing), _) => Err(Diag::error(
            line,
            "'none' is for 'on' lines in a copy, to drop what its component does",
        )),
        _ => Ok((
            None,
            What::When {
                condition,
                action,
                text,
            },
        )),
    }
}

/// The action words, and the description in quotes after them.
fn action_and_text(
    toks: &[Tok],
    line: usize,
    usage: &str,
) -> Result<(Option<Action>, Option<String>), Diag> {
    let err = |why: String| Diag::error(line, format!("{why}; usage: {usage}"));
    let mut i = 0;
    let action = match toks.first() {
        Some(Tok::Word(w)) => {
            i = 1;
            let mut target = |what: &str| match toks.get(1).and_then(text_of) {
                Some(name) => {
                    i = 2;
                    Ok(name.to_string())
                }
                None => Err(err(format!("'{w}' needs {what}"))),
            };
            Some(match w.as_str() {
                "go" => Action::Go(Target {
                    name: target("a board to go to")?,
                    id: String::new(),
                }),
                "open" => Action::Open(Target {
                    name: target("a board to open")?,
                    id: String::new(),
                }),
                "url" => Action::Url(target("an address")?),
                "close" => Action::Close,
                "back" => Action::Back,
                "none" => Action::Nothing,
                "set" => {
                    let props: Vec<(String, String)> = toks[1..]
                        .iter()
                        .map_while(|t| match t {
                            Tok::Kv(k, v) => Some((k.clone(), v.clone())),
                            _ => None,
                        })
                        .collect();
                    if props.is_empty() {
                        return Err(err(
                            "'set' needs a variant's property and value, e.g. set State=Hover"
                                .into(),
                        ));
                    }
                    i = 1 + props.len();
                    Action::Set(props)
                }
                other => {
                    return Err(err(format!(
                        "unknown action '{other}' (go, open, close, back, url, set, none; a description goes in quotes)"
                    )));
                }
            })
        }
        _ => None,
    };
    let text = match toks.get(i) {
        Some(Tok::Str(t)) => {
            i += 1;
            Some(t.clone())
        }
        _ => None,
    };
    if let Some(t) = toks.get(i) {
        let shown = match t {
            Tok::Word(w) => w.clone(),
            Tok::Str(s) => format!("\"{s}\""),
            Tok::Kv(k, v) => format!("{k}={v}"),
        };
        return Err(err(format!("unexpected '{shown}'")));
    }
    if text.as_deref().is_some_and(|t| t.trim().is_empty()) {
        return Err(Diag::error(line, "the description is empty"));
    }
    Ok((action, text))
}

/// `2s`, `1.5s`, `500ms` in milliseconds.
pub fn duration_ms(s: &str) -> Option<f64> {
    let (n, scale) = match s.strip_suffix("ms") {
        Some(n) => (n, 1.0),
        None => (s.strip_suffix('s')?, 1000.0),
    };
    let v: f64 = n.parse().ok()?;
    (v.is_finite() && v >= 0.0).then_some(v * scale)
}

/// Add `a` to what a shape already has. An `on` line replaces one with the
/// same trigger (a copy changing what its component does), and `none`
/// removes it.
pub fn merge(list: &mut Vec<Annotation>, a: Annotation) {
    if let What::On {
        trigger, action, ..
    } = &a.what
    {
        list.retain(|b| !matches!(&b.what, What::On { trigger: t, .. } if t == trigger));
        if matches!(action, Some(Action::Nothing)) {
            return;
        }
    }
    list.push(a);
}

/// A board at the top level of a page: a screen, which `go` and `open`
/// lead to.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    pub id: String,
    pub name: String,
    pub page: String,
    pub line: usize,
    /// `start="Flow"`: a flow starts on this screen.
    pub start: Option<String>,
}

/// What a compiled drawing's `note`, `on` and `when` lines say, attached to
/// the shapes they are about.
#[derive(Debug, Clone, Default)]
pub struct Annotations {
    /// Shape id -> its lines, in order. A component's copies have the lines
    /// of its main, changed by their own.
    pub shapes: HashMap<String, Vec<Annotation>>,
    /// Page id -> the notes about the page.
    pub pages: HashMap<String, Vec<Annotation>>,
    /// The top-level boards, page by page.
    pub screens: Vec<Screen>,
}

impl Annotations {
    /// The lines about a shape (none for most).
    pub fn of(&self, id: &str) -> &[Annotation] {
        self.shapes.get(id).map_or(&[], Vec::as_slice)
    }

    pub fn screen(&self, id: &str) -> Option<&Screen> {
        self.screens.iter().find(|s| s.id == id)
    }

    /// The screens a target names: a board's name, or `Page/Board`.
    pub fn find_screens(&self, name: &str) -> Vec<&Screen> {
        let by_name: Vec<&Screen> = self.screens.iter().filter(|s| s.name == name).collect();
        if !by_name.is_empty() {
            return by_name;
        }
        match name.split_once('/') {
            Some((page, board)) => self
                .screens
                .iter()
                .filter(|s| s.page == page && s.name == board)
                .collect(),
            None => Vec::new(),
        }
    }

    /// Whether the drawing has any `note`, `on`, `when` or `start=`.
    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty()
            && self.pages.is_empty()
            && self.screens.iter().all(|s| s.start.is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::super::lex;
    use super::*;

    fn line(src: &str) -> Result<Annotation, Diag> {
        let lines = lex::lex(src).unwrap();
        let toks = &lines[0].toks;
        let Tok::Word(k) = &toks[0] else { panic!() };
        parse(k, &toks[1..], 1)
    }

    #[test]
    fn notes() {
        let a = line("note \"One pack, before adding it.\"").unwrap();
        assert_eq!(a.what, What::Note("One pack, before adding it.".into()));
        assert_eq!(a.path, None);
        let a = line("note \"Action bar/Add\" \"Adds it\"").unwrap();
        assert_eq!(a.path.as_deref(), Some("Action bar/Add"));
        assert!(line("note").is_err());
        assert!(line("note Bare").is_err());
        assert!(line("note \"\"").is_err());
    }

    #[test]
    fn interactions() {
        let a = line("on Add click go \"Pack · added\" \"Adds its recipes\"").unwrap();
        assert_eq!(a.path.as_deref(), Some("Add"));
        let What::On {
            trigger,
            action,
            text,
        } = &a.what
        else {
            panic!()
        };
        assert_eq!(*trigger, Trigger::Click);
        assert_eq!(
            action.as_ref().unwrap().target().unwrap().name,
            "Pack · added"
        );
        assert_eq!(text.as_deref(), Some("Adds its recipes"));
        assert_eq!(
            a.source(),
            "on click go \"Pack · added\" \"Adds its recipes\""
        );

        let a = line("on hover set State=Hover Size=L").unwrap();
        assert_eq!(a.source(), "on hover set State=Hover Size=L");
        let a = line("on after=2s go Home").unwrap();
        assert_eq!(a.source(), "on after=2s go Home");
        assert!(line("on key=Escape close").is_ok());
        assert!(line("on click \"Ticks the pack\"").is_ok());
        assert!(line("on \"Action bar\" click back").is_ok());
        assert!(line("on Cta click none").is_ok());

        for bad in [
            "on",
            "on click",
            "on Add",
            "on click go",
            "on click fly Home",
            "on click go Home extra",
            "on after=soon go Home",
            "on click set",
            "on click none \"why\"",
        ] {
            assert!(line(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn conditions() {
        let a = line("when \"no recipes yet\" go \"Recipes · empty\"").unwrap();
        assert_eq!(a.source(), "when \"no recipes yet\" go \"Recipes · empty\"");
        assert!(line("when \"offline\" \"Shows a banner\"").is_ok());
        assert!(line("when offline go Home").is_err());
        assert!(line("when \"offline\"").is_err());
        assert!(line("when \"x\" none").is_err());
    }

    #[test]
    fn merging() {
        let mut list = Vec::new();
        merge(&mut list, line("on click go A").unwrap());
        merge(&mut list, line("note \"n\"").unwrap());
        merge(&mut list, line("on click go B").unwrap());
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].source(), "on click go B");
        merge(&mut list, line("on click none").unwrap());
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn durations() {
        assert_eq!(duration_ms("2s"), Some(2000.0));
        assert_eq!(duration_ms("500ms"), Some(500.0));
        assert_eq!(duration_ms("1.5s"), Some(1500.0));
        assert_eq!(duration_ms("2"), None);
    }
}

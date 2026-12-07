//! `kaku handoff`: what a drawing's `note`, `on` and `when` lines say,
//! screen by screen: what each screen is for, which screens lead to it,
//! what its parts do and where they lead. It is the spec an agent or a
//! developer reads before building the screens; `describe` gives their
//! geometry.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use anyhow::{Result, bail};
use serde::Serialize;

use crate::kaku::notes::{Action, Annotation, Annotations, What};
use crate::model::{Page, Shape};
use crate::view;

/// One `note`, `on` or `when` line, on a layer of a screen or component.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// The layer it is about, from the screen (or component) down; empty
    /// for the screen itself.
    pub layer: String,
    /// `note`, `on` or `when`.
    pub kind: &'static str,
    /// `click`, `hover`, `press`, `after=2s`, `key=Escape`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    /// `go`, `open`, `close`, `back`, `url` or `set`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<&'static str>,
    /// The board `go` and `open` lead to, the address of `url`, the
    /// variant `set` turns to (`State=Hover`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The note, or what the line says happens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The line as written.
    pub source: String,
    pub line: usize,
    /// For a line of an imported file: that file (`line` is then its line
    /// there).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The shape id of the board `go` and `open` lead to.
    #[serde(skip)]
    target_id: Option<String>,
}

impl Entry {
    fn new(layer: &str, a: &Annotation) -> Entry {
        let (kind, trigger, condition) = match &a.what {
            What::Note(_) => ("note", None, None),
            What::On { trigger, .. } => ("on", Some(trigger.word()), None),
            What::When { condition, .. } => ("when", None, Some(condition.clone())),
        };
        let (action, target) = match a.action() {
            None | Some(Action::Nothing) => (None, None),
            Some(Action::Go(t)) => (Some("go"), Some(t.name.clone())),
            Some(Action::Open(t)) => (Some("open"), Some(t.name.clone())),
            Some(Action::Close) => (Some("close"), None),
            Some(Action::Back) => (Some("back"), None),
            Some(Action::Url(u)) => (Some("url"), Some(u.clone())),
            Some(Action::Set(props)) => {
                let props: Vec<String> = props.iter().map(|(k, v)| format!("{k}={v}")).collect();
                (Some("set"), Some(props.join(" ")))
            }
        };
        let (line, file) = match &a.imported {
            Some((file, line)) => (*line, Some(file.clone())),
            None => (a.line, None),
        };
        Entry {
            layer: layer.to_string(),
            kind,
            trigger,
            condition,
            action,
            target,
            text: a.text().map(str::to_string),
            source: a.source(),
            line,
            file,
            target_id: a.action().and_then(Action::target).map(|t| t.id.clone()),
        }
    }

    fn place(&self) -> String {
        match &self.file {
            Some(f) => format!("{f}:{}", self.line),
            None => format!("line {}", self.line),
        }
    }
}

/// A line on another screen that leads to this one.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    /// The screen it is on.
    pub screen: String,
    #[serde(flatten)]
    pub entry: Entry,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenOut {
    pub name: String,
    pub line: usize,
    pub width: f64,
    pub height: f64,
    /// The flow that starts here, if one does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    /// The lines about the screen and its layers, in drawing order. A
    /// copy's lines that its component's own head has are left to that
    /// component (see `components`).
    pub entries: Vec<Entry>,
    /// The lines on other screens that lead here.
    pub reached_from: Vec<Link>,
    /// The components on the screen that have lines of their own.
    pub components: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageOut {
    pub name: String,
    pub notes: Vec<Entry>,
    pub screens: Vec<ScreenOut>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ComponentOut {
    pub name: String,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Flow {
    pub name: String,
    pub start: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Handoff {
    pub file: String,
    pub flows: Vec<Flow>,
    pub pages: Vec<PageOut>,
    pub components: Vec<ComponentOut>,
    /// Screens that lead to others, but that no line leads to and no flow
    /// starts on.
    pub unreached: Vec<String>,
}

/// What the shapes are, across pages: which are the heads of component
/// mains and copies, and what a component is called.
struct Shapes<'a> {
    by_id: HashMap<&'a str, &'a Shape>,
    /// Component id -> the head of its main.
    mains: HashMap<&'a str, &'a Shape>,
}

impl<'a> Shapes<'a> {
    fn new(pages: &'a [Page]) -> Shapes<'a> {
        let by_id: HashMap<&str, &Shape> = pages
            .iter()
            .flat_map(|p| p.objects.values())
            .map(|s| (s.id.as_str(), s))
            .collect();
        let mains = by_id
            .values()
            .filter(|s| s.main_instance)
            .filter_map(|s| Some((s.component_id.as_deref()?, *s)))
            .collect();
        Shapes { by_id, mains }
    }

    /// The main head of the component `s` is a copy of, if `s` is a copy's
    /// head.
    fn main_of(&self, s: &Shape) -> Option<&'a Shape> {
        if s.main_instance {
            return None;
        }
        self.mains.get(s.component_id.as_deref()?).copied()
    }

    /// A component's name as the handoff lists it: the name of the board
    /// holding its variants, or of its main.
    fn component_name(&self, main: &Shape) -> String {
        match main
            .parent_id
            .as_deref()
            .and_then(|p| self.by_id.get(p))
            .filter(|p| p.is_variant_container)
        {
            Some(set) => set.name.clone(),
            None => main.name.clone(),
        }
    }
}

/// The lines about the layers of `root` (a screen, or a component's main).
struct Lines {
    /// Its own lines, in drawing order.
    own: Vec<Entry>,
    /// The lines its copies have from their components that lead to a
    /// board: they are listed with the component, but still lead there.
    leads: Vec<Entry>,
    /// The components whose lines its copies have.
    components: Vec<String>,
}

fn entries(page: &Page, root: &Shape, shapes: &Shapes, annotations: &Annotations) -> Lines {
    let layers = view::paint_order(page, Some(&root.id));
    let prefix = layers
        .iter()
        .find(|l| l.shape.id == root.id)
        .map(|l| format!("{}/", l.path))
        .unwrap_or_default();
    let mut out = Lines {
        own: Vec::new(),
        leads: Vec::new(),
        components: Vec::new(),
    };
    for l in &layers {
        let layer = l.path.strip_prefix(&prefix).unwrap_or("");
        for a in annotations.of(&l.shape.id) {
            if !a.inherited {
                out.own.push(Entry::new(layer, a));
                continue;
            }
            // A copy's lines from its component, on its head or a shape
            // inside: the component's, listed with it. Which of the copies
            // around the shape it came from is not recorded: name each.
            let mut shape = Some(l.shape);
            while let Some(s) = shape.filter(|s| s.id != root.id) {
                if let Some(main) = shapes.main_of(s) {
                    let name = shapes.component_name(main);
                    if !out.components.contains(&name) {
                        out.components.push(name);
                    }
                }
                shape = s
                    .parent_id
                    .as_deref()
                    .and_then(|p| shapes.by_id.get(p).copied());
            }
            let e = Entry::new(layer, a);
            if e.target_id.is_some() {
                out.leads.push(e);
            }
        }
    }
    out
}

/// The handoff of a drawing: its pages loaded, and what its lines say.
/// `only`: a page's or a screen's name (`Page/Board` too), to hand off
/// just that.
pub fn handoff(
    file: &str,
    pages: &[Page],
    annotations: &Annotations,
    only: Option<&str>,
) -> Result<Handoff> {
    let shapes = Shapes::new(pages);
    let page_of: HashMap<&str, &Page> = pages
        .iter()
        .flat_map(|p| p.objects.keys().map(move |id| (id.as_str(), p)))
        .collect();
    let chosen: Vec<&str> = match only {
        None => annotations.screens.iter().map(|s| s.id.as_str()).collect(),
        Some(sel) if pages.iter().any(|p| p.name == sel) => annotations
            .screens
            .iter()
            .filter(|s| s.page == sel)
            .map(|s| s.id.as_str())
            .collect(),
        Some(sel) => {
            let found = annotations.find_screens(sel);
            match found.as_slice() {
                [] => bail!("no page or top-level board named '{sel}'"),
                [one] => vec![one.id.as_str()],
                many => bail!(
                    "several boards are named '{sel}': name the page too ({})",
                    many.iter()
                        .map(|s| format!("\"{}/{}\"", s.page, s.name))
                        .collect::<Vec<_>>()
                        .join(" or ")
                ),
            }
        }
    };

    // Every screen's lines, and what leads where.
    let mut screens: Vec<ScreenOut> = Vec::new();
    let mut ids = Vec::new();
    let mut leads: Vec<Vec<Entry>> = Vec::new();
    for s in &annotations.screens {
        let (Some(page), Some(shape)) =
            (page_of.get(s.id.as_str()), shapes.by_id.get(s.id.as_str()))
        else {
            continue;
        };
        if shape.hidden {
            continue;
        }
        let lines = entries(page, shape, &shapes, annotations);
        ids.push(s.id.as_str());
        leads.push(lines.leads);
        screens.push(ScreenOut {
            name: s.name.clone(),
            line: s.line,
            width: shape.width,
            height: shape.height,
            start: s.start.clone(),
            entries: lines.own,
            reached_from: Vec::new(),
            components: lines.components,
        });
    }
    // What leads where: the screens' own lines, and their copies' lines
    // from components (once per screen and line: a list of rows from one
    // component all lead to the same board).
    let mut links: Vec<(String, Link)> = Vec::new();
    for ((s, inherited), id) in screens.iter().zip(&leads).zip(&ids) {
        for e in s.entries.iter().chain(inherited) {
            // A screen isn't reached from itself (its header's link to it).
            let Some(to) = e.target_id.clone().filter(|to| to != id) else {
                continue;
            };
            let seen = links.iter().any(|(t, l)| {
                *t == to && l.screen == s.name && l.entry.line == e.line && l.entry.file == e.file
            });
            if !seen {
                links.push((
                    to,
                    Link {
                        screen: s.name.clone(),
                        entry: e.clone(),
                    },
                ));
            }
        }
    }
    let leads_on: Vec<bool> = screens
        .iter()
        .zip(&leads)
        .map(|(s, inherited)| {
            s.entries
                .iter()
                .chain(inherited)
                .any(|e| e.target_id.is_some())
        })
        .collect();
    let any_leads = !links.is_empty();
    let mut reached: HashSet<&str> = HashSet::new();
    for (to, link) in links {
        if let Some(i) = ids.iter().position(|id| *id == to) {
            reached.insert(ids[i]);
            screens[i].reached_from.push(link);
        }
    }
    // Screens that lead on but that nothing leads to: a way in is missing.
    // (Screens with no lines at all are only not written up yet.)
    let unreached: Vec<String> = if any_leads {
        (0..screens.len())
            .filter(|&i| screens[i].start.is_none() && !reached.contains(ids[i]) && leads_on[i])
            .map(|i| screens[i].name.clone())
            .collect()
    } else {
        Vec::new()
    };
    let flows = screens
        .iter()
        .zip(&ids)
        .filter(|(_, id)| chosen.contains(id))
        .filter_map(|(s, _)| {
            Some(Flow {
                name: s.start.clone()?,
                start: s.name.clone(),
            })
        })
        .collect();

    // The pages, with the chosen screens.
    let mut out_pages: Vec<PageOut> = Vec::new();
    let mut used: Vec<String> = Vec::new();
    for page in pages {
        let page_screens: Vec<ScreenOut> = screens
            .iter()
            .zip(&ids)
            .filter(|(_, id)| chosen.contains(id) && page.objects.contains_key(**id))
            .map(|(s, _)| s.clone())
            .collect();
        let notes: Vec<Entry> = match only {
            Some(sel) if sel != page.name => Vec::new(),
            _ => annotations
                .pages
                .get(&page.id)
                .into_iter()
                .flatten()
                .map(|a| Entry::new("", a))
                .collect(),
        };
        if page_screens.is_empty() && notes.is_empty() {
            continue;
        }
        for s in &page_screens {
            for c in &s.components {
                if !used.contains(c) {
                    used.push(c.clone());
                }
            }
        }
        out_pages.push(PageOut {
            name: page.name.clone(),
            notes,
            screens: page_screens,
        });
    }

    // The components with lines of their own: all of them, or those the
    // chosen screens use.
    let mut components: Vec<ComponentOut> = Vec::new();
    let mut mains: Vec<&Shape> = shapes.mains.values().copied().collect();
    // In drawing order: by page, then by the top-level shape they are in
    // (a component's variants are in one), then top to bottom, left to right.
    mains.sort_by_key(|m| {
        let i = pages.iter().position(|p| p.objects.contains_key(&m.id))?;
        let mut top = *m;
        while let Some(parent) = top.parent_id.as_deref().and_then(|p| shapes.by_id.get(p))
            && !parent.is_root()
        {
            top = parent;
        }
        let order = pages[i].root_shapes().iter().position(|s| s.id == top.id);
        Some((i, order, m.y as i64, m.x as i64))
    });
    for main in mains {
        let Some(page) = page_of.get(main.id.as_str()) else {
            continue;
        };
        let name = shapes.component_name(main);
        if only.is_some() && !used.contains(&name) {
            continue;
        }
        let entries = entries(page, main, &shapes, annotations).own;
        if entries.is_empty() {
            continue;
        }
        match components.iter_mut().find(|c| c.name == name) {
            // Variants: one entry per line, whichever variants have it.
            Some(c) => {
                for e in entries {
                    if !c.entries.contains(&e) {
                        c.entries.push(e);
                    }
                }
            }
            None => components.push(ComponentOut { name, entries }),
        }
    }

    Ok(Handoff {
        file: file.to_string(),
        flows,
        pages: out_pages,
        components,
        unreached,
    })
}

fn trigger_words(t: &str) -> String {
    if let Some(d) = t.strip_prefix("after=") {
        return format!("after {d}");
    }
    if let Some(k) = t.strip_prefix("key=") {
        return format!("key {k}");
    }
    t.to_string()
}

/// What an entry's action does, in words.
fn action_words(e: &Entry) -> Option<String> {
    let target = e.target.as_deref().unwrap_or("");
    Some(match e.action? {
        "go" => format!("go to **{target}**"),
        "open" => format!("open **{target}** over this screen"),
        "close" => "close what is open over the screen".into(),
        "back" => "go back to the previous screen".into(),
        "url" => format!("open {target}"),
        "set" => format!("show the variant {target}"),
        _ => return None,
    })
}

/// An entry as a line of the handoff.
/// `a`, `a and b`, `a, b and c`.
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn entry_line(e: &Entry) -> String {
    let layer = if e.layer.is_empty() {
        String::new()
    } else {
        format!("**{}**", e.layer)
    };
    let text = e.text.as_deref().map(|t| t.replace('\n', " "));
    let body = match e.kind {
        "note" => text.unwrap_or_default(),
        _ => {
            let when = match (&e.trigger, &e.condition) {
                (Some(t), _) => trigger_words(t),
                (_, Some(c)) => format!("when {c}"),
                _ => String::new(),
            };
            let mut s = match action_words(e) {
                Some(a) => format!("{when} → {a}"),
                None => when,
            };
            if let Some(t) = text {
                s.push_str(": ");
                s.push_str(&t);
            }
            s
        }
    };
    let sep = if layer.is_empty() {
        ""
    } else if e.kind == "note" {
        ": "
    } else {
        " · "
    };
    format!("- {layer}{sep}{body} ({})", e.place())
}

fn size(w: f64, h: f64) -> String {
    format!("{}×{}", crate::geom::fmt_num(w), crate::geom::fmt_num(h))
}

/// The handoff as Markdown.
pub fn markdown(h: &Handoff) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Handoff: {}\n", h.file);
    let _ = writeln!(
        out,
        "What the drawing's note, on and when lines say, screen by screen. A layer is its path inside the screen; (line N) is where the line is written. `kaku describe` gives the layers' boxes, text and colours.\n"
    );
    if !h.flows.is_empty() || !h.unreached.is_empty() {
        let _ = writeln!(out, "## Flows\n");
        for f in &h.flows {
            let _ = writeln!(out, "- **{}** starts on **{}**.", f.name, f.start);
        }
        if !h.unreached.is_empty() {
            if !h.flows.is_empty() {
                out.push('\n');
            }
            let _ = writeln!(
                out,
                "These screens lead on, but no line leads to them and no flow starts on them: {}.",
                h.unreached.join(", ")
            );
        }
        out.push('\n');
    }
    for p in &h.pages {
        let _ = writeln!(out, "## {}\n", p.name);
        if !p.notes.is_empty() {
            for n in &p.notes {
                let _ = writeln!(out, "{} ({})", n.text.as_deref().unwrap_or(""), n.place());
            }
            out.push('\n');
        }
        let (said, quiet): (Vec<&ScreenOut>, Vec<&ScreenOut>) = p.screens.iter().partition(|s| {
            !s.entries.is_empty() || !s.reached_from.is_empty() || s.start.is_some()
        });
        for s in said {
            let _ = writeln!(out, "### {}\n", s.name);
            let mut head = format!("{}, line {}.", size(s.width, s.height), s.line);
            if let Some(f) = &s.start {
                let _ = write!(head, " The flow **{f}** starts here.");
            }
            let _ = writeln!(out, "{head}\n");
            let (own, rest): (Vec<&Entry>, Vec<&Entry>) = s
                .entries
                .iter()
                .partition(|e| e.layer.is_empty() && e.kind == "note");
            for e in &own {
                let _ = writeln!(out, "{} ({})", e.text.as_deref().unwrap_or(""), e.place());
            }
            if !own.is_empty() {
                out.push('\n');
            }
            if !s.reached_from.is_empty() {
                let _ = writeln!(out, "Reached from:\n");
                // A line several screens have (a header's, from its
                // component) once, with the screens it is on.
                let mut groups: Vec<(&Entry, Vec<String>)> = Vec::new();
                for l in &s.reached_from {
                    let name = format!("**{}**", l.screen);
                    match groups.iter_mut().find(|(e, _)| **e == l.entry) {
                        Some((_, names)) => names.push(name),
                        None => groups.push((&l.entry, vec![name])),
                    }
                }
                for (e, names) in groups {
                    let line = entry_line(e);
                    let _ = writeln!(out, "- {}, {}", and_list(&names), &line[2..]);
                }
                out.push('\n');
            }
            if !rest.is_empty() {
                let _ = writeln!(out, "On this screen:\n");
                for e in &rest {
                    let _ = writeln!(out, "{}", entry_line(e));
                }
                out.push('\n');
            }
            if !s.components.is_empty() {
                let _ = writeln!(
                    out,
                    "Components with lines of their own (see Components): {}.\n",
                    s.components.join(", ")
                );
            }
        }
        if !quiet.is_empty() {
            let names: Vec<&str> = quiet.iter().map(|s| s.name.as_str()).collect();
            let _ = writeln!(out, "No lines yet about: {}.\n", names.join(", "));
        }
    }
    if !h.components.is_empty() {
        let _ = writeln!(out, "## Components\n");
        for c in &h.components {
            let _ = writeln!(out, "### {}\n", c.name);
            for e in &c.entries {
                let _ = writeln!(out, "{}", entry_line(e));
            }
            out.push('\n');
        }
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kaku::tests_support::build;

    fn handoff_of(src: &str, only: Option<&str>) -> Handoff {
        let mut built = build(src).unwrap_or_else(|e| panic!("{e:?}"));
        let annotations = std::mem::take(&mut built.annotations);
        let doc = built.into_document();
        let pages = doc.load_pages().unwrap();
        handoff("test", &pages, &annotations, only).unwrap()
    }

    const FLOW: &str = "\
note \"Signing in.\"
component Button 120x40 #2F5BEA r=8
  variant State=Default
  variant State=Hover #1E46C8
  text Label 0,0 120x40 \"Go\" white
  on hover set State=Hover
board Welcome 320x200 start=\"Sign in\"
  note \"The first screen.\"
  use Button 16,140 name=Next
    on click go Home \"Signs in\"
  when \"signed in already\" go Home
board Home 320x200
  use Button 16,140 Label=\"Out\"
    on click back
board Lost 320x200
  on click go Home
board Draft 320x200
";

    #[test]
    fn screens_links_and_components() {
        let h = handoff_of(FLOW, None);
        assert_eq!(h.flows.len(), 1);
        assert_eq!(h.flows[0].start, "Welcome");
        assert_eq!(h.unreached, ["Lost"]);
        let page = &h.pages[0];
        assert_eq!(page.notes[0].text.as_deref(), Some("Signing in."));
        let welcome = &page.screens[0];
        let sources: Vec<(&str, &str)> = welcome
            .entries
            .iter()
            .map(|e| (e.layer.as_str(), e.source.as_str()))
            .collect();
        // The button's hover is the component's, listed with it.
        assert_eq!(
            sources,
            [
                ("", "note \"The first screen.\""),
                ("", "when \"signed in already\" go Home"),
                ("Next", "on click go Home \"Signs in\""),
            ]
        );
        assert_eq!(welcome.components, ["Button"]);
        let home = &page.screens[1];
        assert_eq!(home.reached_from.len(), 3);
        assert_eq!(home.reached_from[0].screen, "Welcome");
        assert_eq!(h.components.len(), 1);
        assert_eq!(
            h.components[0].entries[0].source,
            "on hover set State=Hover"
        );

        let md = markdown(&h);
        assert!(md.contains("- **Sign in** starts on **Welcome**."), "{md}");
        assert!(
            md.contains("- **Next** · click → go to **Home**: Signs in (line 10)"),
            "{md}"
        );
        assert!(md.contains("- **Welcome**, **Next** · click"), "{md}");
        assert!(
            md.contains("- hover → show the variant State=Hover (line 6)"),
            "{md}"
        );
        assert!(md.contains("No lines yet about: Draft."), "{md}");
    }

    #[test]
    fn lines_from_components_lead_on_but_are_listed_with_them() {
        let h = handoff_of(
            "\
board List 320x200 start=Things
  use Row 0,0 name=A
  use Row 0,60 name=B
  on key=Escape back
board Detail 320x200
  on click back
component Row 320x56
  on click go Detail \"Opens it\"
  rect Check 8,8 40x40
  on Check click \"Marks it done\"
",
            None,
        );
        let list = &h.pages[0].screens[0];
        // The rows' lines, on them and on their Check, are Row's.
        assert_eq!(list.entries.len(), 1, "{:?}", list.entries);
        assert_eq!(list.components, ["Row"]);
        assert_eq!(h.components[0].entries.len(), 2);
        // Both rows lead to Detail: one link, from the component's line.
        let detail = &h.pages[0].screens[1];
        assert_eq!(detail.reached_from.len(), 1);
        assert_eq!(detail.reached_from[0].screen, "List");
        assert_eq!(detail.reached_from[0].entry.line, 8);
        assert!(h.unreached.is_empty(), "{:?}", h.unreached);
    }

    #[test]
    fn a_header_s_link_is_listed_once_and_no_screen_is_reached_from_itself() {
        let h = handoff_of(
            "\
board Home 320x200
  use Header 0,0 name=Bar
board Shop 320x200 start=Shopping
  use Header 0,0 name=Bar
board Cart 320x200
  use Header 0,0 name=Bar
component Header 320x40
  rect Bag 280,8 24x24
  on Bag click go Cart
",
            None,
        );
        let cart = &h.pages[0].screens[2];
        // Home's and Shop's headers lead to the cart; the cart's own doesn't.
        let from: Vec<&str> = cart
            .reached_from
            .iter()
            .map(|l| l.screen.as_str())
            .collect();
        assert_eq!(from, ["Home", "Shop"]);
        let md = markdown(&h);
        assert!(
            md.contains("- **Home** and **Shop**, **Bar/Bag** · click → go to **Cart**"),
            "{md}"
        );
    }

    #[test]
    fn a_page_s_handoff_has_its_own_flows() {
        let h = handoff_of(
            "\
page One
board A 100x100 start=First
page Two
board B 100x100 start=Second
",
            Some("Two"),
        );
        let names: Vec<&str> = h.flows.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Second"]);
    }

    #[test]
    fn one_screen() {
        let h = handoff_of(FLOW, Some("Home"));
        assert_eq!(h.pages[0].screens.len(), 1);
        assert_eq!(h.pages[0].screens[0].name, "Home");
        assert!(h.pages[0].notes.is_empty());
        assert_eq!(h.components.len(), 1);
    }
}

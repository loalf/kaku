//! The format docs, built in, by part: `kaku help TOPIC` prints one section
//! of the guide (`docs/kaku.md`) or of the specification (`docs/spec.md`)
//! instead of a whole file.
//!
//! The docs are the source: a topic names the headings of its sections, and
//! [`answer`] finds them in the text compiled into kaku, so the help says
//! what the docs say. Besides the curated [`TOPICS`] (with aliases for the
//! words people look for), any heading can be asked for by its words, and
//! a section of the specification by its number (`7.5`).

use std::collections::HashSet;

/// The guide, `docs/kaku.md`.
pub const GUIDE: &str = include_str!("../docs/kaku.md");
/// The specification, `docs/spec.md`.
pub const SPEC: &str = include_str!("../docs/spec.md");

/// Several matches are printed together when they come to no more than
/// this many bytes; above it, they are listed to pick from.
pub const SHOW_TOGETHER: usize = 4000;

/// One of the two docs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Doc {
    Guide,
    Spec,
}

impl Doc {
    pub fn text(self) -> &'static str {
        match self {
            Doc::Guide => GUIDE,
            Doc::Spec => SPEC,
        }
    }

    pub fn file(self) -> &'static str {
        match self {
            Doc::Guide => "kaku.md",
            Doc::Spec => "spec.md",
        }
    }
}

/// A section of a doc: its heading and what follows, up to the next heading
/// of the same level or higher (so its subsections are part of it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    pub doc: Doc,
    /// 1 for `#`, 2 for `##`, ...
    pub level: usize,
    /// The heading without its `#`s: `10.4 Variants`.
    pub title: &'static str,
    /// The heading line and the text, as written.
    pub text: &'static str,
    /// Where `text` starts in the doc.
    start: usize,
    /// The length of the text before the first subsection.
    own: usize,
}

impl Section {
    /// The section number of a numbered heading: `10.4` for `10.4
    /// Variants`, `10` for `10. Components`.
    pub fn number(&self) -> Option<&'static str> {
        number(self.title)
    }

    /// The text before the first subsection.
    pub fn own_text(&self) -> &'static str {
        &self.text[..self.own]
    }

    fn end(&self) -> usize {
        self.start + self.text.len()
    }

    fn contains(&self, other: &Section) -> bool {
        self.doc == other.doc
            && self.start <= other.start
            && other.end() <= self.end()
            && self != other
    }
}

fn number(title: &str) -> Option<&str> {
    let (first, _) = title.split_once(' ')?;
    let n = first.strip_suffix('.').unwrap_or(first);
    (!n.is_empty()
        && n.split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())))
    .then_some(n)
}

/// The sections of a doc, in order. Headings are lines starting with one
/// to six `#` and a space, outside fenced code blocks (where `#` starts a
/// comment).
pub fn sections(doc: Doc) -> Vec<Section> {
    parse(doc, doc.text())
}

fn parse(doc: Doc, text: &'static str) -> Vec<Section> {
    // (level, title, start) of each heading.
    let mut headings = Vec::new();
    let mut fence: Option<&str> = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let trimmed = line.trim_start();
        if let Some(open) = fence {
            if trimmed.starts_with(open) {
                fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") {
            fence = Some("```");
            continue;
        }
        if trimmed.starts_with("~~~") {
            fence = Some("~~~");
            continue;
        }
        let level = line.bytes().take_while(|&b| b == b'#').count();
        let rest = &line[level..];
        if (1..=6).contains(&level) && (rest.starts_with(' ') || rest.trim().is_empty()) {
            headings.push((level, rest.trim(), start));
        }
    }
    let ends = |i: usize, deeper_ok: bool| {
        let level = headings[i].0;
        headings[i + 1..]
            .iter()
            .find(|h| deeper_ok || h.0 <= level)
            .map_or(text.len(), |h| h.2)
    };
    (0..headings.len())
        .map(|i| {
            let (level, title, start) = headings[i];
            let end = ends(i, false);
            Section {
                doc,
                level,
                title,
                text: &text[start..end],
                start,
                own: ends(i, true) - start,
            }
        })
        .collect()
}

/// A curated topic: a name, what it covers, and the sections it prints.
#[derive(Debug)]
pub struct Topic {
    pub name: &'static str,
    pub summary: &'static str,
    /// The guide's section (its heading), printed by default.
    guide: Option<&'static str>,
    /// The specification's sections, printed with `--spec`, or by default
    /// when the guide has no section of its own.
    spec: &'static [&'static str],
    /// Other words it is found by.
    aliases: &'static [&'static str],
    /// The commands it is about: their help points at it.
    commands: &'static [&'static str],
}

/// The topics, in the order `kaku help` lists them.
pub static TOPICS: &[Topic] = &[
    Topic {
        name: "example",
        summary: "a whole drawing, to start from",
        guide: Some("Example"),
        spec: &[],
        aliases: &["start", "intro", "overview", "quickstart"],
        commands: &[],
    },
    Topic {
        name: "lines",
        summary: "the shapes and their arguments; names, nesting, comments",
        guide: Some("Lines"),
        spec: &["4. Statements and nesting", "7.1 Shape statements"],
        aliases: &[
            "syntax",
            "shape",
            "nesting",
            "indentation",
            "indent",
            "comments",
            "coordinates",
            "arguments",
            "keywords",
            "board",
            "group",
            "rect",
            "ellipse",
            "circle",
            "poly",
            "polygon",
        ],
        commands: &[],
    },
    Topic {
        name: "options",
        summary: "stroke=, r=, shadow=, opacity=, rotate=, repeat=, mirror=; text options",
        guide: Some("Options"),
        spec: &["8. Options"],
        aliases: &[
            "flags",
            "stroke",
            "border",
            "radius",
            "corners",
            "shadow",
            "inner-shadow",
            "opacity",
            "blend",
            "blur",
            "rotate",
            "rotation",
            "repeat",
            "mirror",
            "cap",
            "arrow",
            "dash",
            "dashed",
            "hidden",
            "clip",
        ],
        commands: &[],
    },
    Topic {
        name: "colours",
        summary: "hex, palette names, @opacity, gradients, fills",
        guide: Some("Colours"),
        spec: &["5.2 Colours", "6.3 `palette`", "7.2 Fills"],
        aliases: &["color", "palette", "fill", "hex"],
        commands: &[],
    },
    Topic {
        name: "gradients",
        summary: "linear() and radial(): stops, angles, how they stretch with the box",
        guide: None,
        spec: &["5.3 Gradients"],
        aliases: &["linear", "radial"],
        commands: &[],
    },
    Topic {
        name: "text",
        summary: "text boxes, wrapping, **bold**, [spans]{.style}, font options and their defaults",
        guide: None,
        spec: &["7.5 Text"],
        aliases: &[
            "typography",
            "font",
            "weight",
            "bold",
            "italic",
            "wrap",
            "wrapping",
            "line height",
            "letter spacing",
            "align",
        ],
        commands: &[],
    },
    Topic {
        name: "images",
        summary: "image: files, fit=cover|contain|stretch",
        guide: None,
        spec: &["7.6 Images"],
        aliases: &["photo", "picture", "fit", "png"],
        commands: &[],
    },
    Topic {
        name: "path",
        summary: "path: SVG path data",
        guide: None,
        spec: &["7.4 Paths"],
        aliases: &["svg", "path data", "bezier", "curves"],
        commands: &[],
    },
    Topic {
        name: "styles",
        summary: "style=: saved options and how they merge; also page and file",
        guide: Some("Styles, pages, file"),
        spec: &["9. Styles", "6.2 `page`", "6.1 `file`"],
        aliases: &["page", "file"],
        commands: &[],
    },
    Topic {
        name: "notes",
        summary: "note, on and when lines: what parts do and where they lead; flows; kaku handoff",
        guide: Some("Notes and interactions"),
        spec: &["7.8 Notes and interactions"],
        aliases: &[
            "on",
            "when",
            "interactions",
            "click",
            "hover",
            "flows",
            "prototype",
            "navigation",
            "annotations",
        ],
        commands: &["handoff"],
    },
    Topic {
        name: "components",
        summary: "component and use: copies, overrides, nested copies",
        guide: Some("Components"),
        spec: &["10.1 Definitions", "10.2 Copies", "10.3 Override targets"],
        aliases: &["use", "copies", "instance", "nested copies"],
        commands: &[],
    },
    Topic {
        name: "overrides",
        summary: "what a copy can change: texts, colours, images, hide=; A/B targets",
        guide: None,
        spec: &["10.2 Copies", "10.3 Override targets"],
        aliases: &["targets", "hide"],
        commands: &[],
    },
    Topic {
        name: "names",
        summary: "names, and paths such as Card/Title that reach a shape inside",
        guide: None,
        spec: &["3.3 Names", "10.3 Override targets"],
        aliases: &["paths", "layer path", "layer names", "quoting"],
        commands: &[],
    },
    Topic {
        name: "variants",
        summary: "variant: one component in several versions; picking one with use",
        guide: Some("Variants"),
        spec: &["10.4 Variants"],
        aliases: &["properties", "states", "show", "component set"],
        commands: &[],
    },
    Topic {
        name: "layout",
        summary: "layout=row|column|grid: gap, padding, fill and hug, alignment",
        guide: Some("Layouts"),
        spec: &["7.7 Layouts"],
        aliases: &[
            "flex",
            "flexbox",
            "auto layout",
            "row",
            "column",
            "gap",
            "padding",
            "hug",
            "absolute",
            "align-items",
            "justify-content",
            "align-self",
            "w=fill",
        ],
        commands: &[],
    },
    Topic {
        name: "grid",
        summary: "layout=grid: cols=, rows=, col=, row=, span=",
        guide: None,
        spec: &["Grids"],
        aliases: &["cols", "span", "cells"],
        commands: &[],
    },
    Topic {
        name: "tokens",
        summary: "design tokens: sets, types, {references}, maths, themes",
        guide: Some("Design tokens"),
        spec: &["11. Design tokens"],
        aliases: &[
            "design tokens",
            "variables",
            "token sets",
            "references",
            "math",
        ],
        commands: &["token"],
    },
    Topic {
        name: "themes",
        summary: "theme: which token sets apply; --theme",
        guide: None,
        spec: &["11.4 Themes and active sets"],
        aliases: &["dark mode", "light mode", "dark", "modes"],
        commands: &[],
    },
    Topic {
        name: "imports",
        summary: "import: share tokens, themes, styles and components between files",
        guide: Some("Imports"),
        spec: &["6.6 `import`"],
        aliases: &[
            "include",
            "library",
            "design system",
            "shared",
            "other files",
        ],
        commands: &[],
    },
    Topic {
        name: "checks",
        summary: "what kaku lint checks; kaku check, --diff, --crop, --around",
        guide: Some("What lint checks"),
        spec: &["12. Validity and diagnostics"],
        aliases: &[
            "lint checks",
            "linting",
            "findings",
            "warnings",
            "errors",
            "diagnostics",
            "contrast",
            "diff",
            "crop",
            "around",
            "review",
        ],
        commands: &["lint", "check"],
    },
    Topic {
        name: "export",
        summary: "what kaku build (Penpot) and kaku figma make of a drawing",
        guide: None,
        spec: &["13. Exporting to Penpot and Figma (informative)"],
        aliases: &["exporting", "penpot"],
        commands: &["build", "figma"],
    },
    Topic {
        name: "grammar",
        summary: "the format's grammar, in EBNF",
        guide: None,
        spec: &["14. Grammar summary"],
        aliases: &["ebnf"],
        commands: &[],
    },
    Topic {
        name: "limitations",
        summary: "what the format can't do yet",
        guide: None,
        spec: &["15. Known limitations and open questions"],
        aliases: &["limits", "unsupported", "not supported", "open questions"],
        commands: &[],
    },
];

/// The section of a doc with this heading.
fn section(doc: Doc, title: &str) -> Option<Section> {
    sections(doc).into_iter().find(|s| s.title == title)
}

impl Topic {
    pub fn aliases(&self) -> &'static [&'static str] {
        self.aliases
    }

    pub fn commands(&self) -> &'static [&'static str] {
        self.commands
    }

    /// The guide's section, if the topic has one.
    pub fn guide_section(&self) -> Option<Section> {
        self.guide.and_then(|t| section(Doc::Guide, t))
    }

    /// The specification's sections.
    pub fn spec_sections(&self) -> Vec<Section> {
        self.spec
            .iter()
            .filter_map(|t| section(Doc::Spec, t))
            .collect()
    }

    /// What it prints by default.
    pub fn entry(&'static self) -> Entry {
        match self.guide_section() {
            Some(guide) => Entry {
                key: self.name.into(),
                summary: self.summary.into(),
                parts: vec![guide],
                more: self.spec_sections(),
            },
            None => self.spec_entry(),
        }
    }

    /// What it prints with `--spec`: the specification's sections (the
    /// guide's when the specification has none).
    pub fn spec_entry(&'static self) -> Entry {
        let spec = self.spec_sections();
        if spec.is_empty() {
            return Entry {
                more: Vec::new(),
                ..self.entry()
            };
        }
        Entry {
            key: self.name.into(),
            summary: self.summary.into(),
            parts: spec,
            more: Vec::new(),
        }
    }

    /// Whether this section is what the topic stands for: its guide
    /// section, or its one section of the specification.
    fn is(&self, s: &Section) -> bool {
        match s.doc {
            Doc::Guide => self.guide == Some(s.title),
            Doc::Spec => self.spec == [s.title],
        }
    }
}

/// Something to print: a topic, or a section asked for by its heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// What to type after `kaku help` to get it.
    pub key: String,
    /// A topic's summary, or where a section comes from.
    pub summary: String,
    /// The sections it prints.
    pub parts: Vec<Section>,
    /// The specification's sections that say more (printed with `--spec`).
    pub more: Vec<Section>,
}

impl Entry {
    /// The bytes it prints.
    pub fn size(&self) -> usize {
        self.parts.iter().map(|s| s.text.len()).sum()
    }

    /// The text it prints: its sections as written, one after the other.
    pub fn text(&self) -> String {
        self.parts
            .iter()
            .map(|s| s.text.trim_end())
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

/// The answer to `kaku help QUERY`.
#[derive(Debug)]
pub enum Answer {
    /// Print these (one match, or several short ones).
    Show(Vec<Entry>),
    /// Several matches, too long to print together: list them.
    Choose(Vec<Entry>),
    /// Nothing matched: names close to the query, and the sections that
    /// mention its words.
    Unknown {
        near: Vec<Entry>,
        mentions: Vec<Entry>,
    },
}

/// The topics, as `kaku help` lists them (`--spec`: as printed with it).
pub fn topics(spec: bool) -> Vec<Entry> {
    TOPICS
        .iter()
        .map(|t| if spec { t.spec_entry() } else { t.entry() })
        .collect()
}

/// The specification's sections down to `###`, as `kaku help --spec` lists
/// them.
pub fn spec_contents() -> Vec<Entry> {
    sections(Doc::Spec)
        .into_iter()
        .filter(|s| (2..=3).contains(&s.level) && s.number().is_some())
        .map(section_entry)
        .collect()
}

/// The topic a command's help points at.
pub fn for_command(command: &str) -> Option<&'static Topic> {
    TOPICS.iter().find(|t| t.commands.contains(&command))
}

/// Looks up a query: a topic's name or alias, a section number of the
/// specification, or words of a heading (all of them, in any order).
/// Matching ignores case, punctuation and plural `s`.
pub fn answer(query: &str, spec: bool) -> Answer {
    let found = find(query);
    if found.is_empty() {
        return Answer::Unknown {
            near: near(query).into_iter().map(|f| f.entry(spec)).collect(),
            mentions: mentions(query).into_iter().map(|f| f.entry(spec)).collect(),
        };
    }
    let entries: Vec<Entry> = found.into_iter().map(|f| f.entry(spec)).collect();
    if entries.len() == 1 || entries.iter().map(Entry::size).sum::<usize>() <= SHOW_TOGETHER {
        Answer::Show(entries)
    } else {
        Answer::Choose(entries)
    }
}

/// A match: a topic, or a section that is no topic's.
#[derive(Clone, Copy, Debug)]
enum Found {
    Topic(&'static Topic),
    Section(Section),
}

impl Found {
    fn entry(self, spec: bool) -> Entry {
        match self {
            Found::Topic(t) if spec => t.spec_entry(),
            Found::Topic(t) => t.entry(),
            Found::Section(s) => section_entry(s),
        }
    }

    /// What tells two matches apart.
    fn id(&self) -> (&'static str, usize) {
        match self {
            Found::Topic(t) => (t.name, 0),
            Found::Section(s) => (s.doc.file(), s.start),
        }
    }
}

fn section_entry(s: Section) -> Entry {
    Entry {
        key: section_key(&s),
        summary: format!("{}: {}", s.doc.file(), plain(s.title)),
        parts: vec![s],
        more: Vec::new(),
    }
}

/// A heading without its markdown: `6.3 palette` for ``6.3 `palette` ``.
fn plain(title: &str) -> String {
    title.replace('`', "")
}

/// The topic a section stands for, or the section itself.
fn as_found(s: Section) -> Found {
    TOPICS
        .iter()
        .find(|t| t.is(&s))
        .map_or(Found::Section(s), Found::Topic)
}

fn find(query: &str) -> Vec<Found> {
    let q = normalize(query);
    if q.is_empty() {
        return Vec::new();
    }
    let trimmed = query.trim().trim_start_matches('§');
    if number(&format!("{trimmed} ")).is_some() {
        let n = trimmed.trim_end_matches('.');
        return sections(Doc::Spec)
            .into_iter()
            .filter(|s| s.number() == Some(n))
            .map(Found::Section)
            .collect();
    }
    // The topic of that name, then those with that alias: `paths` is the
    // path shape's topic, and the one about paths that reach a shape.
    let named = TOPICS.iter().filter(|t| normalize(t.name) == q);
    let aliased = TOPICS
        .iter()
        .filter(|t| t.aliases.iter().any(|a| normalize(a) == q));
    let topics: Vec<Found> = named.chain(aliased).map(Found::Topic).collect();
    if !topics.is_empty() {
        return topics;
    }
    by_heading(&q)
}

/// The sections whose heading has every word of the query (besides small
/// words such as "and"), as the topics they stand for.
fn by_heading(q: &str) -> Vec<Found> {
    let wanted: Vec<&str> = q.split(' ').filter(|w| !is_small(w)).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let matching: Vec<Section> = [Doc::Guide, Doc::Spec]
        .into_iter()
        .flat_map(sections)
        .filter(|s| s.level > 1)
        .filter(|s| {
            let words = normalize(s.title);
            let words: HashSet<&str> = words.split(' ').collect();
            wanted.iter().all(|w| words.contains(w))
        })
        .collect();
    // A section inside another that matches is printed with it.
    let outer = matching
        .iter()
        .filter(|s| !matching.iter().any(|o| o.contains(s)));
    dedupe(outer.map(|s| as_found(*s)))
}

fn dedupe(found: impl Iterator<Item = Found>) -> Vec<Found> {
    let mut seen = HashSet::new();
    found.filter(|f| seen.insert(f.id())).collect()
}

/// What to type to get exactly this section: its number, the name of the
/// topic it stands for, or the fewest first words of its heading that find
/// only it.
fn section_key(s: &Section) -> String {
    if let Some(n) = s.number() {
        return n.into();
    }
    if let Some(t) = TOPICS.iter().find(|t| t.is(s)) {
        return t.name.into();
    }
    let title = plain(s.title).replace(':', "");
    let words: Vec<&str> = title.split_whitespace().collect();
    for k in 1..=words.len() {
        let key = words[..k].join(" ");
        if is_small(&normalize(words[k - 1])) {
            continue;
        }
        if let [Found::Section(found)] = find(&key).as_slice()
            && found == s
        {
            return key.to_lowercase();
        }
    }
    title.to_lowercase()
}

/// Words that don't pick a heading: "rows and columns" is "rows columns".
fn is_small(word: &str) -> bool {
    matches!(
        word,
        "" | "a"
            | "an"
            | "and"
            | "the"
            | "of"
            | "in"
            | "on"
            | "to"
            | "for"
            | "with"
            | "how"
            | "what"
    )
}

/// A query or a name as words: lower case, split at anything that is not a
/// letter or a digit, without a plural `s`, joined by single spaces.
fn normalize(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(singular)
        .collect::<Vec<_>>()
        .join(" ")
}

fn singular(word: &str) -> String {
    if word.len() > 4
        && let Some(stem) = word.strip_suffix("ies")
    {
        return format!("{stem}y");
    }
    if word.len() > 3 && word.ends_with('s') && !word.ends_with("ss") {
        return word[..word.len() - 1].into();
    }
    word.into()
}

/// Names close to a mistyped query: topics and aliases a typo or two away,
/// or that start with it, and the same for the words of headings.
fn near(query: &str) -> Vec<Found> {
    let q = normalize(query);
    if q.is_empty() {
        return Vec::new();
    }
    let allowed = match q.chars().count() {
        0..=5 => 1,
        6..=9 => 2,
        _ => 3,
    };
    let mut candidates: Vec<(usize, Found)> = Vec::new();
    let mut consider = |name: &str, found: Found| {
        let name = normalize(name);
        let d = distance(&q, &name);
        if d <= allowed {
            candidates.push((d, found));
        } else if q.chars().count() >= 3 && name.starts_with(&q) {
            candidates.push((allowed + 1, found));
        }
    };
    for t in TOPICS {
        consider(t.name, Found::Topic(t));
        for a in t.aliases {
            consider(a, Found::Topic(t));
        }
    }
    for s in [Doc::Guide, Doc::Spec].into_iter().flat_map(sections) {
        if s.level > 1 {
            for word in plain(s.title).split(|c: char| !c.is_alphanumeric()) {
                if word.chars().count() >= 4 {
                    consider(word, as_found(s));
                }
            }
        }
    }
    // Only the closest: one typo away beats two.
    let best = candidates.iter().map(|(d, _)| *d).min();
    candidates.retain(|(d, _)| Some(*d) == best);
    dedupe(candidates.into_iter().map(|(_, f)| f))
        .into_iter()
        .take(5)
        .collect()
}

/// The sections whose own text has every word of the query, the most
/// mentions first.
fn mentions(query: &str) -> Vec<Found> {
    let q = normalize(query);
    let wanted: Vec<&str> = q.split(' ').filter(|w| !is_small(w)).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut counted: Vec<(usize, Section)> = [Doc::Guide, Doc::Spec]
        .into_iter()
        .flat_map(sections)
        .filter(|s| s.level > 1 && s.title != "Contents")
        .filter_map(|s| {
            let text = normalize(s.own_text());
            let words: Vec<&str> = text.split(' ').collect();
            let counts: Vec<usize> = wanted
                .iter()
                .map(|w| words.iter().filter(|x| *x == w).count())
                .collect();
            counts
                .iter()
                .all(|&n| n > 0)
                .then(|| (counts.iter().sum(), s))
        })
        .collect();
    // The most mentions first; among equals, the guide before the
    // specification, in the docs' order.
    counted.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    dedupe(counted.into_iter().map(|(_, s)| as_found(s)))
        .into_iter()
        .take(5)
        .collect()
}

/// Edits (insert, delete, change, swap two letters) from one word to another.
pub(crate) fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "# Title\n\nIntro.\n\n## One\n\nText.\n\n```\n# a comment, not a heading\n```\n\n### 1.1 Sub\n\nMore.\n\n## 2. Two\n\nLast.\n";

    fn shown(q: &str) -> Vec<String> {
        match answer(q, false) {
            Answer::Show(entries) => entries.into_iter().map(|e| e.key).collect(),
            other => panic!("{q}: {other:?}"),
        }
    }

    #[test]
    fn headings_outside_code_make_sections() {
        let s = parse(Doc::Guide, DOC);
        let titles: Vec<_> = s.iter().map(|s| (s.level, s.title)).collect();
        assert_eq!(
            titles,
            [(1, "Title"), (2, "One"), (3, "1.1 Sub"), (2, "2. Two")]
        );
        // A section runs to the next heading of its level or higher, so it
        // holds its subsections; its own text stops at the first of them.
        assert!(s[1].text.starts_with("## One\n"));
        assert!(s[1].text.contains("# a comment") && s[1].text.ends_with("More.\n\n"));
        assert!(s[1].own_text().ends_with("```\n\n"));
        assert_eq!(s[3].text, "## 2. Two\n\nLast.\n");
        assert_eq!(s[0].text, DOC);
        assert!(s[0].contains(&s[2]) && s[1].contains(&s[2]) && !s[3].contains(&s[2]));
        assert_eq!(s[2].number(), Some("1.1"));
        assert_eq!(s[3].number(), Some("2"));
        assert_eq!(s[1].number(), None);
        assert_eq!(number("2026 plans"), Some("2026"));
        assert_eq!(number("1.x Sub"), None);
    }

    #[test]
    fn every_topic_finds_its_sections() {
        for t in TOPICS {
            if let Some(title) = t.guide {
                let found = sections(Doc::Guide)
                    .into_iter()
                    .filter(|s| s.title == title)
                    .count();
                assert_eq!(found, 1, "{}: kaku.md has no single '{title}'", t.name);
            }
            for title in t.spec {
                let found = sections(Doc::Spec)
                    .into_iter()
                    .filter(|s| s.title == *title)
                    .count();
                assert_eq!(found, 1, "{}: spec.md has no single '{title}'", t.name);
            }
            assert!(t.guide.is_some() || !t.spec.is_empty(), "{}", t.name);
        }
    }

    #[test]
    fn every_guide_section_is_a_topic() {
        for s in sections(Doc::Guide).iter().filter(|s| s.level == 2) {
            assert!(
                TOPICS.iter().any(|t| t.guide == Some(s.title)),
                "kaku.md's '{}' is no topic's: add it to TOPICS",
                s.title
            );
        }
    }

    #[test]
    fn names_and_aliases_are_distinct() {
        let mut names = HashSet::new();
        for t in TOPICS {
            assert!(names.insert(normalize(t.name)), "two topics {}", t.name);
        }
        // A name may also be another topic's alias (both are printed), but
        // an alias is one topic's.
        let mut aliases = HashSet::new();
        for t in TOPICS {
            for a in t.aliases {
                let a = normalize(a);
                assert!(a != normalize(t.name), "{}: alias {a} is its name", t.name);
                assert!(aliases.insert(a.clone()), "the alias {a} is given twice");
            }
        }
    }

    #[test]
    fn topics_by_name_and_alias() {
        assert_eq!(shown("variants"), ["variants"]);
        assert_eq!(shown("Variant"), ["variants"]);
        assert_eq!(shown("LAYOUTS"), ["layout"]);
        assert_eq!(shown("Dark-Mode"), ["themes"]);
        assert_eq!(shown("typography"), ["text"]);
        assert_eq!(shown("properties"), ["variants"]);
        assert_eq!(shown("align-items"), ["layout"]);
        // A name that is another topic's alias prints both, as they are short.
        assert_eq!(shown("paths"), ["path", "names"]);
        // The guide by default, with the specification's sections to follow.
        let Answer::Show(e) = answer("variants", false) else {
            panic!()
        };
        assert_eq!(e[0].parts[0].doc, Doc::Guide);
        assert_eq!(e[0].more[0].title, "10.4 Variants");
        assert!(e[0].text().starts_with("## Variants\n"));
        let Answer::Show(e) = answer("variants", true) else {
            panic!()
        };
        assert_eq!(e[0].parts[0].title, "10.4 Variants");
        assert!(e[0].more.is_empty());
    }

    #[test]
    fn sections_by_heading_and_number() {
        assert_eq!(shown("override targets"), ["10.3"]);
        assert_eq!(shown("board options"), ["board options"]);
        assert_eq!(shown("Rows and columns"), ["rows and columns"]);
        assert_eq!(shown("10.4"), ["10.4"]);
        assert_eq!(shown("10."), ["10"]);
        // Headings that stand for a topic give the topic, once.
        assert_eq!(shown("design tokens"), ["tokens"]);
        assert_eq!(shown("Grids"), ["grid"]);
        let Answer::Show(e) = answer("7.5", false) else {
            panic!()
        };
        assert_eq!(e[0].parts[0].title, "7.5 Text");
        // Too much to print together: listed.
        let Answer::Choose(e) = answer("statements", false) else {
            panic!()
        };
        let keys: Vec<_> = e.iter().map(|e| e.key.as_str()).collect();
        assert_eq!(keys, ["4", "6", "7.1"]);
    }

    #[test]
    fn every_section_key_finds_its_section() {
        for s in sections(Doc::Spec).into_iter().filter(|s| s.level > 1) {
            let key = section_key(&s);
            let Answer::Show(e) = answer(&key, false) else {
                panic!("{key} finds several sections")
            };
            assert!(
                e.iter()
                    .any(|e| e.parts.contains(&s) || e.more.contains(&s)),
                "{key} doesn't find {}",
                s.title
            );
        }
    }

    #[test]
    fn unknown_topics_suggest_the_closest() {
        let near_keys = |q: &str| match answer(q, false) {
            Answer::Unknown { near, .. } => near.into_iter().map(|e| e.key).collect::<Vec<_>>(),
            other => panic!("{q}: {other:?}"),
        };
        assert_eq!(near_keys("varaints")[0], "variants");
        assert_eq!(near_keys("layuot")[0], "layout");
        assert_eq!(near_keys("gradeint")[0], "gradients");
        assert_eq!(near_keys("compo")[0], "components");
        assert!(near_keys("nonsense").is_empty());
        // Words no heading has: the sections that mention them.
        let Answer::Unknown { mentions, .. } = answer("byte-order mark", false) else {
            panic!()
        };
        assert_eq!(mentions[0].key, "2");
        let Answer::Unknown { near, mentions } = answer("xyzzy", false) else {
            panic!()
        };
        assert!(near.is_empty() && mentions.is_empty());
    }

    #[test]
    fn words_match_without_case_punctuation_or_plurals() {
        assert_eq!(normalize("Sizing: `w=` and `h=`"), "sizing w and h");
        assert_eq!(normalize("Properties"), normalize("property"));
        assert_eq!(normalize("Colours"), "colour");
        assert_eq!(normalize("class"), "class");
        assert_eq!(distance("varaint", "variant"), 1);
        assert_eq!(distance("kitten", "sitting"), 3);
    }

    #[test]
    fn commands_point_at_topics() {
        assert_eq!(for_command("lint").map(|t| t.name), Some("checks"));
        assert_eq!(for_command("figma").map(|t| t.name), Some("export"));
        assert!(for_command("serve").is_none());
    }
}

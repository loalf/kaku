//! `import`: palettes, styles, components and design tokens shared between
//! .kaku files.
//!
//! [`load`] parses a drawing and the files it imports (and those they
//! import), and merges them into one [`Doc`], which compiles like a drawing
//! that defines everything itself. Each imported file's lines are numbered
//! after those of the files read before it, so one number still says where
//! a shape, a token or a finding comes from; [`Sources`] maps it back to the
//! file and its own line.
//!
//! The drawing gets every imported definition, imported files' first and in
//! the order they are imported, so its own token sets come after theirs and
//! override them. Of the imported components, those it uses (directly or
//! inside other components) are drawn, as their mains, on a page per
//! imported file after the drawing's own. Shapes in an imported file that
//! are not components are left out.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use super::parse::{self, Doc, Import, Kind, Node, PageDef};
use crate::diag::Diag;

/// An imported file a drawing's lines come from.
#[derive(Debug, Clone)]
struct Source {
    /// The file, as a path from the current folder (or absolute).
    file: String,
    /// Its folder, which paths in it are relative to.
    dir: PathBuf,
    /// Its lines are numbered `first + 1 ..= first + len`.
    first: usize,
    len: usize,
    /// The line of the drawing's own `import` that brought it in.
    via: usize,
}

/// Which imported file each of a drawing's line numbers is in. Lines not in
/// one are the drawing's own.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    files: Vec<Source>,
    /// The folder the drawing's own paths are relative to, once
    /// [`load`] has been told it.
    base: Option<PathBuf>,
}

impl Sources {
    /// The folder the drawing's own paths (images, imports) are relative
    /// to: `None` for a drawing parsed without [`load`].
    pub fn base_dir(&self) -> Option<&Path> {
        self.base.as_deref()
    }

    fn find(&self, line: usize) -> Option<&Source> {
        self.files
            .iter()
            .find(|s| line > s.first && line <= s.first + s.len)
    }

    /// The imported files, in the order they were read, as paths from the
    /// current folder.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.files.iter().map(|s| s.file.as_str())
    }

    /// For a line of an imported file: the file, the line in it, and the
    /// line of the drawing's `import` that brought it in. `None` for the
    /// drawing's own lines.
    pub fn locate(&self, line: usize) -> Option<(&str, usize, usize)> {
        self.find(line)
            .map(|s| (s.file.as_str(), line - s.first, s.via))
    }

    /// The folder paths written on `line` are relative to, when the line is
    /// in an imported file.
    pub fn dir(&self, line: usize) -> Option<&Path> {
        self.find(line).map(|s| s.dir.as_path())
    }

    /// `line N` for the drawing's own lines, `FILE:N` for an imported
    /// file's, for messages that point at another line.
    pub fn place(&self, line: usize) -> String {
        match self.locate(line) {
            Some((file, l, _)) => format!("{file}:{l}"),
            None => format!("line {line}"),
        }
    }

    /// Point a finding in an imported file at that file and line, and its
    /// `line` at the `import` that brought it in.
    pub fn relocate(&self, d: &mut Diag) {
        if d.imported.is_some() {
            return;
        }
        if let Some((file, l, via)) = d.line.and_then(|l| self.locate(l)) {
            d.imported = Some((file.to_string(), l));
            d.line = Some(via);
        }
    }

    pub fn relocate_all(&self, diags: &mut [Diag]) {
        for d in diags {
            self.relocate(d);
        }
    }
}

/// A drawing and the files it imports, merged. `path` is the drawing's file,
/// when there is one, and `base_dir` the folder its imports are relative to.
/// Errors in imported files point at them (see [`Sources::relocate`]).
pub fn load(src: &str, path: Option<&Path>, base_dir: &Path) -> Result<Doc, Vec<Diag>> {
    let mut main = parse::parse_from(src, 0, false)?;
    main.sources.base = Some(base_dir.to_path_buf());
    if main.imports.is_empty() {
        return Ok(main);
    }
    let mut loader = Loader {
        sources: Sources {
            files: Vec::new(),
            base: Some(base_dir.to_path_buf()),
        },
        next: src.lines().count(),
        chain: Vec::new(),
        seen: HashSet::new(),
        libs: Vec::new(),
        errors: Vec::new(),
    };
    if let Some(p) = path {
        let shown = p.display().to_string();
        loader
            .chain
            .push((p.canonicalize().unwrap_or_else(|_| p.to_path_buf()), shown));
    }
    for imp in &main.imports {
        loader.import(base_dir, imp, imp.line);
    }
    let Loader {
        sources,
        libs,
        mut errors,
        ..
    } = loader;
    let doc = merge(main, libs, &sources, &mut errors);
    if errors.is_empty() {
        Ok(doc)
    } else {
        sources.relocate_all(&mut errors);
        Err(errors)
    }
}

/// The files `src` imports (relative to `base_dir`), and those they
/// import, found by their `import` lines alone: also when a file has errors,
/// or is missing, so that a preview can watch them all.
pub fn imported_files(src: &str, base_dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut seen = HashSet::new();
    let mut todo: Vec<(PathBuf, String)> = import_paths(src)
        .map(|p| (base_dir.to_path_buf(), p))
        .collect();
    todo.reverse();
    while let Some((dir, rel)) = todo.pop() {
        let path = join(&dir, &rel);
        if !seen.insert(path.canonicalize().unwrap_or_else(|_| path.clone())) {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&path) {
            let dir = match path.parent() {
                Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
                _ => PathBuf::from("."),
            };
            let mut inner: Vec<_> = import_paths(&text).map(|p| (dir.clone(), p)).collect();
            inner.reverse();
            todo.extend(inner);
        }
        out.push(path);
    }
    out
}

/// The paths of the `import` lines of `src`, read roughly: quoted, or up to
/// the first space.
fn import_paths(src: &str) -> impl Iterator<Item = String> + '_ {
    src.lines().filter_map(|line| {
        let rest = line.strip_prefix("import")?;
        if !rest.starts_with([' ', '\t']) {
            return None;
        }
        let rest = rest.trim_start();
        let path = match rest.strip_prefix('"') {
            Some(q) => q.split('"').next()?,
            None => rest.split_whitespace().next()?,
        };
        (!path.is_empty()).then(|| path.to_string())
    })
}

/// An imported file, parsed, and which of [`Sources`]' files it is.
struct Lib {
    doc: Doc,
    source: usize,
}

struct Loader {
    sources: Sources,
    /// Lines numbered so far.
    next: usize,
    /// The files being read, the drawing first: an import of one of them
    /// is a loop. Each canonical path, and as it is shown.
    chain: Vec<(PathBuf, String)>,
    /// Files read already, by canonical path: imported again, they add
    /// nothing.
    seen: HashSet<PathBuf>,
    /// The files read, each after the files it imports.
    libs: Vec<Lib>,
    errors: Vec<Diag>,
}

impl Loader {
    /// Read the file `imp` names, relative to `dir`, and the files it
    /// imports. `via` is the drawing's line that led here.
    fn import(&mut self, dir: &Path, imp: &Import, via: usize) {
        let err = |msg: String| Diag::error(imp.line, msg);
        if !Path::new(&imp.path)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("kaku"))
        {
            self.errors.push(err(format!(
                "only .kaku files can be imported, not '{}'",
                imp.path
            )));
            return;
        }
        let path = join(dir, &imp.path);
        let shown = path.display().to_string();
        let canonical = match path.canonicalize() {
            Ok(c) => c,
            Err(e) => {
                self.errors
                    .push(err(format!("cannot import '{}': {e}", imp.path)));
                return;
            }
        };
        if let Some(i) = self.chain.iter().position(|(p, _)| *p == canonical) {
            let mut names: Vec<&str> = self.chain[i..].iter().map(|(_, s)| s.as_str()).collect();
            names.push(&shown);
            self.errors.push(err(format!(
                "'{}' imports itself: {}",
                imp.path,
                names.join(" → ")
            )));
            return;
        }
        if !self.seen.insert(canonical.clone()) {
            return;
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                self.errors
                    .push(err(format!("cannot import '{}': {e}", imp.path)));
                return;
            }
        };
        let first = self.next;
        self.next += text.lines().count();
        let lib_dir = match path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        self.sources.files.push(Source {
            file: shown.clone(),
            dir: lib_dir.clone(),
            first,
            len: text.lines().count(),
            via,
        });
        let source = self.sources.files.len() - 1;
        let doc = match parse::parse_from(&text, first, true) {
            Ok(d) => d,
            Err(e) => {
                self.errors.extend(e);
                return;
            }
        };
        self.chain.push((canonical, shown));
        for inner in &doc.imports {
            self.import(&lib_dir, inner, via);
        }
        self.chain.pop();
        self.libs.push(Lib { doc, source });
    }
}

/// `rel` from `dir`, without `.` parts, and `..` taken back where it can
/// be, so the file shows as it would be typed.
fn join(dir: &Path, rel: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for c in dir.join(rel).components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir
                if matches!(out.components().next_back(), Some(Component::Normal(_))) =>
            {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// An imported file's page of components.
struct LibPage {
    name: String,
    /// The drawing's `import` line that brought the file in.
    via: usize,
    /// Its components, each with the background of the page it is on.
    nodes: Vec<(Node, Option<String>)>,
}

/// The components a drawing's shapes use by name, directly or inside other
/// components.
fn uses(nodes: &[Node], out: &mut Vec<String>) {
    for n in nodes {
        if n.kind == Kind::Use {
            out.push(n.name.clone());
        }
        uses(&n.children, out);
    }
}

/// The drawing with the definitions of `libs`. A name defined in two files
/// is an error, reported where it is defined last.
fn merge(main: Doc, libs: Vec<Lib>, sources: &Sources, errors: &mut Vec<Diag>) -> Doc {
    let lib_count = libs.len();
    let mut doc = Doc {
        file_name: main.file_name.clone(),
        imports: main.imports.clone(),
        ..Doc::default()
    };
    let also = |line: usize| format!("is also defined on {}", sources.place(line));
    // Component names, and where they are defined.
    let mut components: HashMap<String, usize> = HashMap::new();
    // Each imported file's components, in order, with the background of
    // the page each is on, and the name of the page they go on.
    let mut lib_pages: Vec<LibPage> = Vec::new();
    let parts = libs
        .into_iter()
        .map(|lib| (Some(lib.source), lib.doc))
        .chain(std::iter::once((None, main)));
    for (source, part) in parts {
        let mut palette: Vec<_> = part.palette.into_iter().collect();
        palette.sort_by_key(|(_, (_, line))| *line);
        for (name, (value, line)) in palette {
            match doc.palette.get(&name) {
                Some((_, other)) => errors.push(Diag::error(
                    line,
                    format!("palette colour '{name}' {}", also(*other)),
                )),
                None => {
                    doc.palette.insert(name, (value, line));
                }
            }
        }
        let mut styles: Vec<_> = part.styles.into_iter().collect();
        styles.sort_by_key(|(_, s)| s.line);
        for (name, style) in styles {
            match doc.styles.get(&name) {
                Some(other) => errors.push(Diag::error(
                    style.line,
                    format!("style '{name}' {}", also(other.line)),
                )),
                None => {
                    doc.styles.insert(name, style);
                }
            }
        }
        let before = doc.token_sets.len();
        for set in part.token_sets {
            if let Some(other) = doc.token_sets[..before].iter().find(|s| s.name == set.name) {
                errors.push(Diag::error(
                    set.line,
                    format!("token set '{}' {}", set.name, also(other.line)),
                ));
            } else {
                doc.token_sets.push(set);
            }
        }
        let before = doc.themes.len();
        for theme in part.themes {
            if let Some(other) = doc.themes[..before]
                .iter()
                .find(|t| t.group == theme.group && t.name == theme.name)
            {
                let full = if theme.group.is_empty() {
                    theme.name.clone()
                } else {
                    format!("{}/{}", theme.group, theme.name)
                };
                errors.push(Diag::error(
                    theme.line,
                    format!("theme '{full}' {}", also(other.line)),
                ));
            } else {
                doc.themes.push(theme);
            }
        }
        let earlier = components.clone();
        let defined = part
            .pages
            .iter()
            .flat_map(|p| &p.nodes)
            .filter(|n| n.kind == Kind::Component);
        for n in defined {
            match earlier.get(&n.name) {
                Some(other) => errors.push(Diag::error(
                    n.line,
                    format!("component '{}' {}", n.name, also(*other)),
                )),
                None => {
                    components.entry(n.name.clone()).or_insert(n.line);
                }
            }
        }
        match source {
            Some(source) => {
                let file = &sources.files[source];
                let name = part.file_name.clone().unwrap_or_else(|| {
                    Path::new(&file.file)
                        .file_stem()
                        .map_or_else(|| file.file.clone(), |s| s.to_string_lossy().into())
                });
                let nodes = part
                    .pages
                    .into_iter()
                    .flat_map(|p| {
                        let bg = p.background;
                        p.nodes.into_iter().map(move |n| (n, bg.clone()))
                    })
                    .filter(|(n, _)| n.kind == Kind::Component)
                    .collect();
                lib_pages.push(LibPage {
                    name,
                    via: file.via,
                    nodes,
                });
            }
            None => doc.pages = part.pages,
        }
    }
    debug_assert_eq!(lib_pages.len(), lib_count);

    // The imported components the drawing uses, and those they use.
    let by_name: HashMap<&str, &Node> = lib_pages
        .iter()
        .flat_map(|p| &p.nodes)
        .map(|(n, _)| (n.name.as_str(), n))
        .collect();
    let mut todo = Vec::new();
    for page in &doc.pages {
        uses(&page.nodes, &mut todo);
    }
    let mut used = HashSet::new();
    while let Some(name) = todo.pop() {
        if let Some(n) = by_name.get(name.as_str())
            && used.insert(name)
        {
            uses(&n.children, &mut todo);
        }
    }
    for page in lib_pages {
        let nodes: Vec<(Node, Option<String>)> = page
            .nodes
            .into_iter()
            .filter(|(n, _)| used.contains(&n.name))
            .collect();
        // The background of the first one's page: components are designed
        // on it, and lint checks them against it.
        let Some(background) = nodes.first().map(|(_, bg)| bg.clone()) else {
            continue;
        };
        doc.pages.push(PageDef {
            name: page.name,
            line: page.via,
            background,
            nodes: nodes.into_iter().map(|(n, _)| n).collect(),
            notes: Vec::new(),
        });
    }
    doc.sources = sources.clone();
    doc
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of .kaku files for a test, written fresh.
    fn files(test: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kaku-import-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (name, text) in files {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }

    fn load_file(dir: &Path, name: &str) -> Result<Doc, Vec<Diag>> {
        let path = dir.join(name);
        let src = std::fs::read_to_string(&path).unwrap();
        load(&src, Some(&path), path.parent().unwrap())
    }

    fn messages(diags: &[Diag]) -> Vec<String> {
        diags
            .iter()
            .map(|d| {
                let (file, line) = match &d.imported {
                    Some((f, l)) => (
                        Path::new(f).file_name().unwrap().to_string_lossy().into(),
                        *l,
                    ),
                    None => ("main".to_string(), d.line.unwrap_or(0)),
                };
                format!("{file}:{line}: {}", d.msg)
            })
            .collect()
    }

    const LIB: &str = "\
palette brand=#D02425
tokens Base
  color color ink=#222222
style label size=12
component Badge 80x24 brand
  text Label \"New\" {color.ink} style=label
component Card 200x100 white
  use Badge 8,8
component Unused 10x10 brand
board Sheet 300x300
  use Card 0,0
";

    #[test]
    fn imports_definitions_and_the_components_used() {
        let dir = files(
            "definitions",
            &[
                ("lib/brand.kaku", LIB),
                (
                    "home.kaku",
                    "import \"lib/brand.kaku\"\ntokens Local\n  color color ink=#000000\nboard Home 400x300 brand\n  use Card 0,0\n",
                ),
            ],
        );
        let doc = load_file(&dir, "home.kaku").unwrap();
        assert!(doc.palette.contains_key("brand"));
        assert!(doc.styles.contains_key("label"));
        // The imported set first: the drawing's own override it.
        let sets: Vec<&str> = doc.token_sets.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(sets, ["Base", "Local"]);
        // Card, and the Badge inside it, on a page named after the file;
        // not Unused, nor the library's own boards.
        let pages: Vec<(&str, Vec<&str>)> = doc
            .pages
            .iter()
            .map(|p| {
                (
                    p.name.as_str(),
                    p.nodes.iter().map(|n| n.name.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            pages,
            [("Page 1", vec!["Home"]), ("brand", vec!["Badge", "Card"])]
        );
        // Lines of the library map back to it, and to the import line.
        let badge = &doc.pages[1].nodes[0];
        let (file, line, via) = doc.sources.locate(badge.line).unwrap();
        assert!(file.ends_with("lib/brand.kaku"), "{file}");
        assert_eq!((line, via), (5, 1));
        assert_eq!(doc.sources.dir(badge.line), Some(dir.join("lib").as_path()));
        assert_eq!(doc.sources.locate(4), None);
    }

    #[test]
    fn nested_imports_are_relative_to_their_file_and_read_once() {
        let dir = files(
            "nested",
            &[
                ("ds/tokens.kaku", "tokens Base\n  color color ink=#222222\n"),
                (
                    "ds/components.kaku",
                    "import \"tokens.kaku\"\ncomponent Chip 40x20 {color.ink}\n",
                ),
                (
                    "home.kaku",
                    "import \"ds/tokens.kaku\"\nimport \"ds/components.kaku\"\nboard B 100x100\n  use Chip 0,0\n",
                ),
            ],
        );
        let doc = load_file(&dir, "home.kaku").unwrap();
        assert_eq!(doc.token_sets.len(), 1);
        assert_eq!(doc.pages[1].name, "components");
        // The nested file's lines point at the drawing's second import.
        let chip = &doc.pages[1].nodes[0];
        assert_eq!(doc.sources.locate(chip.line).unwrap().2, 2);
    }

    #[test]
    fn a_name_defined_twice_is_an_error_where_it_is_defined_last() {
        let dir = files(
            "clashes",
            &[
                ("brand.kaku", LIB),
                (
                    "home.kaku",
                    "import \"brand.kaku\"\npalette brand=#000000\nstyle label size=14\ntokens Base\n  color color x=#000000\ncomponent Badge 10x10\nboard B 10x10\n",
                ),
            ],
        );
        let errors = load_file(&dir, "home.kaku").unwrap_err();
        let shown = messages(&errors);
        let lib = dir.join("brand.kaku").display().to_string();
        assert_eq!(
            shown,
            [
                format!("main:2: palette colour 'brand' is also defined on {lib}:1"),
                format!("main:3: style 'label' is also defined on {lib}:4"),
                format!("main:4: token set 'Base' is also defined on {lib}:2"),
                format!("main:6: component 'Badge' is also defined on {lib}:5"),
            ]
        );
    }

    #[test]
    fn errors_in_an_imported_file_point_at_it() {
        let dir = files(
            "errors",
            &[
                ("bad.kaku", "palette x=#000000\nrect\n"),
                ("home.kaku", "\nimport bad.kaku\nboard B 10x10\n"),
            ],
        );
        let errors = load_file(&dir, "home.kaku").unwrap_err();
        assert_eq!(errors[0].line, Some(2));
        assert_eq!(
            messages(&errors)[0],
            "bad.kaku:2: rect needs a name first, e.g. 'rect Body ...' (quote names with spaces)"
        );
    }

    #[test]
    fn missing_files_loops_and_other_formats_are_errors() {
        let dir = files(
            "loops",
            &[
                ("a.kaku", "import \"b.kaku\"\n"),
                ("b.kaku", "import \"a.kaku\"\n"),
                (
                    "home.kaku",
                    "import \"a.kaku\"\nimport \"gone.kaku\"\nimport \"x.penpot\"\nboard B 10x10\n",
                ),
            ],
        );
        let shown = messages(&load_file(&dir, "home.kaku").unwrap_err());
        assert_eq!(shown.len(), 3, "{shown:?}");
        assert!(
            shown[0].starts_with("b.kaku:1: 'a.kaku' imports itself: "),
            "{shown:?}"
        );
        assert_eq!(shown[0].matches(" → ").count(), 2, "{shown:?}");
        assert!(shown[1].starts_with("main:2: cannot import 'gone.kaku': "));
        assert_eq!(
            shown[2],
            "main:3: only .kaku files can be imported, not 'x.penpot'"
        );
        // A file that imports the drawing is a loop too.
        let dir = files(
            "self",
            &[
                ("lib.kaku", "import \"home.kaku\"\n"),
                ("home.kaku", "import \"lib.kaku\"\nboard B 10x10\n"),
            ],
        );
        let shown = messages(&load_file(&dir, "home.kaku").unwrap_err());
        assert!(shown[0].contains("'home.kaku' imports itself"), "{shown:?}");
    }

    #[test]
    fn imported_files_are_found_also_when_broken_or_missing() {
        let dir = files(
            "watch",
            &[
                ("ds/a.kaku", "import \"b.kaku\" # tokens\nrect\n"),
                ("ds/b.kaku", "import \"a.kaku\"\n"),
                (
                    "home.kaku",
                    "import ds/a.kaku\nimport \"gone.kaku\"\n  import \"no.kaku\"\nboard B 1x1\n",
                ),
            ],
        );
        let src = std::fs::read_to_string(dir.join("home.kaku")).unwrap();
        assert_eq!(
            imported_files(&src, &dir),
            [
                dir.join("ds/a.kaku"),
                dir.join("ds/b.kaku"),
                dir.join("gone.kaku")
            ]
        );
    }

    #[test]
    fn join_shows_paths_as_typed() {
        assert_eq!(join(Path::new("."), "a.kaku"), Path::new("a.kaku"));
        assert_eq!(
            join(Path::new("art"), "../ds/a.kaku"),
            Path::new("ds/a.kaku")
        );
        assert_eq!(join(Path::new("."), "../a.kaku"), Path::new("../a.kaku"));
        assert_eq!(join(Path::new("art"), "/x/a.kaku"), Path::new("/x/a.kaku"));
    }
}

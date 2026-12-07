//! Attaching `note`, `on` and `when` lines to the shapes they are about, and
//! checking the boards they lead to.

use super::*;

impl Compiler<'_> {
    /// Give `it`, built from `n`, the lines written under `n`: on itself,
    /// or with a path on a shape below it (in a copy, a shape of the
    /// component). A copy already has its main's lines; its own change them.
    pub(super) fn annotate(&mut self, it: &mut Item, n: &Node) {
        for a in &n.notes {
            let mut a = a.clone();
            let path = a.path.take();
            if let Some(p) = &path
                && it.find_mut(p).is_none()
            {
                self.no_target(it, n, p, a.line);
                continue;
            }
            if let Some(Action::Set(props)) = a.action() {
                let comp = match &path {
                    Some(p) => it
                        .find_mut(p)
                        .and_then(|t| t.link.comp.clone())
                        .and_then(|k| self.comp_meta.get(&k))
                        .map(|m| m.name.clone()),
                    None if matches!(n.kind, Kind::Component | Kind::Use) => Some(n.name.clone()),
                    None => None,
                };
                if let Err(e) = self.check_set(comp.as_deref(), props) {
                    self.err(a.line, e);
                    continue;
                }
            }
            let target = match &path {
                Some(p) => it.find_mut(p).expect("found above"),
                None => &mut *it,
            };
            notes::merge(&mut target.notes, a);
        }
    }

    fn no_target(&mut self, it: &Item, n: &Node, path: &str, line: usize) {
        if n.kind == Kind::Use {
            self.no_child(it, &n.name, path, line);
            return;
        }
        let mut names = Vec::new();
        it.descendant_names(&mut names);
        names.dedup();
        let has = if names.is_empty() {
            "it has no shapes".to_string()
        } else {
            format!("it has: {}", names.join(", "))
        };
        self.err(
            line,
            format!(
                "{} '{}' has no shape named '{path}' ({has})",
                n.kind.keyword(),
                n.name
            ),
        );
    }

    /// `set PROP=VALUE`: the component must have variants with that value.
    fn check_set(&self, comp: Option<&str>, props: &[(String, String)]) -> Result<(), String> {
        let Some(comp) = comp else {
            return Err(
                "'set' turns a copy into another variant: write it under a component with variants, a copy of one, or give the path of a copy"
                    .into(),
            );
        };
        let Some(set) = self.sets.get(comp) else {
            return Err(format!(
                "'set' needs variants, and component '{comp}' has none"
            ));
        };
        for (k, v) in props {
            let Some(j) = set.props.iter().position(|p| p == k) else {
                return Err(format!(
                    "component '{comp}' has no variant property '{k}' (it has: {})",
                    set.props.join(", ")
                ));
            };
            if !set.values.iter().any(|vals| vals[j] == *v) {
                let mut have: Vec<&str> = set.values.iter().map(|vals| vals[j].as_str()).collect();
                have.dedup();
                return Err(format!(
                    "component '{comp}' has no variant with {k}={v} ({k} is {})",
                    have.join(", ")
                ));
            }
        }
        Ok(())
    }

    /// Point every `go` and `open` at the screen it names, and check that
    /// each flow starts once.
    pub(super) fn resolve_targets(&mut self, annotations: &mut Annotations) {
        let screens = std::mem::take(&mut annotations.screens);
        let lookup = Annotations {
            screens,
            ..Annotations::default()
        };
        for a in annotations.shapes.values_mut().flatten() {
            let line = a.line;
            let Some(t) = a.action_mut().and_then(Action::target_mut) else {
                continue;
            };
            match lookup.find_screens(&t.name).as_slice() {
                [one] => t.id = one.id.clone(),
                [] => {
                    let names: Vec<&str> = lookup.screens.iter().map(|s| s.name.as_str()).collect();
                    let known = if names.is_empty() {
                        "the drawing has no top-level boards".to_string()
                    } else {
                        format!("boards: {}", known_names(names, &t.name))
                    };
                    self.err(
                        line,
                        format!("no top-level board named '{}' to lead to ({known})", t.name),
                    );
                }
                many => {
                    let pages: Vec<String> = many
                        .iter()
                        .map(|s| format!("\"{}/{}\"", s.page, s.name))
                        .collect();
                    self.err(
                        line,
                        format!(
                            "several boards are named '{}': name the page too ({})",
                            t.name,
                            pages.join(" or ")
                        ),
                    );
                }
            }
        }
        let mut flows: HashMap<&str, usize> = HashMap::new();
        let mut twice = Vec::new();
        for s in &lookup.screens {
            if let Some(f) = &s.start
                && let Some(first) = flows.insert(f, s.line)
                && first != s.line
            {
                twice.push((
                    s.line,
                    format!("the flow '{f}' already starts on line {first}"),
                ));
            }
        }
        for (line, msg) in twice {
            self.err(line, msg);
        }
        annotations.screens = lookup.screens;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::build;
    use super::*;

    /// Each shape's lines, as written, by layer path.
    fn lines(b: &Built) -> Vec<(String, Vec<String>)> {
        let mut out: Vec<(String, Vec<String>)> = b
            .annotations
            .shapes
            .iter()
            .map(|(id, list)| {
                (
                    b.origins[id].path.clone(),
                    list.iter().map(|a| a.source()).collect(),
                )
            })
            .collect();
        out.sort();
        out
    }

    fn errors(src: &str) -> Vec<String> {
        match build(src) {
            Ok(_) => Vec::new(),
            Err(e) => e
                .into_iter()
                .map(|d| format!("{}: {}", d.line.unwrap_or(0), d.msg))
                .collect(),
        }
    }

    const BUTTON: &str = "\
component Button 120x40 #2F5BEA
  variant State=Default
  variant State=Hover #1E46C8
  text Label 0,0 \"Go\" #FFFFFF
  on hover set State=Hover
";

    #[test]
    fn copies_have_their_components_lines_changed_by_their_own() {
        let b = build(&format!(
            "{BUTTON}component Bar 300x40
  use Button 0,0 name=Ok
  use Button 150,0 name=Cancel
  on Ok click go Home
  on Cancel click back
board Home 300x100
  use Bar 0,0
    on Ok click go Other \"Saves first\"
    on Cancel hover none
    note Cancel/Label \"Says Cancel in the app\"
board Other 300x100
"
        ))
        .unwrap();
        let l = lines(&b);
        let of = |path: &str| {
            l.iter()
                .find(|(p, _)| p == path)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        // The main of Bar: Button's hover, and Bar's own lines.
        assert_eq!(
            of("Bar/Ok"),
            ["on hover set State=Hover", "on click go Home"]
        );
        // The copy on Home: its own click replaces Bar's, and none drops the
        // hover Cancel had from Button.
        assert_eq!(
            of("Home/Bar/Ok"),
            [
                "on hover set State=Hover",
                "on click go Other \"Saves first\""
            ]
        );
        assert_eq!(of("Home/Bar/Cancel"), ["on click back"]);
        assert_eq!(
            of("Home/Bar/Cancel/Label"),
            ["note \"Says Cancel in the app\""]
        );
        // go and open know the board they lead to.
        let home = b
            .annotations
            .screens
            .iter()
            .find(|s| s.name == "Other")
            .unwrap();
        let go = b
            .annotations
            .shapes
            .values()
            .flatten()
            .find(|a| a.source().contains("go Other"))
            .unwrap();
        assert_eq!(go.action().unwrap().target().unwrap().id, home.id);
    }

    #[test]
    fn screens_pages_and_flows() {
        let b = build(
            "note \"About the page\"\nboard A 10x10 start=Onboarding\n  on after=2s go B\nboard B 10x10\ncomponent C 10x10\n",
        )
        .unwrap();
        let names: Vec<(&str, Option<&str>)> = b
            .annotations
            .screens
            .iter()
            .map(|s| (s.name.as_str(), s.start.as_deref()))
            .collect();
        // Component mains aren't screens.
        assert_eq!(names, [("A", Some("Onboarding")), ("B", None)]);
        let page_notes: Vec<String> = b
            .annotations
            .pages
            .values()
            .flatten()
            .map(|a| a.source())
            .collect();
        assert_eq!(page_notes, ["note \"About the page\""]);
    }

    #[test]
    fn wrong_targets_paths_and_variants() {
        let e = errors(&format!(
            "{BUTTON}board Home 300x100
  use Button 0,0
    on Lable click back
    on click set State=Pressed
    on click set Size=L
  rect Box 0,60 10x10
    on click set State=Hover
    on click go Nowhere
"
        ));
        assert_eq!(e.len(), 5, "{e:?}");
        assert!(
            e[0].contains("has no shape named 'Lable' (it has: Label"),
            "{e:?}"
        );
        assert!(
            e[1].contains("no variant with State=Pressed (State is Default, Hover)"),
            "{e:?}"
        );
        assert!(e[2].contains("no variant property 'Size'"), "{e:?}");
        assert!(
            e[3].contains("'set' turns a copy into another variant"),
            "{e:?}"
        );
        assert!(e[4].contains("no top-level board named 'Nowhere'"), "{e:?}");

        let e = errors(
            "page P\nboard A 10x10\npage Q\nboard A 10x10\nboard B 10x10\n  on click go A\n",
        );
        assert!(e[0].contains("several boards are named 'A'"), "{e:?}");
        assert!(
            errors(
                "page P\nboard A 10x10\npage Q\nboard A 10x10\nboard B 10x10\n  on click go P/A\n"
            )
            .is_empty()
        );

        let e = errors("board A 10x10 start=F\nboard B 10x10 start=F\n");
        assert_eq!(e, ["2: the flow 'F' already starts on line 1"]);
    }

    #[test]
    fn lines_change_nothing_drawn() {
        let plain = "board A 100x100 layout=column\n  rect R w=10 h=10\n  text T \"x\"\n";
        let noted = "board A 100x100 layout=column\n  note \"n\"\n  rect R w=10 h=10\n    on click \"x\"\n  text T \"x\"\n    note \"n\"\n";
        let a = build(plain).unwrap().pages[0].shapes();
        let b = build(noted).unwrap().pages[0].shapes();
        assert_eq!(a, b);
    }
}

//! Some files are kept in two places, because each place must work on its
//! own: the Claude Code skill in claude-plugin/ ships its own copy of the
//! format docs, so it works wherever it is installed, and the VS Code
//! extension is packaged from vscode/ with its own LICENSE. `kaku serve`
//! shows the extension's preview page, from a copy in src/ (the crate is
//! published without vscode/), and kaku-viewer's welcome window shows the
//! kaku icon.
//! `scripts/sync-docs.sh` copies them; this test checks that it was run.
//! The README shows the drawings in docs/examples/ beside their images, so
//! it also checks that the README's copies of them are current.

const COPIES: &[(&str, &str)] = &[
    (
        "docs/kaku.md",
        "claude-plugin/skills/kaku/references/kaku.md",
    ),
    (
        "docs/spec.md",
        "claude-plugin/skills/kaku/references/spec.md",
    ),
    ("LICENSE", "vscode/LICENSE"),
    ("vscode/media/preview.html", "src/serve/web/preview.html"),
    ("vscode/media/preview.css", "src/serve/web/preview.css"),
    ("vscode/media/preview.js", "src/serve/web/preview.js"),
    ("vscode/media/viewport.js", "src/serve/web/viewport.js"),
    ("vscode/media/layers.js", "src/serve/web/layers.js"),
    ("vscode/media/tokens.js", "src/serve/web/tokens.js"),
    ("docs/logo/kaku-icon-180.png", "viewer/welcome/icon.png"),
];

#[test]
fn copies_match_their_sources() {
    let stale: Vec<String> = COPIES
        .iter()
        .filter(|(source, copy)| std::fs::read(source).unwrap() != std::fs::read(copy).unwrap())
        .map(|(source, copy)| format!("{copy} differs from {source}"))
        .collect();
    assert!(
        stale.is_empty(),
        "{}\nrun scripts/sync-docs.sh to copy them",
        stale.join("\n")
    );
}

/// The drawing as the README shows it: without the comment at its top.
fn shown(drawing: &str) -> String {
    drawing
        .lines()
        .skip_while(|line| line.starts_with('#') || line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn readme_shows_the_examples_as_they_are() {
    let readme = std::fs::read_to_string("README.md").unwrap();
    let mut stale = Vec::new();
    for entry in std::fs::read_dir("docs/examples").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "kaku") {
            let block = format!(
                "```\n{}\n```",
                shown(&std::fs::read_to_string(&path).unwrap())
            );
            if !readme.contains(&block) {
                stale.push(path.display().to_string());
            }
        }
    }
    assert!(
        stale.is_empty(),
        "README.md doesn't show these drawings as they are: {}\ncopy them in (without the comment at the top)",
        stale.join(", ")
    );
}

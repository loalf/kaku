//! Some files are kept in two places, because each place must work on its
//! own: the Claude Code skill in claude-plugin/ ships its own copy of the
//! format docs, so it works wherever it is installed, and the VS Code
//! extension is packaged from vscode/ with its own LICENSE.
//! `scripts/sync-docs.sh` copies them; this test checks that it was run.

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

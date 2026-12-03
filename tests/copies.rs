//! The Claude Code skill in plugin/ ships its own copy of the format docs, so
//! it works wherever it is installed. Keep the copies in step with docs/.

#[test]
fn skill_carries_the_current_format_docs() {
    for name in ["kaku.md", "spec.md"] {
        let doc = std::fs::read_to_string(format!("docs/{name}")).unwrap();
        let copy =
            std::fs::read_to_string(format!("plugin/skills/kaku/references/{name}")).unwrap();
        assert!(
            doc == copy,
            "plugin/skills/kaku/references/{name} differs from docs/{name}: \
             run `cp docs/{name} plugin/skills/kaku/references/`"
        );
    }
}

# kaku

A Rust CLI (`src/`) that renders Penpot files and compiles `.kaku` drawings,
plus a VS Code extension (`vscode/`), a Figma plugin (`figma/`), a Claude
Code plugin (`claude-plugin/`) and kaku-viewer, a Mac app (`viewer/`). CONTRIBUTING.md has the layout, the checks
and the release steps.

- Check a change with `just check` (everything CI runs), or `just rust` for
  the CLI alone. Clippy warnings are errors.
- The snapshot tests (`tests/snapshots.rs`) compare renders, `describe` and
  `lint` output for every drawing in the repository. Rewrite them with
  `just snapshots` only when a change is meant to alter output, and look at
  `git diff tests/snapshots` before committing.
- Edit the format docs in `docs/`, never their copies in
  `claude-plugin/skills/kaku/references/`; then run `just sync-docs`.
- Never edit version numbers by hand: `just set-version X.Y.Z` sets all of
  them.
- The command line lives in `src/cli/`, one module per command, over the
  library in `src/lib.rs`. Logic that is not about arguments or printing
  belongs in the library, with its tests.

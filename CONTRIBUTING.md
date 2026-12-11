# Contributing to kaku

kaku is one repository with five parts: the `kaku` command line (Rust), a
VS Code extension, a Figma plugin, a Claude Code plugin and kaku-viewer, a
Mac app. At their centre
is the `.kaku` format, defined in `docs/spec.md`; Penpot and Figma are
places a drawing can be exported to. This page covers
how they fit together, how to check a change and how to release.

## Layout

| Path | What it is |
| --- | --- |
| `src/lib.rs` | The library: everything kaku does |
| `src/kaku/` | The `.kaku` format: lexer, parser, design tokens, path data, and `compile/` (drawings to shapes) |
| `src/document.rs`, `src/model.rs` | A drawing's pages and shapes, which everything below works on. A compiled drawing becomes a `Document` in memory (`src/kaku/document.rs`), as does a `.penpot` file once read. The shapes are Penpot's, so both share one code path |
| `src/open.rs`, `src/picture.rs` | Opening a file (a drawing compiled, or a `.penpot` file read) with the fonts it needs, and drawing a page or board of it as an image with its layer map: what the CLI's commands, `kaku serve` and an app build on |
| `src/render/`, `src/export.rs`, `src/fonts.rs` | Shapes to SVG, then to PNG, JPEG, WebP or PDF; finding and measuring fonts |
| `src/lint.rs`, `src/describe.rs`, `src/view.rs` | `lint`, `describe`, and mapping images back to layers |
| `src/help.rs` | `kaku help`: the format docs, compiled in, by topic (a topic is a set of headings, so a renamed heading fails its tests) |
| `src/penpot/` | Penpot's file format, used only by `kaku build` and for `.penpot` input: writing drawings as `.penpot` archives, and reading them |
| `src/figma/` | The JSON that `kaku figma` writes for the Figma plugin |
| `src/main.rs`, `src/cli/` | The command line: one module per command, over the library: arguments, standard input and output, and printing. `src/cli/serve.rs` is `kaku serve`, over `src/serve/` (the server, with the preview page in `web/`) |
| `tests/` | Snapshot tests (`snapshots.rs`, with `snapshots/` and `fonts/`) and the check on copied files (`copies.rs`) |
| `docs/` | The format guide (`kaku.md`) and specification (`spec.md`), the logo, and the README's example drawings (`examples/`) |
| `vscode/` | The VS Code extension (TypeScript) |
| `viewer/` | kaku-viewer, the Mac app (Tauri, over the library and `src/serve/`); its own crate, with its own lockfile |
| `figma/` | The Figma plugin (TypeScript) |
| `claude-plugin/` | The Claude Code plugin: the `kaku` skill, and the hooks module (`hooks/register.tsx`) that shows drawings as pictures in the chat; `.claude-plugin/marketplace.json` lists it |
| `site/` | The website, https://trykaku.xyz/: its designs in `.kaku` (`design/`) and `build.py`, which makes it from the docs (see `site/README.md`) |
| `video/` | The film on the website: its storyboard in `.kaku`, and the scripts that animate, voice and film it (see `video/README.md`) |
| `scripts/` | `version.sh` and `sync-docs.sh` (see below) |
| `kaku.rb` | The Homebrew formula, which each release fills in and writes to `loalf/homebrew-tap` |
| `.github/workflows/` | `ci.yml` (every push and pull request), `release.yml` (version tags) and `pages.yml` (redirects from the website's old address) |

## Setting up

You need a stable Rust toolchain (at least the `rust-version` in
`Cargo.toml`) and Node.js 22 or later.
[just](https://github.com/casey/just) is optional: it runs the same commands
as below with less typing. The scripts need `jq`.

## Checking a change

`just check` runs everything CI runs. The parts:

```sh
# The CLI: formatting, lints (warnings are errors) and tests
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test

# The VS Code extension (the integration tests download VS Code)
cd vscode && npm ci && npm run test:unit
KAKU_PATH=../target/debug/kaku npm run test:integration

# The Figma plugin
cd figma && npm ci && npm run typecheck
KAKU=../target/debug/kaku npm test
```

kaku-viewer isn't in `just check`, as it builds only on a Mac: `just viewer`
checks it and builds it, as CI does on a Mac runner, and `just viewer-app`
builds the app with the Tauri CLI (see `viewer/README.md`).

The Claude Code plugin's hooks module is checked with the `claude` command,
which CI doesn't have: run `just claude-plugin` (`claude plugin validate` and
`claude plugin test claude-plugin`) after changing it. Its types come from
Claude Code itself, which writes them to `claude-plugin/.claude-plugin/types/`
once it has loaded the plugin (`claude --plugin-dir claude-plugin`); then
`npx tsc -p claude-plugin` type-checks it.

### Snapshot tests

`tests/snapshots.rs` renders, describes and lints every `.kaku` drawing in
the repository (the skill's examples, the logo, and the extension's and the
plugin's fixtures) and compares the results with `tests/snapshots/`. It
also builds each drawing into a `.penpot` file and checks that the file
renders as the drawing does. They
run with the fonts in `tests/fonts/` only, so they give the same results on
every machine.

When a change is meant to alter what kaku draws or reports, rewrite the
snapshots and review the difference before committing it:

```sh
just snapshots     # KAKU_UPDATE_SNAPSHOTS=1 cargo test --test snapshots
git diff tests/snapshots
```

A new drawing that uses a font the others don't fails until its font is in
`tests/fonts/` (see its README).

## Documentation

`docs/kaku.md` and `docs/spec.md` describe the format. The Claude Code skill
ships its own copy of both in `claude-plugin/skills/kaku/references/`, so it
works wherever it is installed. Edit the files in `docs/`, then copy them
over with `just sync-docs` (`scripts/sync-docs.sh`). Both are also compiled
into `kaku` for `kaku help`, whose topics (`TOPICS` in `src/help.rs`) name
the headings they print: after renaming a heading, or adding a section to
the guide, `cargo test` says which topic to update. `vscode/LICENSE` is a
copy of `LICENSE` in the same way. `kaku serve` shows the extension's preview
page, so `src/serve/web/` has copies of its files from `vscode/media/`
(the crate is published without `vscode/`): edit them in `vscode/media/`.
`cargo test` fails when a copy is out of date. The skill's other references
(the workflow, the cheatsheet, the playbooks) are its own; `cheatsheet.md`
and `diagrams.md` restate the syntax in brief, so check them too when the
format changes.

The examples in `README.md` are the drawings in `docs/examples/`, shown
beside their images. After changing one, or anything that changes how they
render, update the README's copy of its source and run `just readme-images`.

## Versions and releases

Every part states the same version: `Cargo.toml`, the `package.json` of the
extension and of the Figma plugin, and the Claude Code plugin's
`plugin.json` and marketplace entry. Don't edit them by hand;
`scripts/version.sh` sets and checks them all.

To release version 1.2.3, write its notes under "Unreleased" in
`CHANGELOG.md` and run `just release 1.2.3` (`scripts/release.sh`), which
does these steps and waits for CI between them:

1. Move the "Unreleased" notes in `CHANGELOG.md` under a heading for 1.2.3.
2. Set the version everywhere: `just set-version 1.2.3`.
3. Commit ("Release 1.2.3") and push to `master`, and wait for CI to pass.
4. Tag and push the tag: `git tag v1.2.3 && git push origin v1.2.3`.

The tag starts `release.yml`. It runs CI again, checks that the tag matches
every version, then:

- builds kaku for Linux (x86_64 and arm64, static), macOS (Apple silicon and
  Intel) and Windows, and kaku-viewer for macOS (one app for both), packages
  the extension as a `.vsix` and the Figma plugin as a `.zip`, and
  publishes them in a GitHub Release with `SHA256SUMS`;
- publishes the extension on the VS Code Marketplace (through trusted
  publishing, with no stored token);
- writes the Homebrew formula to `loalf/homebrew-tap` from `kaku.rb`, and
  the kaku-viewer cask from `viewer/kaku-viewer.rb`, with the release's
  version and its files' checksums (both need the `HOMEBREW_TAP_TOKEN`
  secret). The formula installs the release's binaries, so `brew install`
  doesn't build kaku; `brew install --HEAD` builds `master` with Rust;
- has the website built again, so that its examples are drawn with the new
  kaku (needs the `COOLIFY_DEPLOY_TOKEN` secret; see `site/README.md`).

Running the workflow by hand (Actions › Release › Run workflow) builds
everything without releasing; given a release's tag, it publishes that
release's extension to the Marketplace again, for instance after a failed
publish.

## Commits

Commit messages start with a short summary in the imperative ("Add …",
"Fix …"). When the reason for a change isn't obvious from the summary, the
body explains it.

# Tasks for working on kaku. `just` lists them; `just check` runs what CI
# runs. See CONTRIBUTING.md.

# List the tasks.
default:
    @just --list

# Everything CI checks: versions, copies, the CLI, the extension and the Figma plugin.
check: versions copies rust vscode figma

# The CLI: formatting, lints and tests (snapshots included).
rust:
    cargo fmt --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked

# The VS Code extension's unit tests, and its integration tests in a downloaded VS Code.
vscode: build
    cd vscode && npm ci && npm run test:unit
    cd vscode && KAKU_PATH="$PWD/../target/debug/kaku" npm run test:integration

# The Figma plugin: types, tests against this build of kaku, and its bundle.
figma: build
    cd figma && npm ci && npm run typecheck
    cd figma && KAKU="$PWD/../target/debug/kaku" npm test
    cd figma && npm run build

# The Claude Code plugin's hooks module, with the claude command (not in CI).
claude-plugin:
    claude plugin validate claude-plugin
    claude plugin test claude-plugin

# Evaluate the kaku skill at a commit: agents do every brief, then checks, judge and scorecard (costly; see claude-plugin/evals/README.md).
eval REF="HEAD" *ARGS:
    python3 claude-plugin/evals/scripts/eval.py run {{REF}} {{ARGS}}

# Judge two finished evals (refs or labels) against each other, and their side-by-side scorecard.
eval-compare A B *ARGS:
    python3 claude-plugin/evals/scripts/eval.py compare {{A}} {{B}} {{ARGS}}

# Rate two evals' designs yourself, blind, in the browser (calibrates the judge).
eval-rate A B *ARGS:
    python3 claude-plugin/evals/scripts/eval.py rate {{A}} {{B}} {{ARGS}}

# kaku-viewer: formatting, lints and a debug build (not in `check`; needs macOS).
viewer:
    cd viewer && cargo fmt --check
    cd viewer && cargo clippy --locked --all-targets -- -D warnings
    cd viewer && cargo build --locked

# kaku-viewer.app, in viewer/target/release/bundle/macos/ (needs the Tauri CLI).
viewer-app:
    cd viewer && cargo tauri build

# Run kaku-viewer from source, on the drawings given.
viewer-run *FILES:
    cargo run --manifest-path viewer/Cargo.toml -- {{FILES}}

# Open VS Code with this extension and kaku (optimised, profile local) on docs/examples, or the paths given, to try them.
vscode-run *PATHS:
    scripts/vscode-run.sh {{PATHS}}

# Build kaku (debug), for the extension's and the plugin's tests.
build:
    cargo build --locked

# Rewrite the snapshots after a deliberate change; review them with git diff.
snapshots:
    KAKU_UPDATE_SNAPSHOTS=1 cargo test --test snapshots
    git status --short tests/snapshots

# Render the README's example images from the drawings in docs/examples.
readme-images: build
    cd docs/examples && ../../target/debug/kaku cooking-pot.kaku -e cooking-pot.png
    cd docs/examples && ../../target/debug/kaku pricing.kaku -n Plans -s 2 -e pricing.png
    cd docs/examples && ../../target/debug/kaku themes.kaku -s 2 -e themes-light.png
    cd docs/examples && ../../target/debug/kaku themes.kaku --theme Dark -s 2 -e themes-dark.png

# Build the website into site/dist (docs pages, the gallery rendered with kaku, search). See site/README.md.
site *ARGS:
    python3 site/build.py {{ARGS}}

# Build the website and serve it at http://127.0.0.1:8000/.
site-serve PORT="8000": site
    python3 -m http.server {{PORT}} --bind 127.0.0.1 --directory site/dist

# Copy the files kept in two places (format docs into the skill, LICENSE into vscode/).
sync-docs:
    scripts/sync-docs.sh

# Check those copies.
copies:
    scripts/sync-docs.sh --check

# Check that every component states the same version.
versions:
    scripts/version.sh

# Set the version everywhere, for a release (see CONTRIBUTING.md).
set-version VERSION:
    scripts/version.sh set {{VERSION}}

# Release a version: changelog, version, checks, commit, CI, tag.
release VERSION *FLAGS:
    scripts/release.sh {{VERSION}} {{FLAGS}}

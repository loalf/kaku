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

# Build kaku (debug), for the extension's and the plugin's tests.
build:
    cargo build --locked

# Rewrite the snapshots after a deliberate change; review them with git diff.
snapshots:
    KAKU_UPDATE_SNAPSHOTS=1 cargo test --test snapshots
    git status --short tests/snapshots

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

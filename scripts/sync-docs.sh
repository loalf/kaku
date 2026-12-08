#!/usr/bin/env bash
# Some files are kept in two places, because each place must work on its
# own:
#
# - docs/kaku.md and docs/spec.md: the Claude Code skill ships its own copy
#   in claude-plugin/skills/kaku/references/, so it works wherever it is
#   installed;
# - LICENSE: the VS Code extension is packaged from vscode/, which needs one;
# - the extension's preview page (vscode/media/): `kaku serve` shows it too,
#   and the crate is published without vscode/, so src/ has a copy;
# - the kaku icon, which kaku-viewer's welcome window shows.
#
# The first path of each pair is the one to edit.
#
#   scripts/sync-docs.sh          copy each file over its copy
#   scripts/sync-docs.sh --check  fail if a copy differs (cargo test does too)
set -euo pipefail

cd "$(dirname "$0")/.."

PAIRS=(
  "docs/kaku.md claude-plugin/skills/kaku/references/kaku.md"
  "docs/spec.md claude-plugin/skills/kaku/references/spec.md"
  "LICENSE vscode/LICENSE"
  "docs/logo/kaku-icon-180.png viewer/welcome/icon.png"
)
for f in preview.html preview.css preview.js viewport.js layers.js tokens.js; do
  PAIRS+=("vscode/media/$f src/serve/web/$f")
done

check=false
case "${1:-}" in
  "") ;;
  --check) check=true ;;
  *)
    echo "usage: scripts/sync-docs.sh [--check]" >&2
    exit 2
    ;;
esac

ok=true
for pair in "${PAIRS[@]}"; do
  read -r source copy <<< "$pair"
  if cmp -s "$source" "$copy"; then
    continue
  fi
  if $check; then
    echo "error: $copy differs from $source" >&2
    ok=false
  else
    cp "$source" "$copy"
    echo "updated $copy"
  fi
done

$ok || {
  echo "Run scripts/sync-docs.sh to copy them." >&2
  exit 1
}

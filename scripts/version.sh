#!/usr/bin/env bash
# kaku's version, kept the same in every place that states it: the CLI
# (Cargo.toml), the VS Code extension and the Figma plugin (package.json and
# their lockfiles), the Claude Code plugin (plugin.json and the
# marketplace entry) and kaku-viewer (viewer/Cargo.toml, its lockfile and
# tauri.conf.json).
#
#   scripts/version.sh              print the version, fail if the places differ
#   scripts/version.sh check [TAG]  the same, and fail if TAG (v1.2.3) differs
#   scripts/version.sh set 1.2.3    write 1.2.3 everywhere
#
# Needs jq.
set -euo pipefail

cd "$(dirname "$0")/.."

PACKAGES=(vscode/package.json vscode/package-lock.json figma/package.json figma/package-lock.json)
PLUGIN=claude-plugin/.claude-plugin/plugin.json
MARKETPLACE=.claude-plugin/marketplace.json
VIEWER_CONF=viewer/tauri.conf.json

crate_version() {
  sed -n 's/^version = "\(.*\)"/\1/p' "${1:-Cargo.toml}" | head -n1
}

# The version a lockfile has for package $2.
locked_version() {
  awk -v name="name = \"$2\"" '$0 == name { getline; print $3 }' "$1" | tr -d '"'
}

# Every place and the version it states, one per line.
versions() {
  echo "Cargo.toml $(crate_version)"
  echo "Cargo.lock $(locked_version Cargo.lock kaku)"
  for f in "${PACKAGES[@]}"; do
    echo "$f $(jq -r .version "$f")"
  done
  # A lockfile states its own package's version a second time.
  for f in vscode/package-lock.json figma/package-lock.json; do
    echo "$f(packages) $(jq -r '.packages[""].version' "$f")"
  done
  echo "$PLUGIN $(jq -r .version "$PLUGIN")"
  echo "$MARKETPLACE $(jq -r '.plugins[] | select(.name == "kaku") | .version' "$MARKETPLACE")"
  echo "viewer/Cargo.toml $(crate_version viewer/Cargo.toml)"
  echo "viewer/Cargo.lock $(locked_version viewer/Cargo.lock kaku-viewer)"
  echo "viewer/Cargo.lock(kaku) $(locked_version viewer/Cargo.lock kaku)"
  echo "$VIEWER_CONF $(jq -r .version "$VIEWER_CONF")"
}

check() {
  local want="${1:-$(crate_version)}" ok=true
  while read -r place version; do
    if [ "$version" != "$want" ]; then
      echo "error: $place has version $version, expected $want" >&2
      ok=false
    fi
  done < <(versions)
  $ok || {
    echo "Run scripts/version.sh set $want to put every place in step." >&2
    exit 1
  }
  echo "$want"
}

set_version() {
  local v="$1"
  if ! [[ "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
    echo "error: '$v' is not a version like 1.2.3" >&2
    exit 1
  fi
  # Only the package's own version line, the first one in the file.
  for f in Cargo.toml viewer/Cargo.toml; do
    sed -i.bak "1,/^version = \".*\"/ s/^version = \".*\"/version = \"$v\"/" "$f"
    rm "$f.bak"
  done
  # Any cargo command that reads the lockfile brings the path packages'
  # versions up to date and leaves every other entry as it is (`cargo
  # update -p` would move their dependencies too). The viewer's lockfile
  # has kaku as well, as a path dependency.
  for d in . viewer; do
    (cd "$d" && { cargo metadata --quiet --offline --format-version 1 >/dev/null 2>&1 ||
      cargo metadata --quiet --format-version 1 >/dev/null; })
  done
  jq --arg v "$v" '.version = $v' "$VIEWER_CONF" > "$VIEWER_CONF.tmp" && mv "$VIEWER_CONF.tmp" "$VIEWER_CONF"
  for f in "${PACKAGES[@]}"; do
    case "$f" in
      *-lock.json) jq --arg v "$v" '.version = $v | .packages[""].version = $v' "$f" > "$f.tmp" ;;
      *) jq --arg v "$v" '.version = $v' "$f" > "$f.tmp" ;;
    esac
    mv "$f.tmp" "$f"
  done
  jq --arg v "$v" '.version = $v' "$PLUGIN" > "$PLUGIN.tmp" && mv "$PLUGIN.tmp" "$PLUGIN"
  jq --arg v "$v" '(.plugins[] | select(.name == "kaku") | .version) = $v' "$MARKETPLACE" \
    > "$MARKETPLACE.tmp" && mv "$MARKETPLACE.tmp" "$MARKETPLACE"
  check "$v"
}

case "${1:-}" in
  "") check ;;
  check) check "${2:+${2#v}}" ;;
  set) set_version "${2:?usage: scripts/version.sh set 1.2.3}" ;;
  *)
    echo "usage: scripts/version.sh [check [TAG] | set VERSION]" >&2
    exit 2
    ;;
esac

#!/usr/bin/env bash
# Release kaku: the steps in CONTRIBUTING.md ("Versions and releases").
#
#   scripts/release.sh 1.2.3                 release 1.2.3
#   scripts/release.sh 1.2.3 --skip-checks   don't run `just check` first
#
# 1. Moves the "Unreleased" notes in CHANGELOG.md under "## 1.2.3 — today"
#    (skipped if that heading is already there).
# 2. Sets the version everywhere (scripts/version.sh set).
# 3. Runs `just check`.
# 4. Commits "Release 1.2.3", pushes master and waits for CI to pass.
# 5. Tags v1.2.3 and pushes the tag, which starts release.yml.
#
# Run it again after a failure: each step it already did is skipped.
# Needs git, gh (signed in), jq and just.
set -euo pipefail

cd "$(dirname "$0")/.."

die() { echo "error: $*" >&2; exit 1; }
step() { printf '\n==> %s\n' "$*"; }

version="${1:-}"
skip_checks=false
[ "${2:-}" = "--skip-checks" ] && skip_checks=true
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] ||
  die "usage: scripts/release.sh X.Y.Z [--skip-checks]"
tag="v$version"

for tool in git gh jq just; do
  command -v "$tool" >/dev/null || die "$tool is not installed"
done

[ "$(git branch --show-current)" = master ] || die "not on master"
git rev-parse -q --verify "refs/tags/$tag" >/dev/null && die "$tag already exists"

# Only the files a release changes may have changes in them.
release_files='^(CHANGELOG\.md|Cargo\.(toml|lock)|\.claude-plugin/marketplace\.json|claude-plugin/\.claude-plugin/plugin\.json|(vscode|figma)/package(-lock)?\.json|viewer/(Cargo\.(toml|lock)|tauri\.conf\.json))$'
other=$(git diff --name-only HEAD | grep -Ev "$release_files" || true)
[ -z "$other" ] || die "commit or stash these first:
$other"

git fetch -q origin master
[ "$(git rev-list --count HEAD..origin/master)" = 0 ] ||
  die "origin/master has commits this master lacks: pull first"

step "CHANGELOG.md"
if grep -q "^## $version " CHANGELOG.md; then
  echo "already has a heading for $version"
else
  notes=$(awk '/^## Unreleased/ { on = 1; next } /^## / { on = 0 } on' CHANGELOG.md |
    grep -v '^[[:space:]]*$' || true)
  [ -n "$notes" ] || die "no notes under \"## Unreleased\" in CHANGELOG.md"
  awk -v head="## $version — $(date +%F)" '
    { print }
    /^## Unreleased/ { print ""; print head }
  ' CHANGELOG.md >CHANGELOG.md.tmp && mv CHANGELOG.md.tmp CHANGELOG.md
  echo "moved the Unreleased notes under $version"
fi

step "Version $version"
scripts/version.sh set "$version"
scripts/version.sh check "$tag"

if $skip_checks; then
  step "Skipping just check"
else
  step "just check"
  just check
fi

step "Commit and push"
if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
  git commit -qam "Release $version"
fi
[ "$(git log -1 --format=%s)" = "Release $version" ] ||
  die "the last commit isn't \"Release $version\""
git push -q origin master
sha=$(git rev-parse HEAD)

step "Waiting for CI on $(git rev-parse --short HEAD)"
run=""
for _ in $(seq 60); do
  run=$(gh run list --workflow ci.yml --commit "$sha" --limit 1 --json databaseId -q '.[0].databaseId')
  [ -n "$run" ] && break
  sleep 5
done
[ -n "$run" ] || die "CI didn't start for $sha"
gh run watch "$run" --exit-status --interval 20 >/dev/null ||
  die "CI failed: $(gh run view "$run" --json url -q .url)"
echo "CI passed"

step "Tag $tag"
git tag "$tag"
git push -q origin "$tag"

sleep 10
url=$(gh run list --workflow release.yml --branch "$tag" --limit 1 --json url -q '.[0].url' || true)
echo
echo "Released $tag. release.yml builds and publishes it: ${url:-see the Actions tab}"

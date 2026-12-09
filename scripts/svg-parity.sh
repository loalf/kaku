#!/usr/bin/env bash
# How far browsers draw kaku's SVG from what resvg draws, for the SVG
# preview: each drawing is rendered to PNG (resvg) and to SVG, the SVG is
# shown in a page by headless Chrome and by WebKit (as VS Code and
# kaku-viewer show it), and the drawings are compared pixel by pixel.
#
#   scripts/svg-parity.sh [DRAWING.kaku...]
#
# The SVG has its text as outlines (--outline-text), as the preview's has.
# Without drawings, the examples and the designs in the repository. Prints, per drawing, the
# share of pixels that differ and the mean difference per channel (of 255),
# and leaves the pictures and where they differ in target/svg-parity.
set -euo pipefail
cd "$(dirname "$0")/.."

drawings=("$@")
if [[ ${#drawings[@]} -eq 0 ]]; then
  while IFS= read -r f; do drawings+=("$f"); done < <(
    git ls-files 'docs/examples/*.kaku' 'site/design/*.kaku' 'claude-plugin/skills/kaku/examples/*.kaku' 'vscode/design/*.kaku'
  )
fi

chrome="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
out=target/svg-parity
rm -rf "$out"
mkdir -p "$out"
cargo build --profile local --quiet
kaku=target/local/kaku

names=()
for f in "${drawings[@]}"; do
  name=$(basename "$f" .kaku)
  # Drawings only another one imports have nothing of their own to draw.
  if ! "$kaku" "$f" -b '#ffffff' -e "$out/$name.png" 2>/dev/null; then
    echo "$name: does not render, skipped" >&2
    continue
  fi
  "$kaku" "$f" -b '#ffffff' -t svg --outline-text -e "$out/$name.svg" 2>/dev/null
  # In the page, as the preview draws it, not as an <img>.
  {
    printf '<!DOCTYPE html><html><head><meta charset="utf-8"><style>html,body{margin:0;background:#fff}svg{display:block}</style></head><body>'
    cat "$out/$name.svg"
    printf '</body></html>\n'
  } >"$out/$name.html"
  w=$(sips -g pixelWidth "$out/$name.png" | awk '/pixelWidth/ {print $2}')
  h=$(sips -g pixelHeight "$out/$name.png" | awk '/pixelHeight/ {print $2}')
  if [[ -x $chrome ]]; then
    "$chrome" --headless --hide-scrollbars --force-device-scale-factor=1 \
      --window-size="$w,$h" --virtual-time-budget=5000 \
      --screenshot="$PWD/$out/$name.chrome.png" "file://$PWD/$out/$name.html" >/dev/null 2>&1 || true
  fi
  names+=("$name")
done

# Compiled, not interpreted: comparing millions of pixels takes seconds then.
swiftc -O -o target/svg-parity-compare scripts/svg-parity.swift
target/svg-parity-compare "$out" "${names[@]}"

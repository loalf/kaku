#!/usr/bin/env bash
# Open VS Code with the extension in vscode/ and the kaku built from this
# checkout, to try them by hand: on docs/examples, or the folders and files
# given. It stays open until you close it.
#
#   scripts/vscode-run.sh               docs/examples
#   scripts/vscode-run.sh site/design   another folder
#
# VS Code runs with a profile of its own in target/vscode-run, where
# "kaku.path" is the release build: your VS Code, its settings and the kaku
# extension installed there are left alone. Your other extensions load as
# usual. After changing the extension, run this again (or Developer: Reload
# Window); after changing kaku, `cargo build --release` is enough.
set -euo pipefail

cd "$(dirname "$0")/.."
root=$PWD

command -v code >/dev/null || {
  echo "error: the code command is not installed (in VS Code: Shell Command: Install 'code' command in PATH)" >&2
  exit 1
}

cargo build --release --locked
(
  cd vscode
  [ -d node_modules ] || npm ci
  npm run -s compile
)

# The profile's settings: kept between runs, with kaku.path set each time.
settings=target/vscode-run/user/User/settings.json
mkdir -p "$(dirname "$settings")"
python3 - "$settings" "$root/target/release/kaku" <<'EOF'
import json, re, sys
path, kaku = sys.argv[1], sys.argv[2]
entry = f'"kaku.path": {json.dumps(kaku)}'
try:
    text = open(path).read()
except FileNotFoundError:
    text = '{\n  "security.workspace.trust.enabled": false,\n  "workbench.startupEditor": "none"\n}\n'
# The file may have comments (VS Code allows them): edit it as text.
if re.search(r'"kaku\.path"\s*:', text):
    text = re.sub(r'"kaku\.path"\s*:\s*"(?:[^"\\]|\\.)*"', lambda _: entry, text, count=1)
else:
    text = text.replace('{', '{\n  ' + entry + ',', 1)
open(path, 'w').write(text)
EOF

[ $# -gt 0 ] || set -- docs/examples
code --new-window \
  --user-data-dir "$root/target/vscode-run/user" \
  --extensionDevelopmentPath "$root/vscode" \
  "$@"
echo "VS Code is open with the extension from vscode/ and $root/target/release/kaku."

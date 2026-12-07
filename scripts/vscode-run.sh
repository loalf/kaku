#!/usr/bin/env bash
# Open VS Code with the extension in vscode/ and the kaku built from this
# checkout, to try them by hand: on docs/examples, or the folders and files
# given. It stays open until you close it.
#
#   scripts/vscode-run.sh               docs/examples
#   scripts/vscode-run.sh site/design   another folder
#
# VS Code runs with a profile of its own in target/vscode-run, where
# "kaku.path" is kaku built with the `local` profile (optimised, but
# rebuilt in seconds, unlike release with its link-time optimisation): your VS Code, its settings and the kaku
# extension installed there are left alone. In a checkout with a long path
# (a git worktree) the profile goes in the temporary folder instead: VS Code
# keeps a socket in it, and a socket's path can't be longer than 103 bytes. Your other extensions load as
# usual. After changing the extension, run this again (or Developer: Reload
# Window); after changing kaku, `cargo build --profile local` is enough.
set -euo pipefail

cd "$(dirname "$0")/.."
root=$PWD

command -v code >/dev/null || {
  echo "error: the code command is not installed (in VS Code: Shell Command: Install 'code' command in PATH)" >&2
  exit 1
}

echo "Building kaku (profile local; the first build takes a minute)..."
cargo build --profile local --locked
echo "Compiling the extension..."
(
  cd vscode
  [ -d node_modules ] || npm ci
  npm run -s compile
)

# The profile: kept between runs, in a folder whose path leaves room for
# VS Code's socket ("1.149-main.sock").
profile=$root/target/vscode-run/user
if [ ${#profile} -gt 80 ]; then
  profile=${TMPDIR:-/tmp}
  profile=${profile%/}/kaku-vscode-run-$(printf %s "$root" | shasum | cut -c1-10)
fi

# The profile's settings, with kaku.path set each time.
settings=$profile/User/settings.json
mkdir -p "$(dirname "$settings")"
python3 - "$settings" "$root/target/local/kaku" <<'EOF'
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
  --user-data-dir "$profile" \
  --extensionDevelopmentPath "$root/vscode" \
  "$@"
echo "VS Code is open with the extension from vscode/ and $root/target/local/kaku."

#!/usr/bin/env python3
"""Efficiency metrics of one eval run, from its `claude -p` stream-json transcript.

    run_metrics.py TRANSCRIPT PLUGIN_DIR      print the metrics.json for a transcript
    run_metrics.py --rebuild RUN_DIR...        rewrite runs/<label>/<brief>/<n>/metrics.json
                                               from its transcript (plugin dir from
                                               meta.json; a timeout's status and the
                                               wall time of a run without a result kept)

How each count is made (see README.md, "metrics.json"):

- Tokens, cost, duration and turns come from the final `result` event. Tokens
  are summed over its `modelUsage` (every model the session used, subagents
  included); without it, from `usage`. When there is no `result` event (a
  timeout or a crash), they are summed from the assistant messages seen, one
  per message id, and the cost is 0: the run did not finish.
- `tool_calls` counts every `tool_use` block, `tool_calls_by_name` by tool.
- Bash commands are split at `;`, `&`, `|` and newlines outside quotes,
  leaving out here-document bodies, and each part whose command is `kaku`
  (any path) is classified: `kaku check` and
  `kaku lint` are `kaku_checks`, `kaku describe` is `kaku_describes`, and a
  plain `kaku FILE ...` (no subcommand, not `--list`, `--help` or
  `--version`) is `kaku_renders`. `check` renders a preview too, but counts
  only as a check. A loop counts its body once.
- `image_reads` counts Read calls of .png, .jpg, .jpeg, .webp and .gif files
  plus `kaku_draw` calls (each returns a picture to the model);
  `kaku_draws` counts the `kaku_draw` calls alone.
- `doc_reads` counts reads of the skill's files, by their path under
  `skills/kaku/`: Read calls, Bash reads (cat, head, tail, sed, awk, grep,
  rg, less, more, nl, bat) naming them, and a Skill call of `kaku`, which
  loads SKILL.md. `doc_bytes_read` adds up what those reads returned: the
  bytes of each one's tool result (for a Read, without its line-number
  prefixes; for the Skill call, the skill text that arrives in the message
  after it), at most the full size of the files it read, so the output of
  other commands in the same Bash call doesn't count. An output too large
  to return whole counts its preview, and later reads of the file it was
  saved to count too, up to the same limit. `doc_file_bytes` adds up the
  full size of the file for each read, partial reads included.
- `failed_commands` counts tool results with `is_error`, of any tool.
- `finished` is true when the session ended with a `result` event of
  subtype `success`; `status` says how it ended (`success`, a result's
  error subtype, `timeout` or `crash`).
"""

from __future__ import annotations

import json
import os
import re
import shlex
import sys

IMAGE_EXT = ('.png', '.jpg', '.jpeg', '.webp', '.gif')
READERS = {'cat', 'head', 'tail', 'sed', 'awk', 'grep', 'rg', 'less', 'more', 'nl', 'bat'}
PREFIXES = {'time', 'command', 'exec', 'nohup', 'do', 'then', 'else', '(', '{', '!'}
SKILL_PATH = re.compile(r'skills/kaku/((?:references|examples)/[\w.\-]+|SKILL\.md)')
SKILL_REL = re.compile(r'^(?:\./)?((?:references|examples)/[\w.\-]+|SKILL\.md)$')
NOT_RENDERS = {'--list', '-l', '--help', '-h', '--version', '-V'}


def empty() -> dict:
    return {
        'input_tokens': 0, 'output_tokens': 0, 'cache_read_tokens': 0,
        'cache_write_tokens': 0, 'cost_usd': 0.0, 'duration_s': 0,
        'turns': 0, 'tool_calls': 0, 'tool_calls_by_name': {},
        'kaku_checks': 0, 'kaku_describes': 0, 'kaku_renders': 0,
        'image_reads': 0, 'kaku_draws': 0, 'doc_reads': {},
        'doc_bytes_read': 0, 'doc_file_bytes': 0, 'failed_commands': 0, 'finished': False,
        'status': 'crash',
    }


def _words(part: str) -> list[str]:
    try:
        return shlex.split(part, comments=False, posix=True)
    except ValueError:
        return part.split()


def _command(words: list[str]) -> list[str]:
    """The words from the command itself on: no env assignments or `time`."""
    i = 0
    while i < len(words):
        w = words[i]
        if w in PREFIXES or re.match(r'^[A-Za-z_][A-Za-z0-9_]*=', w):
            i += 1
            continue
        break
    return words[i:]


HEREDOC = re.compile(r'<<-?\s*([\'"]?)([A-Za-z_][\w]*)\1')


def _without_heredocs(command: str) -> str:
    """The command without the bodies of its here-documents (file contents)."""
    out, ends = [], []
    for line in command.split('\n'):
        if ends:
            if line.strip() == ends[0]:
                ends.pop(0)
            continue
        out.append(line)
        ends = [m.group(2) for m in HEREDOC.finditer(line)]
    return '\n'.join(out)


def _parts(command: str) -> list[str]:
    """Simple commands, split at `;`, `&`, `|` and newlines outside quotes."""
    parts, cur, quote, i = [], [], None, 0
    text = _without_heredocs(command)
    while i < len(text):
        c = text[i]
        if quote:
            cur.append(c)
            if c == quote:
                quote = None
            elif c == '\\' and quote == '"' and i + 1 < len(text):
                cur.append(text[i + 1])
                i += 1
        elif c in '\'"':
            quote = c
            cur.append(c)
        elif c == '\\' and i + 1 < len(text):
            cur.append(c + text[i + 1])
            i += 1
        elif c in ';&|\n':
            parts.append(''.join(cur))
            cur = []
        else:
            cur.append(c)
        i += 1
    parts.append(''.join(cur))
    return [p.strip() for p in parts if p.strip()]


def kaku_calls(command: str) -> dict:
    """Counts of kaku checks, describes and renders in one shell command."""
    out = {'kaku_checks': 0, 'kaku_describes': 0, 'kaku_renders': 0}
    for part in _parts(command):
        w = _command(_words(part))
        if not w or os.path.basename(w[0]) != 'kaku':
            continue
        rest = w[1:]
        sub = rest[0] if rest and not rest[0].startswith('-') else None
        if sub in ('check', 'lint'):
            out['kaku_checks'] += 1
        elif sub == 'describe':
            out['kaku_describes'] += 1
        elif sub in ('build', 'figma', 'serve', 'help'):
            pass
        elif not any(a in NOT_RENDERS for a in rest):
            out['kaku_renders'] += 1
    return out


def bash_doc_reads(command: str) -> list[str]:
    """The skill files (relative to skills/kaku/) a shell command reads."""
    found: list[str] = []
    skill_cwd: str | None = None  # where a `cd` went, relative to skills/kaku/
    for part in _parts(command):
        w = _command(_words(part))
        if not w:
            continue
        if w[0] == 'cd' and len(w) > 1:
            m = re.search(r'skills/kaku(/[\w.\-/]*)?$', w[1].rstrip('/'))
            skill_cwd = (m.group(1) or '').strip('/') if m else None
            continue
        if os.path.basename(w[0]) not in READERS:
            continue
        for arg in w[1:]:
            m = SKILL_PATH.search(arg)
            if m:
                found.append(m.group(1))
            elif skill_cwd is not None and not arg.startswith('-'):
                rel = os.path.normpath(os.path.join(skill_cwd, arg))
                if SKILL_REL.match(rel):
                    found.append(rel)
    return found


def _add_usage(m: dict, u: dict, camel: bool) -> None:
    keys = (('inputTokens', 'outputTokens', 'cacheReadInputTokens', 'cacheCreationInputTokens')
            if camel else
            ('input_tokens', 'output_tokens', 'cache_read_input_tokens', 'cache_creation_input_tokens'))
    for dst, src in zip(('input_tokens', 'output_tokens', 'cache_read_tokens', 'cache_write_tokens'), keys):
        m[dst] += int(u.get(src) or 0)


PERSISTED = re.compile(r'<persisted-output>.*?Full output saved to: (\S+)', re.S)
PREVIEW = re.compile(r'Preview \([^)]*\):\n(.*?)(?:</persisted-output>|\Z)', re.S)
REMINDER = re.compile(r'\s*<system-reminder>.*?</system-reminder>\s*', re.S)
LINE_NO = re.compile(r'(?m)^ *\d+\t')
SKILL_LOADED = 'Base directory for this skill:'


def _text(content) -> str:
    """A tool result's text: a string, or the text blocks of a list."""
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return ''.join(b.get('text') or '' for b in content
                       if isinstance(b, dict) and b.get('type') == 'text')
    return ''


def returned_bytes(tool: str, content) -> int:
    """The bytes of file text a read gave the agent: the result's text, without
    the Read tool's line-number prefixes and system reminders, and of a
    persisted (too large) output only its preview."""
    text = REMINDER.sub('\n', _text(content))
    m = PERSISTED.search(text)
    if m:
        p = PREVIEW.search(text)
        text = p.group(1) if p else ''
    if tool == 'Read':
        text = LINE_NO.sub('', text)
    return len(text.encode('utf-8'))


def compute(lines, plugin_dir: str, status: str | None = None, wall_s: float = 0) -> dict:
    """metrics.json from the transcript's lines. `status` overrides how it ended
    (`timeout`); `wall_s` is the duration when there is no result event."""
    m = empty()
    skill_root = os.path.join(plugin_dir, 'skills', 'kaku')
    result = None
    usage_by_msg: dict[str, dict] = {}
    # Reads of the skill's files waiting for their result: tool_use id ->
    # (tool, bytes they can count at most: the files' full sizes).
    pending: dict[str, tuple[str, int]] = {}
    # Saved outputs of such reads that were too large to return whole: path
    # -> bytes still countable, for the reads of that file that follow.
    persisted: dict[str, int] = {}
    skill_loading = 0  # a Skill call's SKILL.md, still to arrive (its size)

    def doc(rel: str) -> int:
        m['doc_reads'][rel] = m['doc_reads'].get(rel, 0) + 1
        try:
            size = os.path.getsize(os.path.join(skill_root, rel))
        except OSError:
            return 0
        m['doc_file_bytes'] += size
        return size

    def continued(text: str) -> tuple[str | None, int]:
        """A read of a saved output of a skill-file read: (its path, budget)."""
        for path, left in persisted.items():
            if path in text:
                return path, left
        return None, 0

    for line in lines:
        line = line.strip()
        if not line:
            continue
        try:
            e = json.loads(line)
        except ValueError:
            continue
        kind = e.get('type')
        if kind == 'result':
            result = e
        elif kind == 'assistant':
            msg = e.get('message') or {}
            if msg.get('id') and isinstance(msg.get('usage'), dict):
                usage_by_msg[msg['id']] = msg['usage']
            for b in msg.get('content') or []:
                if not isinstance(b, dict) or b.get('type') != 'tool_use':
                    continue
                name = b.get('name') or '?'
                inp = b.get('input') or {}
                m['tool_calls'] += 1
                m['tool_calls_by_name'][name] = m['tool_calls_by_name'].get(name, 0) + 1
                budget, again = 0, None
                if name == 'Bash':
                    cmd = str(inp.get('command') or '')
                    for k, v in kaku_calls(cmd).items():
                        m[k] += v
                    for rel in bash_doc_reads(cmd):
                        budget += doc(rel)
                    if not budget:
                        again, budget = continued(cmd)
                elif name == 'Read':
                    path = str(inp.get('file_path') or '')
                    if path.lower().endswith(IMAGE_EXT):
                        m['image_reads'] += 1
                    hit = SKILL_PATH.search(path)
                    if hit:
                        budget = doc(hit.group(1))
                    else:
                        again, budget = continued(path)
                elif name == 'Skill':
                    if str(inp.get('skill') or '').split(':')[-1] == 'kaku':
                        skill_loading = doc('SKILL.md')
                elif name.endswith('kaku_draw'):
                    m['image_reads'] += 1
                    m['kaku_draws'] += 1
                if budget and b.get('id'):
                    pending[b['id']] = (name, budget, again)
        elif kind == 'user':
            content = (e.get('message') or {}).get('content')
            if isinstance(content, list):
                for b in content:
                    if not isinstance(b, dict):
                        continue
                    if b.get('type') == 'tool_result':
                        if b.get('is_error'):
                            m['failed_commands'] += 1
                        if b.get('tool_use_id') in pending:
                            tool, budget, again = pending.pop(b['tool_use_id'])
                            got = min(budget, returned_bytes(tool, b.get('content')))
                            m['doc_bytes_read'] += got
                            text = _text(b.get('content'))
                            saved = PERSISTED.search(text)
                            if again is not None:
                                persisted[again] = budget - got
                            elif saved and budget > got:
                                persisted[saved.group(1)] = budget - got
                    elif (b.get('type') == 'text' and skill_loading
                          and b.get('text', '').startswith(SKILL_LOADED)):
                        # The Skill call's result only says it launched; the
                        # skill's text comes in the message after it.
                        m['doc_bytes_read'] += min(skill_loading, len(b['text'].encode('utf-8')))
                        skill_loading = 0

    if result is not None:
        model_usage = result.get('modelUsage')
        if isinstance(model_usage, dict) and model_usage:
            for u in model_usage.values():
                _add_usage(m, u, camel=True)
        else:
            _add_usage(m, result.get('usage') or {}, camel=False)
        m['cost_usd'] = round(float(result.get('total_cost_usd') or 0), 6)
        m['duration_s'] = round((result.get('duration_ms') or 0) / 1000, 1)
        m['turns'] = int(result.get('num_turns') or 0)
        sub = result.get('subtype') or 'success'
        m['status'] = 'error' if sub == 'success' and result.get('is_error') else sub
    else:
        for u in usage_by_msg.values():
            _add_usage(m, u, camel=False)
        m['duration_s'] = round(wall_s, 1)
        m['turns'] = len(usage_by_msg)
    if status is not None:
        m['status'] = status
    m['finished'] = m['status'] == 'success'
    return m


def final_text(lines) -> str:
    """The agent's final message: the result text, else its last text block."""
    last = ''
    for line in lines:
        try:
            e = json.loads(line)
        except ValueError:
            continue
        if e.get('type') == 'result' and isinstance(e.get('result'), str):
            return e['result']
        if e.get('type') == 'assistant' and not e.get('parent_tool_use_id'):
            for b in (e.get('message') or {}).get('content') or []:
                if isinstance(b, dict) and b.get('type') == 'text' and b.get('text', '').strip():
                    last = b['text']
    return last


def init_event(lines) -> dict | None:
    for line in lines:
        try:
            e = json.loads(line)
        except ValueError:
            continue
        if e.get('type') == 'system' and e.get('subtype') == 'init':
            return e
    return None


def rebuild(run_dir: str) -> dict:
    """metrics.json of a run folder again, from its transcript, counted the way
    this file counts now. What the transcript can't tell is kept from the old
    metrics.json: a timeout (run.py's status) and the wall time of a run that
    has no result event."""
    d = os.path.abspath(run_dir)
    with open(os.path.join(os.path.dirname(os.path.dirname(d)), 'meta.json'), encoding='utf-8') as f:
        plugin = json.load(f)['plugin_dir']
    try:
        with open(os.path.join(d, 'metrics.json'), encoding='utf-8') as f:
            old = json.load(f)
    except (OSError, ValueError):
        old = {}
    with open(os.path.join(d, 'transcript.jsonl'), encoding='utf-8', errors='replace') as f:
        lines = f.read().splitlines()
    status = old.get('status') if old.get('status') == 'timeout' else None
    m = compute(lines, plugin, status=status, wall_s=float(old.get('duration_s') or 0))
    with open(os.path.join(d, 'metrics.json'), 'w', encoding='utf-8') as f:
        f.write(json.dumps(m, indent=2) + '\n')
    return m


if __name__ == '__main__':
    if len(sys.argv) >= 3 and sys.argv[1] == '--rebuild':
        for run_dir in sys.argv[2:]:
            m = rebuild(run_dir)
            print(f"{run_dir}: {m['status']}, doc_bytes_read {m['doc_bytes_read']} "
                  f"(doc_file_bytes {m['doc_file_bytes']})")
        sys.exit(0)
    if len(sys.argv) != 3:
        sys.exit(__doc__.split('\n\n')[1])
    with open(sys.argv[1], encoding='utf-8') as f:
        print(json.dumps(compute(f.readlines(), sys.argv[2]), indent=2))

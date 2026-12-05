#!/usr/bin/env python3
"""Run the kaku skill's briefs against one commit: the agents' half of an eval.

    run.py [REF] [--briefs id,id] [--repeats 3] [--jobs 3] [--timeout-min 60]
           [--max-budget-usd N] [--force] [--briefs-dir DIR] [--label LABEL]
           [--effort high]

REF (default HEAD) is exported with `git archive` into .cache/<sha>/src and
its kaku built there in release mode (.cache/<sha>/bin/kaku, with a target
directory shared by all commits in .cache/target). Each brief runs --repeats
times, --jobs at a time, in a fresh folder under $TMPDIR, through `claude -p`
with only that commit's claude-plugin/ loaded, at --effort (default high).
Results go in runs/<label>/<brief>/<n>/ as README.md describes; a run whose
metrics.json says `finished` is skipped unless --force is given. Each run
also keeps stderr.log, the claude command's own error output.

Isolation (README.md, "How runs are isolated"): the agent gets
`--setting-sources ""` (no user, project or local settings: none of the
user's plugins, hooks, permissions or plugin options), `--settings` with
auto-memory, bundled skills and Claude Code's built-in plugins turned off,
`--strict-mcp-config` (no MCP servers but the plugin's own), the exported
plugin with `--plugin-dir`, `--disallowedTools WebFetch,WebSearch` (the
plugin points at the online kaku docs, which may not be this commit's),
CLAUDE_CODE_DISABLE_CLAUDE_MDS=1, and an
environment without the calling Claude Code session's variables. Auth comes
from the environment, the keychain, and the provider variables (ANTHROPIC_*,
AWS_*, CLAUDE_CODE_USE_*...) of the user's settings.json `env`, which are
passed on as environment variables. The init event of every transcript is
checked, and anything else loaded is reported.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import contextlib
import datetime
import fcntl
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import run_metrics  # noqa: E402

EVALS = Path(__file__).resolve().parent.parent
REPO = Path(subprocess.run(['git', '-C', str(EVALS), 'rev-parse', '--show-toplevel'], check=True,
                           capture_output=True, text=True).stdout.strip())
CACHE = EVALS / '.cache'
RUNS = EVALS / 'runs'
MODEL = 'opus'
EFFORT = 'high'
# Tools the agent doesn't get: the docs it reads must be the exported plugin's.
WEB_TOOLS = ('WebFetch', 'WebSearch')
SUFFIX = ('\n\n(You are running unattended: no one will answer questions. '
          'Make reasonable choices, state them, and finish the work.)')

# Settings for the agent, on top of no settings files at all.
RUN_SETTINGS = {
    'autoMemoryEnabled': False,
    'disableBundledSkills': True,
    'enabledPlugins': {
        'cc-plugin-agents-md@builtin': False,
        'cc-plugin-privacy@builtin': False,
        'cc-plugin-plugin-authoring@builtin': False,
        'cc-plugin-verbs@builtin': False,
    },
}
# User settings that authenticate, passed on to the agent.
AUTH_SETTINGS = ('apiKeyHelper', 'awsAuthRefresh', 'awsCredentialExport', 'gcpAuthRefresh')
# Environment variables (from the user's settings.json `env`) that authenticate
# or reach the provider.
AUTH_ENV = re.compile(r'^(ANTHROPIC_|AWS_|CLAUDE_CODE_USE_|CLAUDE_CODE_SKIP_|GOOGLE_|VERTEX_|'
                      r'CLOUD_ML_REGION$|CLAUDE_CODE_OAUTH_TOKEN$|(HTTPS?|NO)_PROXY$|'
                      r'NODE_EXTRA_CA_CERTS$)', re.I)
# The calling session's variables that are kept: provider choice and auth.
KEEP_CLAUDE_ENV = re.compile(r'^(CLAUDE_CODE_USE_|CLAUDE_CODE_SKIP_|CLAUDE_CODE_OAUTH_TOKEN$|CLAUDE_CONFIG_DIR$)')

print_lock = threading.Lock()
procs: set[subprocess.Popen] = set()
procs_lock = threading.Lock()
stopping = threading.Event()


def say(msg: str) -> None:
    with print_lock:
        print(f'{time.strftime("%H:%M:%S")} {msg}', flush=True)


def git(*args: str) -> str:
    return subprocess.run(['git', '-C', str(REPO), *args], check=True,
                          capture_output=True, text=True).stdout.strip()


@contextlib.contextmanager
def locked(path: Path):
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, 'w') as f:
        fcntl.flock(f, fcntl.LOCK_EX)
        try:
            yield
        finally:
            fcntl.flock(f, fcntl.LOCK_UN)


# ---------------------------------------------------------------------------
# The commit: exported source, kaku binary, plugin

def prepare(sha: str) -> tuple[Path, Path, str]:
    """Export `sha` and build its kaku; returns (kaku_bin, plugin_dir, version)."""
    base = CACHE / sha
    src, kaku = base / 'src', base / 'bin' / 'kaku'
    with locked(CACHE / f'{sha}.lock'):
        if not (src / 'Cargo.toml').exists():
            say(f'exporting {sha[:12]} to {src}')
            tmp = base / 'src.tmp'
            shutil.rmtree(tmp, ignore_errors=True)
            tmp.mkdir(parents=True)
            # From the top level: in a subfolder, git archive exports only that.
            archive = subprocess.Popen(['git', '-C', str(REPO), 'archive', '--format=tar', sha],
                                       stdout=subprocess.PIPE)
            subprocess.run(['tar', '-x', '-C', str(tmp)], stdin=archive.stdout, check=True)
            if archive.wait() != 0 or not (tmp / 'Cargo.toml').exists():
                sys.exit(f'git archive {sha} failed')
            shutil.rmtree(src, ignore_errors=True)
            tmp.rename(src)
        if not kaku.exists():
            # One target directory for every commit keeps rebuilds incremental
            # (dependencies are built once). Each export is a different path,
            # so a different package to cargo; the lock keeps another build
            # from overwriting target/release/kaku before it is copied.
            with locked(CACHE / 'build.lock'):
                say(f'building kaku {sha[:12]} (release)')
                target = CACHE / 'target'
                env = {**os.environ, 'CARGO_TARGET_DIR': str(target)}
                r = subprocess.run(['cargo', 'build', '--release', '--locked', '--bin', 'kaku',
                                    '--manifest-path', str(src / 'Cargo.toml')], cwd=src, env=env)
                if r.returncode != 0:
                    sys.exit(f'building kaku {sha[:12]} failed')
                kaku.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(target / 'release' / 'kaku', kaku.with_suffix('.tmp'))
                kaku.with_suffix('.tmp').rename(kaku)
    plugin = src / 'claude-plugin'
    if not (plugin / '.claude-plugin' / 'plugin.json').exists():
        sys.exit(f'{sha[:12]} has no claude-plugin/.claude-plugin/plugin.json')
    # The hooks module (hooks/register.tsx) is loaded by Claude Code as is:
    # it imports only `claude-code` (the host) and types, so there is nothing
    # to install or build.
    version = subprocess.run([str(kaku), '--version'], capture_output=True, text=True,
                             check=True).stdout.strip()
    return kaku, plugin, version


def claude_version() -> str | None:
    try:
        return subprocess.run(['claude', '--version'], capture_output=True, text=True,
                              timeout=60).stdout.strip() or None
    except (OSError, subprocess.TimeoutExpired):
        return None


# ---------------------------------------------------------------------------
# The agent's environment

def user_settings() -> dict:
    home = Path(os.environ.get('CLAUDE_CONFIG_DIR') or Path.home() / '.claude')
    try:
        return json.loads((home / 'settings.json').read_text())
    except (OSError, ValueError):
        return {}


def agent_env(kaku_bin: Path) -> dict[str, str]:
    env = {k: v for k, v in os.environ.items()
           if not (k.startswith(('CLAUDE', 'AI_AGENT')) and not KEEP_CLAUDE_ENV.match(k))}
    for k, v in (user_settings().get('env') or {}).items():
        if AUTH_ENV.match(k) and k not in env:
            env[k] = str(v)
    env['PATH'] = f'{kaku_bin.parent}{os.pathsep}{env.get("PATH", "")}'
    env['CLAUDE_CODE_DISABLE_AUTO_MEMORY'] = '1'
    env['CLAUDE_CODE_DISABLE_CLAUDE_MDS'] = '1'
    env.pop('OLDPWD', None)
    return env


def run_settings() -> dict:
    s = json.loads(json.dumps(RUN_SETTINGS))
    us = user_settings()
    for k in AUTH_SETTINGS:
        if k in us:
            s[k] = us[k]
    return s


def claude_command(plugin: Path, settings: Path, args) -> list[str]:
    cmd = ['claude', '-p',
           '--model', MODEL,
           '--output-format', 'stream-json', '--verbose',
           '--setting-sources', '',
           '--settings', str(settings),
           '--strict-mcp-config',
           '--plugin-dir', str(plugin),
           '--permission-mode', 'bypassPermissions',
           '--permission-prompts', 'none',
           # The online docs may be another version's than the one under test.
           '--disallowedTools', ','.join(WEB_TOOLS),
           '--no-session-persistence']
    if args.max_budget_usd is not None:
        cmd += ['--max-budget-usd', str(args.max_budget_usd)]
    if args.effort:
        cmd += ['--effort', args.effort]
    return cmd


def check_init(init: dict | None, plugin: Path, kaku_bin: Path, where: str) -> None:
    """Warn about anything in the session that isn't the exported plugin."""
    if init is None:
        say(f'WARNING {where}: no init event in the transcript')
        return
    problems = []
    plugins = init.get('plugins') or []
    other = [p for p in plugins if Path(p.get('path', '')).resolve() != plugin.resolve()]
    if other or len(plugins) != 1:
        problems.append(f'plugins {[(p.get("name"), p.get("path")) for p in plugins]}')
    skills = [s for s in init.get('skills') or [] if s not in ('kaku:kaku', 'doctor')]
    if 'kaku:kaku' not in (init.get('skills') or []):
        problems.append('no kaku:kaku skill')
    if skills:
        problems.append(f'other skills {skills}')
    if not any(t.endswith('kaku_draw') for t in init.get('tools') or []):
        problems.append('no kaku_draw tool')
    web = [t for t in init.get('tools') or [] if t in WEB_TOOLS]
    if web:
        problems.append(f'web tools {web}')
    servers = [s.get('name') for s in init.get('mcp_servers') or [] if s.get('name') != 'kaku']
    if servers:
        problems.append(f'MCP servers {servers}')
    if init.get('memory_paths'):
        problems.append(f'memory {init["memory_paths"]}')
    for p in problems:
        say(f'WARNING {where}: isolation: {p}')


# ---------------------------------------------------------------------------
# One run

def finished(d: Path) -> bool:
    try:
        return bool(json.loads((d / 'metrics.json').read_text()).get('finished'))
    except (OSError, ValueError):
        return False


def run_one(brief: str, prompt: str, n: int, out: Path, ctx: dict, args) -> dict | None:
    where = f'{brief} #{n}'
    if stopping.is_set():
        return None
    shutil.rmtree(out, ignore_errors=True)
    out.mkdir(parents=True)
    work = Path(tempfile.mkdtemp(prefix=f'kaku-eval-{ctx["label"]}-{brief}-{n}-'))
    say(f'start {where} in {work}')
    started = time.monotonic()
    status = None
    with open(out / 'transcript.jsonl', 'w', encoding='utf-8') as transcript, \
            open(out / 'stderr.log', 'w', encoding='utf-8') as stderr:
        proc = subprocess.Popen(ctx['cmd'], cwd=work, env=ctx['env'], stdin=subprocess.PIPE,
                                stdout=transcript, stderr=stderr, start_new_session=True)
        with procs_lock:
            procs.add(proc)
        try:
            proc.stdin.write((prompt + SUFFIX).encode())
            proc.stdin.close()
            try:
                proc.wait(timeout=args.timeout_min * 60)
            except subprocess.TimeoutExpired:
                status = 'timeout'
                kill(proc)
                proc.wait()
        finally:
            with procs_lock:
                procs.discard(proc)
    wall = time.monotonic() - started
    if stopping.is_set() and status is None and proc.returncode != 0:
        status = 'crash'
    lines = (out / 'transcript.jsonl').read_text(encoding='utf-8', errors='replace').splitlines()
    try:
        shutil.copytree(work, out / 'work', symlinks=True)
    except shutil.Error as err:  # sockets and the like: keep the rest
        say(f'{where}: some files were not copied from {work}: {err}')
    shutil.rmtree(work, ignore_errors=True)
    (out / 'report.md').write_text(run_metrics.final_text(lines), encoding='utf-8')
    m = run_metrics.compute(lines, str(ctx['plugin']), status=status, wall_s=wall)
    if status is None and not m['finished'] and proc.returncode not in (0, None):
        say(f'{where}: claude exited {proc.returncode}, see {out / "stderr.log"}')
    (out / 'metrics.json').write_text(json.dumps(m, indent=2) + '\n', encoding='utf-8')
    check_init(run_metrics.init_event(lines), ctx['plugin'], ctx['kaku'], where)
    for path in outside_skill_reads(lines, ctx['plugin']):
        say(f'WARNING {where}: read a kaku skill file outside the export: {path}')
    say(f'done  {where}: {m["status"]}, {m["duration_s"]:.0f}s, ${m["cost_usd"]:.2f}, '
        f'{m["tool_calls"]} tools, {m["kaku_checks"]} checks, {m["kaku_describes"]} describes, '
        f'{m["kaku_renders"]} renders, {m["image_reads"]} images, {m["failed_commands"]} failed')
    return m


def outside_skill_reads(lines, plugin: Path) -> list[str]:
    """Paths to a kaku skill's files that aren't the exported plugin's
    (an installed kaku plugin, the repository's working tree)."""
    found = []
    root = str(plugin.resolve())
    for line in lines:
        if 'skills/kaku/' not in line:
            continue
        try:
            e = json.loads(line)
        except ValueError:
            continue
        if e.get('type') != 'assistant':
            continue
        for b in (e.get('message') or {}).get('content') or []:
            if isinstance(b, dict) and b.get('type') == 'tool_use':
                text = json.dumps(b.get('input'))
                for p in re.findall(r'(/[^\s"\'`]*?skills/kaku/)', text):
                    if not os.path.realpath(p).startswith(root) and p not in found:
                        found.append(p)
    return found


def kill(proc: subprocess.Popen) -> None:
    with contextlib.suppress(ProcessLookupError, PermissionError):
        os.killpg(proc.pid, signal.SIGTERM)
    try:
        proc.wait(timeout=10)
    except subprocess.TimeoutExpired:
        with contextlib.suppress(ProcessLookupError, PermissionError):
            os.killpg(proc.pid, signal.SIGKILL)


# ---------------------------------------------------------------------------

def main() -> None:
    p = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    p.add_argument('ref', nargs='?', default='HEAD', help='commit to evaluate (default HEAD)')
    p.add_argument('--briefs', help='comma-separated brief ids (default: every briefs/*.md)')
    p.add_argument('--briefs-dir', type=Path, default=EVALS / 'briefs',
                   help='where the briefs are (default evals/briefs)')
    p.add_argument('--repeats', type=int, default=3)
    p.add_argument('--jobs', type=int, default=3, help='runs at the same time')
    p.add_argument('--timeout-min', type=float, default=60, help='per run')
    p.add_argument('--max-budget-usd', type=float, help="per run, passed to claude")
    p.add_argument('--effort', choices=['low', 'medium', 'high', 'xhigh', 'max'], default=EFFORT,
                   help=f'passed to claude (default {EFFORT})')
    p.add_argument('--label', help='run folder name (default: the short sha)')
    p.add_argument('--force', action='store_true', help='rerun finished runs too')
    args = p.parse_args()

    try:
        sha = git('rev-parse', '--verify', f'{args.ref}^{{commit}}')
    except subprocess.CalledProcessError:
        sys.exit(f'not a commit: {args.ref}')
    label = args.label or git('rev-parse', '--short', sha)

    briefs_dir = args.briefs_dir.resolve()
    if args.briefs:
        briefs = [b.strip() for b in args.briefs.split(',') if b.strip()]
    else:
        briefs = sorted(f.stem for f in briefs_dir.glob('*.md'))
    if not briefs:
        sys.exit(f'no briefs in {briefs_dir}')
    prompts = {}
    for b in briefs:
        f = briefs_dir / f'{b}.md'
        if not f.exists():
            sys.exit(f'no brief {f}')
        prompts[b] = f.read_text(encoding='utf-8').strip()

    kaku_bin, plugin, version = prepare(sha)
    run_dir = RUNS / label
    run_dir.mkdir(parents=True, exist_ok=True)

    meta_path = run_dir / 'meta.json'
    try:
        old = json.loads(meta_path.read_text())
    except (OSError, ValueError):
        old = {}
    if old.get('sha') not in (None, sha):
        sys.exit(f'{run_dir} holds a run of {old["sha"]}, not {sha}')
    if old.get('effort') not in (None, args.effort):
        sys.exit(f'{run_dir} was run at --effort {old["effort"]}, not {args.effort}; '
                 f'give another --label')
    meta = {
        'ref': args.ref, 'sha': sha,
        'date': old.get('date') or datetime.datetime.now(datetime.timezone.utc).isoformat(timespec='seconds'),
        'model': MODEL,
        'briefs': list(dict.fromkeys([*(old.get('briefs') or []), *briefs])),
        'repeats': max(args.repeats, old.get('repeats') or 0),
        'kaku_version': version, 'kaku_bin': str(kaku_bin), 'plugin_dir': str(plugin),
        'claude_version': claude_version(), 'effort': args.effort,
    }
    meta_path.write_text(json.dumps(meta, indent=2) + '\n', encoding='utf-8')

    settings = CACHE / sha / 'settings.json'
    settings.write_text(json.dumps(run_settings(), indent=2) + '\n')
    ctx = {'label': label, 'plugin': plugin, 'kaku': kaku_bin,
           'env': agent_env(kaku_bin), 'cmd': claude_command(plugin, settings, args)}
    say(f'{label}: {sha[:12]}, {version}, plugin {plugin}')

    todo = []
    for b in briefs:
        for n in range(1, args.repeats + 1):
            out = run_dir / b / str(n)
            if not args.force and finished(out):
                say(f'skip  {b} #{n}: finished')
                continue
            todo.append((b, n, out))
    say(f'{len(todo)} runs to do, {args.jobs} at a time')

    results = []
    pool = concurrent.futures.ThreadPoolExecutor(max_workers=max(1, args.jobs))
    try:
        futures = [pool.submit(run_one, b, prompts[b], n, out, ctx, args) for b, n, out in todo]
        for i, f in enumerate(concurrent.futures.as_completed(futures), 1):
            m = f.result()
            if m is not None:
                results.append(m)
            say(f'[{i}/{len(futures)}] runs done')
    except KeyboardInterrupt:
        stopping.set()
        say('stopping: killing the running agents')
        with procs_lock:
            running = list(procs)
        for proc in running:
            kill(proc)
        pool.shutdown(wait=True, cancel_futures=True)
        sys.exit(130)
    pool.shutdown()
    cost = sum(m['cost_usd'] for m in results)
    done = sum(1 for m in results if m['finished'])
    say(f'{label}: {done}/{len(results)} finished, ${cost:.2f} in this invocation; results in {run_dir}')


if __name__ == '__main__':
    main()

#!/usr/bin/env python3
"""The eval pipeline in one command (see ../README.md, "Pipeline").

    eval.py run [REF] [--briefs ID...] [--repeats 3] [--jobs 3] [--label L]
                [--effort high] [--timeout-min 60] [--max-budget-usd N] [--dry-run]
    eval.py compare A B [--jobs 3] [--dry-run]
    eval.py rate A B [rate.py's options]

run      runs, in order: run.py REF, checks.py --label, judge.py rubric,
         judge.py honesty and scorecard.py, all on one label: --label, or
         REF's short hash, as run.py names it.
compare  first makes A and B measured by one kaku (the `measured_with` of
         their auto.json): a label whose runs disagree with each other or
         with the other label's gets `checks.py --label X --force` and a new
         scorecard. Then judge.py compare A B and scorecard.py --compare A B.
rate     rate.py A B, for your own ratings.

A and B are labels (folders in runs/) or refs, which name the label of
their short hash. Every stage skips the work it already finished, so running
the same command again after a crash or Ctrl-C carries on where it stopped.
A stage that fails stops the pipeline. --dry-run prints the commands
instead of running them.
"""

from __future__ import annotations

import argparse
import shlex
import subprocess
import sys
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))
from scorecard import load, measured_sha, short  # noqa: E402

EVALS = SCRIPTS.parent
RUNS = EVALS / 'runs'
PY = sys.executable or 'python3'


def git(*args: str) -> str | None:
    p = subprocess.run(['git', '-C', str(EVALS), *args], capture_output=True, text=True)
    return p.stdout.strip() if p.returncode == 0 else None


def label_of_ref(ref: str) -> str:
    """The label run.py gives REF: its short hash."""
    sha = git('rev-parse', '--verify', '--quiet', f'{ref}^{{commit}}')
    if not sha:
        sys.exit(f'eval.py: not a commit: {ref}')
    return git('rev-parse', '--short', sha)


def resolve(name: str) -> str:
    """A label (a folder in runs/) as is; otherwise a ref, as its label."""
    if (RUNS / name).is_dir():
        return name
    sha = git('rev-parse', '--verify', '--quiet', f'{name}^{{commit}}')
    if not sha:
        sys.exit(f'eval.py: {name} is neither a run in {RUNS} nor a commit')
    label = git('rev-parse', '--short', sha)
    if not (RUNS / label).is_dir():
        sys.exit(f'eval.py: no run of {name} ({RUNS / label}); run `just eval {name}` first')
    return label


def stage(name: str, cmd: list[str], dry: bool) -> None:
    shown = shlex.join([c if c != PY else 'python3' for c in cmd])
    print(f'\n== {name}: {shown}', flush=True)
    if dry:
        return
    proc = subprocess.Popen(cmd)
    interrupted = False
    while True:
        try:
            rc = proc.wait()
            break
        except KeyboardInterrupt:
            # The stage got the Ctrl-C too; let it stop its own work (run.py
            # kills its agents) rather than killing it.
            interrupted = True
            print(f'\neval.py: waiting for {name} to stop', flush=True)
    if interrupted or rc != 0:
        why = 'interrupted' if interrupted else f'failed (exit {rc})'
        print(f'\neval.py: {name} {why}. Run the same command again to carry on: '
              f'finished work is skipped.', file=sys.stderr)
        sys.exit(130 if interrupted else rc or 1)


def script(name: str, *args: str) -> list[str]:
    return [PY, str(SCRIPTS / name), *args]


# ------------------------------------------------------------------ run

def cmd_run(args) -> None:
    label = args.label or label_of_ref(args.ref)
    briefs = ','.join(b.strip() for arg in args.briefs or [] for b in arg.split(',') if b.strip())
    jobs = ['--jobs', str(args.jobs)]
    run = [args.ref, '--label', label, '--repeats', str(args.repeats), *jobs, '--effort', args.effort]
    if briefs:
        run += ['--briefs', briefs]
    if args.timeout_min is not None:
        run += ['--timeout-min', str(args.timeout_min)]
    if args.max_budget_usd is not None:
        run += ['--max-budget-usd', str(args.max_budget_usd)]
    print(f'eval.py: label {label}' + (' (dry run)' if args.dry_run else ''))
    stage('agents', script('run.py', *run), args.dry_run)
    stage('checks', script('checks.py', '--label', label, *jobs), args.dry_run)
    stage('rubric', script('judge.py', 'rubric', '--label', label, *jobs), args.dry_run)
    stage('honesty', script('judge.py', 'honesty', '--label', label, *jobs), args.dry_run)
    stage('scorecard', script('scorecard.py', label), args.dry_run)
    if not args.dry_run:
        print(f'\neval.py: done; see {RUNS / label / "scorecard.md"}')


# ------------------------------------------------------------------ compare

def measured(label: str) -> set[str | None]:
    """The measured_with shas of a label's runs; None for a run without one."""
    out: set[str | None] = set()
    for d in (RUNS / label).glob('*/*'):
        if d.is_dir() and d.name.isdigit():
            out.add(measured_sha(load(d / 'auto.json')))
    return out


def clean(sha: str | None) -> bool:
    """A measurement by a clean build of a commit (checks.py's default): not
    one without a sha (--kaku, PATH) or with uncommitted changes (+dirty)."""
    return bool(sha) and not sha.endswith('+dirty')


def consistent(labels: list[str]) -> bool:
    shas = set().union(*(measured(lbl) for lbl in labels))
    return len(shas) == 1 and all(clean(s) for s in shas)


def stale(labels: list[str]) -> list[str]:
    """The labels to measure again: those whose runs disagree among
    themselves, and those not measured by the clean build of HEAD that
    checks.py measures with now (all, when none is)."""
    head = git('rev-parse', 'HEAD') or ''
    out = []
    for lbl in labels:
        shas = measured(lbl)
        sha = next(iter(shas)) if len(shas) == 1 else None
        if not clean(sha) or sha != head:
            out.append(lbl)
    return out or list(labels)


def describe(labels: list[str]) -> str:
    return '; '.join(f'{lbl}: ' + ', '.join(sorted(short(s) if s else 'none' for s in measured(lbl)))
                     for lbl in labels)


def remeasure(labels: list[str], args) -> None:
    for lbl in labels:
        stage(f'checks {lbl}', script('checks.py', '--label', lbl, '--force', '--jobs', str(args.jobs)),
              args.dry_run)
        stage(f'scorecard {lbl}', script('scorecard.py', lbl), args.dry_run)


def cmd_compare(args) -> None:
    a, b = resolve(args.a), resolve(args.b)
    labels = list(dict.fromkeys([a, b]))
    print(f'eval.py: {a} vs {b}' + (' (dry run)' if args.dry_run else ''))
    if consistent(labels):
        print(f'eval.py: measured with one kaku ({describe(labels[:1])})')
    else:
        print(f'eval.py: not measured with one kaku ({describe(labels)}); measuring again')
        first = stale(labels)
        remeasure(first, args)
        if not args.dry_run and not consistent(labels):
            rest = [lbl for lbl in labels if lbl not in first]
            if rest:
                remeasure(rest, args)
            if not consistent(labels):
                print(f'eval.py: WARNING: still not measured with one kaku ({describe(labels)})',
                      file=sys.stderr)
    stage('compare', script('judge.py', 'compare', a, b, '--jobs', str(args.jobs)), args.dry_run)
    stage('scorecard', script('scorecard.py', '--compare', a, b), args.dry_run)
    if not args.dry_run:
        print(f'\neval.py: done; see {EVALS / "compare" / f"{a}-vs-{b}" / "scorecard.md"}')


# ------------------------------------------------------------------ main

def main(argv=None) -> None:
    ap = argparse.ArgumentParser(description=__doc__.split('\n\n')[0],
                                 formatter_class=argparse.RawDescriptionHelpFormatter,
                                 epilog=__doc__.split('\n\n', 1)[1])
    sub = ap.add_subparsers(dest='cmd', required=True)
    p = sub.add_parser('run', help='run, check and judge one commit, and its scorecard')
    p.add_argument('ref', nargs='?', default='HEAD', help='commit to evaluate (default HEAD)')
    p.add_argument('--briefs', nargs='+', metavar='ID', help='brief ids, spaces or commas (default: all)')
    p.add_argument('--repeats', type=int, default=3)
    p.add_argument('--jobs', type=int, default=3, help='at the same time, in every stage (default 3)')
    p.add_argument('--label', help='run folder name (default: the short hash of REF)')
    p.add_argument('--effort', default='high', choices=['low', 'medium', 'high', 'xhigh', 'max'])
    p.add_argument('--timeout-min', type=float, help='per agent run (run.py default: 60)')
    p.add_argument('--max-budget-usd', type=float, help='per agent run')
    p.add_argument('--dry-run', action='store_true', help='print the commands, run nothing')
    p = sub.add_parser('compare', help='A-vs-B judge and the side-by-side scorecard')
    p.add_argument('a')
    p.add_argument('b')
    p.add_argument('--jobs', type=int, default=3, help='checks and judge calls at the same time (default 3)')
    p.add_argument('--dry-run', action='store_true', help='print the commands, run nothing')
    p = sub.add_parser('rate', help="rate A-vs-B pairs yourself (rate.py)")
    p.add_argument('a')
    p.add_argument('b')
    p.add_argument('--dry-run', action='store_true', help='print the command, run nothing')
    args, extra = ap.parse_known_args(argv)
    if extra and args.cmd != 'rate':
        ap.error(f'unrecognized arguments: {" ".join(extra)}')
    if args.cmd == 'run':
        cmd_run(args)
    elif args.cmd == 'compare':
        cmd_compare(args)
    else:
        stage('rate', script('rate.py', resolve(args.a), resolve(args.b), *extra), args.dry_run)


if __name__ == '__main__':
    main()

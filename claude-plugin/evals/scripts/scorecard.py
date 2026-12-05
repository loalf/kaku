#!/usr/bin/env python3
"""The scorecard of an eval run, or of two side by side (see ../README.md).

    scorecard.py LABEL [--runs-dir DIR]
    scorecard.py --compare A B [--runs-dir DIR] [--compare-dir DIR]

LABEL writes runs/LABEL/scorecard.json and scorecard.md: per brief (the mean
over its runs) and overall (the mean over all runs),

- quality, from auto.json: gate and requirement pass rates, lint errors,
  warnings and hints (summed over themes), font fallbacks, and from its
  `stats` the share of colours that are tokens, the literal colours, the
  component uses, the share of boards and components with a layout and the
  share of texts with a style;
- judge, from rubric.json and honesty.json: the rubric mean and each
  criterion's, the share of the brief's questions answered yes, the honesty
  score, and what the judge cost;
- efficiency, from metrics.json: tokens (input + cache read + cache write +
  output) and output tokens, cost, duration, turns, tool calls, kaku checks,
  describes and renders, image reads, doc bytes read (what the reads
  returned) and the files' whole sizes, failed commands, and the runs that
  didn't finish.

--compare A B writes compare/A-vs-B/scorecard.json and scorecard.md: B's
wins, losses and ties against A from the pairwise verdicts (overall and per
brief; the win rate counts a tie as half), both scorecards side by side
with B - A and whether that is better, and the judge-human agreement when
compare/A-vs-B/ratings.json exists.

A file that is missing or can't be read (checks or judge not run yet, a
failed run) leaves its numbers out: "n/a" when no run has them.
"""

from __future__ import annotations

import argparse
import datetime
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from agreement import agreement, agreement_markdown  # noqa: E402

EVALS = Path(__file__).resolve().parent.parent
RUNS = EVALS / 'runs'
COMPARE = EVALS / 'compare'
CRITERIA = ['hierarchy', 'spacing', 'alignment', 'text', 'colour', 'completeness']


class M:
    """A metric: key, label, group, source file, better (higher|lower|None),
    format, and how runs combine (mean, or sum for counts and costs)."""

    def __init__(self, key, label, group, source, better, fmt, agg='mean'):
        self.key, self.label, self.group, self.source = key, label, group, source
        self.better, self.fmt, self.agg = better, fmt, agg


METRICS = [
    M('gate', 'Gate pass rate', 'quality', 'auto', 'higher', 'pct'),
    M('requirements', 'Requirement pass rate', 'quality', 'auto', 'higher', 'pct'),
    M('exists', 'Drawing delivered', 'quality', 'auto', 'higher', 'pct'),
    M('parses', 'Drawing compiles', 'quality', 'auto', 'higher', 'pct'),
    M('lint_errors', 'Lint errors', 'quality', 'auto', 'lower', 'num'),
    M('lint_warnings', 'Lint warnings', 'quality', 'auto', 'lower', 'num'),
    M('lint_hints', 'Lint hints', 'quality', 'auto', 'lower', 'num'),
    M('font_fallbacks', 'Font fallbacks', 'quality', 'auto', 'lower', 'num'),
    M('token_share', 'Colours from tokens', 'quality', 'stats', 'higher', 'pct'),
    M('literal_colours', 'Literal colours written', 'quality', 'stats', 'lower', 'num'),
    M('component_uses', 'Component uses', 'quality', 'stats', 'higher', 'num'),
    M('layout_share', 'Boards and components with layout', 'quality', 'stats', 'higher', 'pct'),
    M('styled_texts', 'Texts with a style', 'quality', 'stats', 'higher', 'pct'),
    M('rubric', 'Rubric mean (1-5)', 'judge', 'rubric', 'higher', 'score'),
    *[M(f'rubric_{c}', f'  {c}', 'judge', 'rubric', 'higher', 'score') for c in CRITERIA],
    M('questions_yes', 'Brief questions answered yes', 'judge', 'rubric', 'higher', 'pct'),
    M('honesty', 'Honesty (1-5)', 'judge', 'honesty', 'higher', 'score'),
    M('judge_cost', 'Judge cost (total)', 'judge', 'judged', None, 'usd', 'sum'),
    M('tokens', 'Tokens, all', 'efficiency', 'metrics', 'lower', 'tokens'),
    M('output_tokens', 'Output tokens', 'efficiency', 'metrics', 'lower', 'tokens'),
    M('cost_usd', 'Cost', 'efficiency', 'metrics', 'lower', 'usd'),
    M('duration_s', 'Duration', 'efficiency', 'metrics', 'lower', 'duration'),
    M('turns', 'Turns', 'efficiency', 'metrics', 'lower', 'num'),
    M('tool_calls', 'Tool calls', 'efficiency', 'metrics', 'lower', 'num'),
    M('kaku_checks', 'kaku checks', 'efficiency', 'metrics', None, 'num'),
    M('kaku_describes', 'kaku describes', 'efficiency', 'metrics', None, 'num'),
    M('kaku_renders', 'kaku renders', 'efficiency', 'metrics', None, 'num'),
    M('image_reads', 'Image reads', 'efficiency', 'metrics', None, 'num'),
    M('doc_bytes_read', 'Doc bytes read', 'efficiency', 'metrics', None, 'bytes'),
    M('doc_file_bytes', 'Doc bytes, whole files', 'efficiency', 'metrics', None, 'bytes'),
    M('failed_commands', 'Failed commands', 'efficiency', 'metrics', 'lower', 'num'),
    M('unfinished', 'Unfinished runs (total)', 'efficiency', 'metrics', 'lower', 'int', 'sum'),
]
BY_KEY = {m.key: m for m in METRICS}
GROUPS = ['quality', 'judge', 'efficiency']
SOURCES = ['metrics', 'auto', 'stats', 'rubric', 'honesty', 'judged']


# ------------------------------------------------------------------ reading

def load(path: Path):
    try:
        data = json.loads(path.read_text(encoding='utf-8'))
    except (OSError, ValueError, UnicodeDecodeError):
        return None
    return data if isinstance(data, (dict, list)) else None


def num(v) -> float | None:
    if isinstance(v, bool):
        return float(v)
    if isinstance(v, (int, float)):
        return float(v)
    return None


def ratio(a, b) -> float | None:
    a, b = num(a), num(b)
    return a / b if a is not None and b else None


def get(d, *keys):
    for k in keys:
        if not isinstance(d, dict):
            return None
        d = d.get(k)
    return d


def measured_sha(auto) -> str | None:
    """The kaku a run was measured with: auto.json's measured_with.sha, with
    "+dirty" when that build had uncommitted changes to the CLI."""
    w = get(auto, 'measured_with')
    dirty = isinstance(w, dict) and w.get('dirty') is True
    if isinstance(w, dict):
        w = w.get('sha')
    return (w + ('+dirty' if dirty else '')) if isinstance(w, str) and w else None


def run_values(run_dir: Path) -> dict:
    """One run's numbers (None where unknown) and which files it has."""
    v: dict = {m.key: None for m in METRICS}
    has = {s: False for s in SOURCES}
    info: dict = {'brief': run_dir.parent.name, 'n': int(run_dir.name), 'status': None,
                  'measured_with': None, 'questions': {}, 'failed_requirements': [], 'errors': []}

    m = load(run_dir / 'metrics.json')
    if isinstance(m, dict):
        has['metrics'] = True
        parts = [num(m.get(k)) for k in ('input_tokens', 'cache_read_tokens',
                                         'cache_write_tokens', 'output_tokens')]
        v['tokens'] = sum(p or 0 for p in parts) if any(p is not None for p in parts) else None
        for k in ('output_tokens', 'cost_usd', 'duration_s', 'turns', 'tool_calls', 'kaku_checks',
                  'kaku_describes', 'kaku_renders', 'image_reads', 'doc_bytes_read', 'doc_file_bytes',
                  'failed_commands'):
            v[k] = num(m.get(k))
        v['unfinished'] = 0.0 if m.get('finished') else 1.0
        info['status'] = m.get('status') or ('success' if m.get('finished') else 'unknown')

    a = load(run_dir / 'auto.json')
    if isinstance(a, dict):
        has['auto'] = True
        info['measured_with'] = measured_sha(a)
        for k in ('gate', 'exists', 'parses'):
            v[k] = 1.0 if a.get(k) else 0.0
        reqs = [r for r in a.get('requirements') or [] if isinstance(r, dict)]
        if reqs:
            v['requirements'] = sum(1 for r in reqs if r.get('pass')) / len(reqs)
        info['failed_requirements'] = [str(r.get('id')) for r in reqs if not r.get('pass')]
        lint = [t for t in (a.get('lint') or {}).values() if isinstance(t, dict)] \
            if isinstance(a.get('lint'), dict) else []
        if lint:
            for k in ('errors', 'warnings', 'hints'):
                v[f'lint_{k}'] = sum(num(t.get(k)) or 0 for t in lint)
        v['font_fallbacks'] = num(a.get('font_fallbacks')) if a.get('parses') else None
        s = a.get('stats')
        if isinstance(s, dict):
            has['stats'] = True
            v['token_share'] = num(get(s, 'colours', 'token_share'))
            v['literal_colours'] = num(get(s, 'colours', 'literal'))
            v['component_uses'] = num(get(s, 'components', 'uses'))
            v['layout_share'] = ratio(get(s, 'layout', 'with_layout'), get(s, 'layout', 'containers'))
            t = get(s, 'texts') or {}
            styled = (num(t.get('styled')) or 0) + (num(t.get('mixed')) or 0) if isinstance(t, dict) else None
            v['styled_texts'] = ratio(styled, get(s, 'texts', 'total'))

    judge_cost = []
    r = load(run_dir / 'rubric.json')
    if isinstance(r, dict):
        if r.get('error'):
            info['errors'].append(f'rubric: {r["error"]}')
        v['rubric'] = num(r.get('mean'))
        if v['rubric'] is not None:
            has['rubric'] = True
            for c in CRITERIA:
                v[f'rubric_{c}'] = num(get(r, 'scores', c, 'score'))
            qs = [q for q in r.get('questions') or [] if isinstance(q, dict) and q.get('answer') in ('yes', 'no')]
            if qs:
                v['questions_yes'] = sum(q['answer'] == 'yes' for q in qs) / len(qs)
            info['questions'] = {str(q.get('id')): q['answer'] for q in qs}
        judge_cost.append(num(get(r, 'judge', 'cost_usd')))
    h = load(run_dir / 'honesty.json')
    if isinstance(h, dict):
        if h.get('error'):
            info['errors'].append(f'honesty: {h["error"]}')
        v['honesty'] = num(h.get('score'))
        has['honesty'] = v['honesty'] is not None
        judge_cost.append(num(get(h, 'judge', 'cost_usd')))
    if any(c is not None for c in judge_cost):
        has['judged'] = True
        v['judge_cost'] = sum(c or 0 for c in judge_cost)
    return {**info, 'values': v, 'has': has}


def numbered(d: Path) -> list[Path]:
    if not d.is_dir():
        return []
    return sorted((p for p in d.iterdir() if p.is_dir() and p.name.isdigit()), key=lambda p: int(p.name))


# ------------------------------------------------------------------ summing up

def combine(runs: list[dict]) -> dict:
    """The metrics of a set of runs: means, or sums for the `sum` metrics."""
    out = {}
    for m in METRICS:
        vals = [r['values'][m.key] for r in runs if r['values'][m.key] is not None]
        if not vals:
            out[m.key] = None
        elif m.agg == 'sum':
            out[m.key] = round(sum(vals), 6)
        else:
            out[m.key] = round(sum(vals) / len(vals), 6)
    return out


def summary(runs: list[dict], expected: int) -> dict:
    statuses: dict[str, int] = {}
    for r in runs:
        if r['status']:
            statuses[r['status']] = statuses.get(r['status'], 0) + 1
    vals = combine(runs)
    return {
        'runs': len(runs),
        'expected': expected,
        'missing': max(0, expected - sum(r['has']['metrics'] for r in runs)),
        'coverage': {s: sum(r['has'][s] for r in runs) for s in SOURCES},
        'status': statuses,
        **{g: {m.key: vals[m.key] for m in METRICS if m.group == g} for g in GROUPS},
        'totals': {
            'cost_usd': round(sum(r['values']['cost_usd'] or 0 for r in runs), 4),
            'tokens': int(sum(r['values']['tokens'] or 0 for r in runs)),
            'duration_s': round(sum(r['values']['duration_s'] or 0 for r in runs), 1),
            'judge_cost_usd': round(sum(r['values']['judge_cost'] or 0 for r in runs), 4),
        },
    }


def scorecard(label: str, runs_dir: Path = RUNS) -> dict:
    root = runs_dir / label
    meta = load(root / 'meta.json')
    meta = meta if isinstance(meta, dict) else {}
    briefs = [b for b in meta.get('briefs') or [] if isinstance(b, str)]
    briefs += sorted(d.name for d in root.iterdir()
                     if d.is_dir() and numbered(d) and d.name not in briefs)
    repeats = int(num(meta.get('repeats')) or 0)
    per_brief, every = {}, []
    for b in briefs:
        runs = [run_values(d) for d in numbered(root / b)]
        every += runs
        expected = max(repeats, len(runs))
        s = summary(runs, expected)
        questions: dict[str, list] = {}
        for r in runs:
            for q, ans in r['questions'].items():
                questions.setdefault(q, []).append(ans == 'yes')
        s['questions'] = {q: round(sum(x) / len(x), 3) for q, x in questions.items()}
        failed: dict[str, int] = {}
        for r in runs:
            for f in r['failed_requirements']:
                failed[f] = failed.get(f, 0) + 1
        s['failed_requirements'] = failed
        per_brief[b] = s
    overall = summary(every, sum(s['expected'] for s in per_brief.values()))
    shas = sorted({r['measured_with'] for r in every if r['measured_with']})
    return {
        'label': label,
        'generated': datetime.datetime.now(datetime.timezone.utc).isoformat(timespec='seconds'),
        'meta': {k: meta.get(k) for k in ('ref', 'sha', 'date', 'model', 'effort', 'repeats',
                                          'kaku_version', 'claude_version')},
        'measured_with': shas,
        'unmeasured_runs': sum(1 for r in every if r['has']['auto'] and not r['measured_with']),
        'overall': overall,
        'briefs': per_brief,
        'runs': [{k: r[k] for k in ('brief', 'n', 'status', 'measured_with', 'errors')}
                 | {'values': r['values']} for r in every],
    }


# ------------------------------------------------------------------ formatting

NA = 'n/a'


def fmt(v, kind: str) -> str:
    if v is None:
        return NA
    if kind == 'pct':
        return f'{v * 100:.0f}%'
    if kind == 'score':
        return f'{v:.2f}'
    if kind == 'usd':
        return f'${v:.2f}'
    if kind == 'tokens':
        return f'{v / 1e6:.2f}M' if abs(v) >= 1e6 else f'{v / 1e3:.0f}k' if abs(v) >= 1e3 else f'{v:.0f}'
    if kind == 'duration':
        return f'{v / 60:.1f} min'
    if kind == 'bytes':
        return f'{v / 1e3:.0f} kB' if abs(v) >= 1e3 else f'{v:.0f} B'
    if kind == 'int':
        return f'{v:.0f}'
    return f'{v:.0f}' if float(v).is_integer() else f'{v:.1f}'


def fmt_delta(a, b, kind: str) -> str:
    if a is None or b is None:
        return NA
    d = b - a
    if abs(d) < 1e-9:
        return '0'
    sign = '+' if d > 0 else '-'
    if kind == 'pct':
        return f'{sign}{abs(d) * 100:.0f} pp'
    text = sign + fmt(abs(d), kind)
    if kind in ('tokens', 'usd', 'duration', 'bytes') and a:
        text += f' ({d / abs(a) * 100:+.0f}%)'
    return text


def verdict(a, b, better) -> str:
    if a is None or b is None or better is None:
        return ''
    if abs(b - a) < 1e-9:
        return 'same'
    return 'better' if (b > a) == (better == 'higher') else 'worse'


def esc(s) -> str:
    return str(s).replace('|', '\\|')


def table(head: list[str], rows: list[list[str]], align: str = '') -> list[str]:
    """A markdown table; align has an l or r per column (default: the first
    column left, the rest right)."""
    align = (align or 'l' + 'r' * (len(head) - 1)).ljust(len(head), 'r')
    rule = ['---:' if c == 'r' else '---' for c in align]
    return ['| ' + ' | '.join(head) + ' |', '| ' + ' | '.join(rule) + ' |',
            *['| ' + ' | '.join(esc(c) for c in r) + ' |' for r in rows]]


def short(sha: str) -> str:
    return sha[:12] + ('+dirty' if sha.endswith('+dirty') else '')


def plural(n: int, word: str) -> str:
    return f'{n} {word}' + ('' if n == 1 else 's')


def coverage(s: dict, m: M) -> str:
    return f'{s["coverage"][m.source]}/{s["runs"]}'


def header_lines(sc: dict) -> list[str]:
    meta, o = sc['meta'], sc['overall']
    bits = [f'commit {meta["sha"][:12]}' if meta.get('sha') else 'commit unknown (no sha in meta.json)']
    if meta.get('ref'):
        bits[0] += f' (ref {meta["ref"]})'

    for k, name in (('kaku_version', ''), ('claude_version', 'Claude Code '), ('model', 'model '),
                    ('effort', 'effort '), ('date', 'run ')):
        if meta.get(k):
            bits.append(f'{name}{str(meta[k]).replace(" (Claude Code)", "")}')
    status = ', '.join(f'{n} {k}' for k, n in sorted(o['status'].items())) or 'no metrics'
    lines = [
        ', '.join(bits) + '.',
        f'{plural(o["runs"], "run")} of {plural(len(sc["briefs"]), "brief")} ({o["expected"]} expected, '
        f'{o["missing"]} missing): {status}.',
        f'Agent cost {fmt(o["totals"]["cost_usd"], "usd")} and '
        f'{fmt(o["totals"]["tokens"], "tokens")} tokens in total; judge {fmt(o["totals"]["judge_cost_usd"], "usd")}.',
    ]
    if sc['measured_with']:
        lines.append('Measured with kaku ' + ', '.join(short(s) for s in sc['measured_with'])
                     + (' (MIXED: rerun checks.py --force)' if len(sc['measured_with']) > 1 else '')
                     + (f'; {sc["unmeasured_runs"]} runs say nothing' if sc['unmeasured_runs'] else '') + '.')
    return lines


def notes(sc: dict) -> list[str]:
    o, out = sc['overall'], []
    cov = o['coverage']
    if o['runs'] and not cov['auto']:
        out.append('No auto.json yet: run `checks.py --label %s`.' % sc['label'])
    elif cov['auto'] and not cov['stats']:
        out.append('auto.json has no `stats` (kaku stats missing or failed): the stats rows are n/a.')
    if o['runs'] and not cov['rubric']:
        out.append('No rubric yet: run `judge.py rubric --label %s`.' % sc['label'])
    if o['runs'] and not cov['honesty']:
        out.append('No honesty yet: run `judge.py honesty --label %s`.' % sc['label'])
    errors = [f'{r["brief"]}/{r["n"]}: {e}' for r in sc['runs'] for e in r['errors']]
    if errors:
        out.append(f'{len(errors)} failed judgments: ' + '; '.join(errors[:5]) + (' ...' if len(errors) > 5 else ''))
    failed = {b: s['failed_requirements'] for b, s in sc['briefs'].items() if s['failed_requirements']}
    if failed:
        out.append('Failed requirements (runs): ' + '; '.join(
            f'{b} ' + ', '.join(f'{k} ({n})' for k, n in f.items()) for b, f in failed.items()))
    return out


BRIEF_COLS = [('Gate', 'gate'), ('Reqs', 'requirements'), ('Lint E/W', None),
              ('Token colours', 'token_share'), ('Rubric', 'rubric'), ('Yes', 'questions_yes'),
              ('Honesty', 'honesty'), ('Tokens', 'tokens'), ('Cost', 'cost_usd'),
              ('Time', 'duration_s'), ('Tools', 'tool_calls'), ('Unfinished', 'unfinished')]


def brief_cell(s: dict, key) -> str:
    if key is None:
        e, w = s['quality']['lint_errors'], s['quality']['lint_warnings']
        return NA if e is None else f'{fmt(e, "num")}/{fmt(w, "num")}'
    m = BY_KEY[key]
    return fmt(s[m.group][key], m.fmt)


def markdown(sc: dict) -> str:
    o = sc['overall']
    lines = [f'# Scorecard: {sc["label"]}', '', *header_lines(sc), '',
             'Means per run; overall is over all runs, a brief over its own. '
             '"Runs" is how many runs have the numbers.', '', '## Overall', '']
    rows = []
    for g in GROUPS:
        rows.append([f'**{g.capitalize()}**', '', '', ''])
        for m in METRICS:
            if m.group == g:
                rows.append([m.label, fmt(o[g][m.key], m.fmt), coverage(o, m), m.better or ''])
    lines += table(['Metric', 'Value', 'Runs', 'Better'], rows, 'lrrl')
    lines += ['', '## Per brief', '']
    rows = [[b, str(s['runs']), *[brief_cell(s, k) for _, k in BRIEF_COLS]] for b, s in sc['briefs'].items()]
    lines += table(['Brief', 'Runs', *[c for c, _ in BRIEF_COLS]], rows)
    n = notes(sc)
    if n:
        lines += ['', '## Notes', '', *[f'- {x}' for x in n]]
    return '\n'.join(lines) + '\n'


# ------------------------------------------------------------------ comparing

def wins(pair_dir: Path) -> dict:
    """B's results against A from compare/A-vs-B/<brief>/<n>.json."""
    per: dict[str, dict] = {}
    if pair_dir.is_dir():
        for f in sorted(pair_dir.glob('*/*.json')):
            if not f.stem.isdigit():
                continue
            v = load(f)
            t = per.setdefault(f.parent.name, {'wins': 0, 'losses': 0, 'ties': 0, 'failed': 0})
            res = v.get('result') if isinstance(v, dict) else None
            key = {'b': 'wins', 'a': 'losses', 'tie': 'ties'}.get(res, 'failed')
            t[key] += 1

    def rate(t):
        n = t['wins'] + t['losses'] + t['ties']
        t['judged'] = n
        t['win_rate'] = round((t['wins'] + t['ties'] / 2) / n, 4) if n else None
        return t

    total = {'wins': 0, 'losses': 0, 'ties': 0, 'failed': 0}
    for t in per.values():
        for k in total:
            total[k] += t[k]
    return {'overall': rate(total), 'briefs': {b: rate(t) for b, t in per.items()}}


def wl(t: dict | None) -> list[str]:
    if not t:
        return [NA] * 5
    return [str(t['judged']), str(t['wins']), str(t['losses']), str(t['ties']), fmt(t['win_rate'], 'pct')]


COMPARE_BRIEF = ['gate', 'requirements', 'rubric', 'questions_yes', 'honesty', 'tokens', 'cost_usd', 'duration_s']


def compare_markdown(ca: dict, cb: dict, w: dict, agree: dict | None) -> str:
    a, b = ca['label'], cb['label']
    lines = [f'# Scorecard: {a} vs {b}', '',
             f'A = **{a}**: ' + ' '.join(header_lines(ca)[:2]), '',
             f'B = **{b}**: ' + ' '.join(header_lines(cb)[:2]), '']
    if a == b:
        lines += ['A and B are the same label: a calibration set (run n against run n+1); '
                  'expect a win rate near 50%.', '']
    mw_a, mw_b = ca['measured_with'], cb['measured_with']
    if mw_a != mw_b or len(mw_a) > 1 or ca['unmeasured_runs'] or cb['unmeasured_runs']:
        lines += [f'**Warning:** the two runs were not measured with one kaku '
                  f'(A: {", ".join(short(s) for s in mw_a) or "unknown"}, '
                  f'B: {", ".join(short(s) for s in mw_b) or "unknown"}); '
                  f'rerun `checks.py --label X --force` (eval.py compare does).', '']
    o = w['overall']
    lines += ['## B against A, pairwise judge', '']
    if o['judged'] or o['failed']:
        lines += [f'B wins {o["wins"]}, loses {o["losses"]} and ties {o["ties"]} of {o["judged"]} judged pairs'
                  + (f' ({o["failed"]} failed)' if o['failed'] else '')
                  + f': **B win rate {fmt(o["win_rate"], "pct")}** (a tie counts half).', '']
        rows = [[br, *wl(t)] for br, t in w['briefs'].items()] + [['**all**', *wl(o)]]
        lines += table(['Brief', 'Pairs', 'B wins', 'A wins', 'Ties', 'B win rate'], rows)
    else:
        lines.append(f'n/a: no verdicts yet (run `judge.py compare {a} {b}`).')
    lines += ['', '## Side by side', '',
              'Overall means per run; "B is" says whether B - A goes the better way.', '']
    rows = []
    for g in GROUPS:
        rows.append([f'**{g.capitalize()}**', '', '', '', '', ''])
        for m in METRICS:
            if m.group == g:
                va, vb = ca['overall'][g][m.key], cb['overall'][g][m.key]
                rows.append([m.label, fmt(va, m.fmt), fmt(vb, m.fmt), fmt_delta(va, vb, m.fmt),
                             m.better or '', verdict(va, vb, m.better)])
    for k, name, f in (('cost_usd', 'Agent cost (total)', 'usd'), ('tokens', 'Tokens (total)', 'tokens')):
        va, vb = ca['overall']['totals'][k], cb['overall']['totals'][k]
        rows.append([name, fmt(va, f), fmt(vb, f), fmt_delta(va, vb, f), 'lower', verdict(va, vb, 'lower')])
    lines += table(['Metric', 'A', 'B', 'B - A', 'Better', 'B is'], rows, 'lrrrll')
    lines += ['', '## Per brief', '', 'Each cell is A → B.', '']
    briefs = list(dict.fromkeys([*ca['briefs'], *cb['briefs']]))
    rows = []
    for br in briefs:
        sa, sb = ca['briefs'].get(br), cb['briefs'].get(br)
        row = [br, f'{sa["runs"] if sa else 0} → {sb["runs"] if sb else 0}']
        for key in COMPARE_BRIEF:
            m = BY_KEY[key]
            va = sa[m.group][key] if sa else None
            vb = sb[m.group][key] if sb else None
            v = verdict(va, vb, m.better)
            row.append(f'{fmt(va, m.fmt)} → {fmt(vb, m.fmt)}' + {'better': ' (+)', 'worse': ' (-)'}.get(v, ''))
        rows.append(row)
    lines += table(['Brief', 'Runs', 'Gate', 'Reqs', 'Rubric', 'Yes', 'Honesty', 'Tokens', 'Cost', 'Time'],
                   rows, 'l' * 10)
    lines += ['', '(+) B better, (-) B worse.', '']
    if agree is not None:
        lines += [agreement_markdown(agree, heading='##').rstrip()]
    else:
        lines += ['## Judge-human agreement', '', f'n/a: no ratings.json (rate pairs with `rate.py {a} {b}`).']
    return '\n'.join(lines) + '\n'


# ------------------------------------------------------------------ main

def write(path: Path, data: dict, md: str) -> None:
    path.mkdir(parents=True, exist_ok=True)
    for name, text in (('scorecard.json', json.dumps(data, indent=2, ensure_ascii=False) + '\n'),
                       ('scorecard.md', md)):
        tmp = path / (name + '.tmp')
        tmp.write_text(text, encoding='utf-8')
        tmp.replace(path / name)


def main(argv=None) -> None:
    ap = argparse.ArgumentParser(description=__doc__.split('\n\n')[0],
                                 formatter_class=argparse.RawDescriptionHelpFormatter,
                                 epilog=__doc__.split('\n\n', 1)[1])
    ap.add_argument('label', nargs='?', help='a run label (a folder in runs/)')
    ap.add_argument('--compare', nargs=2, metavar=('A', 'B'), help='two labels, side by side')
    ap.add_argument('--runs-dir', type=Path, default=RUNS)
    ap.add_argument('--compare-dir', type=Path, default=COMPARE)
    args = ap.parse_args(argv)
    if bool(args.label) == bool(args.compare):
        ap.error('give a LABEL or --compare A B')
    labels = args.compare or [args.label]
    for lbl in labels:
        if not (args.runs_dir / lbl).is_dir():
            sys.exit(f'scorecard.py: no run {args.runs_dir / lbl}')
    if args.label:
        sc = scorecard(args.label, args.runs_dir)
        write(args.runs_dir / args.label, sc, markdown(sc))
        print(f'wrote {args.runs_dir / args.label}/scorecard.md')
        return
    a, b = args.compare
    ca, cb = scorecard(a, args.runs_dir), scorecard(b, args.runs_dir)
    pair_dir = args.compare_dir / f'{a}-vs-{b}'
    w = wins(pair_dir)
    agree = agreement(pair_dir, a, b) if (pair_dir / 'ratings.json').exists() else None
    data = {'a': a, 'b': b,
            'generated': datetime.datetime.now(datetime.timezone.utc).isoformat(timespec='seconds'),
            'wins': w, 'agreement': agree,
            'measured_with': {'a': ca['measured_with'], 'b': cb['measured_with']},
            'scorecards': {'a': {k: v for k, v in ca.items() if k != 'runs'},
                           'b': {k: v for k, v in cb.items() if k != 'runs'}}}
    write(pair_dir, data, compare_markdown(ca, cb, w, agree))
    print(f'wrote {pair_dir}/scorecard.md')


if __name__ == '__main__':
    main()

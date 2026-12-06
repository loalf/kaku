#!/usr/bin/env python3
"""Automatic checks of finished runs: writes auto.json and the canonical renders.

    checks.py RUN_DIR [RUN_DIR...] [--jobs N] [--kaku PATH] [--force] [--no-renders]
              [--briefs-dir DIR]
    checks.py --label LABEL ...                 (every runs/LABEL/<brief>/<n>/)

For each run (runs/<label>/<brief>/<n>/), as README.md describes:

- the deliverable is work/<file>, with <file> from briefs/<brief>.json; when
  it is missing and work/ holds exactly one .kaku file, that one is checked
  instead (and a note says so);
- every run is measured with one kaku, so that runs of different commits
  compare (the kaku a run's agent used may predate `kaku stats`, or lint
  differently): --kaku PATH, else a clean release build of HEAD's commit,
  exported and built as run.py does (.cache/<sha>/bin/kaku, built first
  when missing; uncommitted changes never reach it), else `kaku` on PATH.
  auto.json's `measured_with` records it: {path, version, sha} (sha: the
  commit built, with `dirty` false; none for --kaku or PATH);
- runs that already have auto.json are skipped, unless --force;
- themes come from `kaku stats --format json`; lint runs once per theme
  (`--theme`), and once with none when the drawing has no themes (key
  "default");
- font_fallbacks counts the texts that fall back to the default font
  Source Sans Pro: each font family kaku reports on stderr as not available
  ("font 'X' is not installed and not on Google Fonts; using Source Sans
  Pro instead", "font 'X' is not available (...); using Source Sans Pro
  instead", or Source Sans Pro itself missing), plus each line lint reports
  as "no font is set, so this text uses the default Source Sans Pro";
- build_ok and figma_ok: `kaku build` and `kaku figma` into a temporary
  folder succeed;
- renders/<page>__<board>__<theme>.png: every top-level board of the pages
  that aren't component libraries, and every component library page as a
  whole with 48 px of its canvas round it (<page>__all__<theme>.png), for
  every theme. Each fits about 1600 px
  on its longest side (`-s` from 1 to 8, `--preview=1600` to fit). A board
  more than twice as tall as it is wide, whose whole render is scaled below
  1 (longer than 1600 px, so its text is drawn smaller than real size), is
  also written in slices at scale 1 or more, about 1400 px tall and
  overlapping a little: <page>__<board>__<theme>__part<k>.png;
- requirements: every type README.md lists, from `kaku --list`,
  `kaku describe`, `kaku stats` (and, for text, the texts `kaku figma`
  wrote; a text split over several, such as "CRUX" + "LAB", passes
  when it is in a board's texts joined in reading order, or in a stack of
  texts, such as a node's name over its role line). Names and text
  match case-insensitively (and a name matches
  any `/` part of a component's: `Button` finds `Button/Primary`);
  colours on their hex (#RGB or #RRGGBB, alpha ignored), also as palette
  and token values. A text found only in the source (a comment, say)
  doesn't pass. Without the brief's checklist the gate fails.

A drawing that can't be read or doesn't compile gives parses=false and
gate=false; a check that fails in an unexpected way is written down as a
note, never a crash. auto.json has the keys README.md gives, and
`measured_with` and `notes`.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import math
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import traceback
import unicodedata
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import run as runner  # noqa: E402  (run.py: the export and build of a commit)

EVALS = Path(__file__).resolve().parent.parent
REPO = EVALS.parent.parent
RUNS = EVALS / 'runs'
BRIEFS = EVALS / 'briefs'

TIMEOUT = 600
FIT = 1600          # longest side of a render, in pixels
PAGE_MARGIN = 48    # canvas round a component page's render
SLICE = 1400        # height of a slice of a tall board, in pixels
OVERLAP = 120       # pixels a slice shares with the one before it
MAX_SCALE = 8.0     # so a 16 px icon doesn't become a 1600 px one

FALLBACK_RES = [
    re.compile(r"font '(?P<family>[^']+)' is not installed and not on Google Fonts; using Source Sans Pro"),
    re.compile(r"font '(?P<family>[^']+)' is not available \(.*\); using Source Sans Pro"),
    re.compile(r"could not get Penpot's default font (?P<family>Source Sans Pro)"),
]
DEFAULT_FONT_FINDING = 'uses the default Source Sans Pro'
HEX_RE = re.compile(r'#[0-9A-Fa-f]{3,8}\b')


# ------------------------------------------------------------------ helpers

def run(cmd: list[str], timeout: int = TIMEOUT) -> subprocess.CompletedProcess:
    """Run a command; a timeout or a missing program comes back as a failed run."""
    try:
        return subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired as e:
        return subprocess.CompletedProcess(cmd, 124, e.stdout or '', f'timed out after {timeout}s')
    except OSError as e:
        return subprocess.CompletedProcess(cmd, 127, '', str(e))


def fold(s: str) -> str:
    """Text as compared: NFC, case-folded, whitespace collapsed."""
    s = unicodedata.normalize('NFC', s).replace('**', '')
    return re.sub(r'\s+', ' ', s).strip().casefold()


def hex6(value: str) -> str | None:
    """`#abc`, `#AABBCC` or `#AABBCCDD` -> `#AABBCC`; None when it isn't hex."""
    m = re.fullmatch(r'#?([0-9A-Fa-f]{3,8})', value.strip())
    if not m:
        return None
    h = m.group(1)
    if len(h) in (3, 4):
        h = ''.join(c * 2 for c in h)
    if len(h) not in (6, 8):
        return None
    return '#' + h[:6].upper()


def slug(name: str) -> str:
    """A name as part of a file name."""
    s = re.sub(r'[^\w.-]+', '-', unicodedata.normalize('NFC', name)).strip('-.')
    return s or 'unnamed'


def png_size(path: Path) -> tuple[int, int] | None:
    try:
        with open(path, 'rb') as f:
            head = f.read(24)
    except OSError:
        return None
    if len(head) < 24 or head[:8] != b'\x89PNG\r\n\x1a\n':
        return None
    return struct.unpack('>II', head[16:24])


def fmt(n: float) -> str:
    return f'{n:g}'


def name_matches(want: str, name: str) -> bool:
    """A name, or one of its `/` parts (`Button` matches `Button/Primary`)."""
    w = fold(want)
    return fold(name) == w or any(fold(p) == w for p in re.split(r'\s*/\s*', name))


# --------------------------------------------------------------- kaku output

def parse_list(out: str) -> list[dict]:
    """`kaku --list`: pages with their ids, and the shapes at their top level."""
    pages: list[dict] = []
    for line in out.splitlines():
        m = re.match(r'^page\s+(\S+)\s+(.*)$', line)
        if m:
            pages.append({'id': m.group(1), 'name': m.group(2), 'items': []})
            continue
        m = re.match(r'^\s+(\S+)\s+(\S+)\s+(.*?)\s+\((\d+)x(\d+)\)$', line)
        if m and pages:
            pages[-1]['items'].append({'kind': m.group(1), 'id': m.group(2), 'name': m.group(3),
                                       'w': float(m.group(4)), 'h': float(m.group(5))})
    return pages


DESCRIBE_RE = re.compile(
    r'^(?P<indent>\s*)(?P<name>.+?) (?P<kind>board|component|copy|text|rect|ellipse|path|group|image|bool)'
    r'(?: (?P<x>-?[\d.]+),(?P<y>-?[\d.]+))? (?P<w>[\d.]+)x(?P<h>[\d.]+)(?: at (?P<ax>-?[\d.]+),(?P<ay>-?[\d.]+))?(?=\s|$)')


def parse_describe(out: str) -> dict:
    """From `kaku describe`: boards (any depth) with sizes, texts, colours."""
    boards, texts, colours = [], [], set()
    for line in out.splitlines():
        if line.startswith('#') or line.startswith('page '):
            continue
        m = DESCRIBE_RE.match(line)
        if m and m.group('kind') in ('board', 'component'):
            boards.append({'name': m.group('name'), 'w': float(m.group('w')), 'h': float(m.group('h')),
                           'depth': len(m.group('indent')) // 2})
        if m and m.group('kind') == 'text':
            t = re.search(r'  "((?:[^"\\]|\\.)*)"', line)
            if t:
                texts.append(t.group(1).rstrip('…'))
        for h in HEX_RE.findall(line):
            if (v := hex6(h)):
                colours.add(v)
    return {'boards': boards, 'texts': texts, 'colours': colours}


def figma_texts(path: Path) -> list[str]:
    try:
        data = json.loads(path.read_text())
    except (OSError, ValueError):
        return []
    out: list[str] = []
    stack = [data]
    while stack:
        n = stack.pop()
        if isinstance(n, dict):
            for k, v in n.items():
                if k == 'characters' and isinstance(v, str):
                    out.append(v)
                elif isinstance(v, (dict, list)):
                    stack.append(v)
        elif isinstance(n, list):
            stack.extend(n)
    return out


def figma_boards(path: Path) -> list[tuple[str, str, str]]:
    """Each top-level board's visible texts joined two ways: (board name,
    how, text). Boxes are placed in the board with each node's
    relativeTransform (a group has none: its children are placed in its
    parent's coordinates, as in Figma). In reading order, texts go top to
    bottom in lines (a text whose middle falls within the first text of the
    line is on it), and left to right along each line. In stacks, a text
    joins the one right above it when they share most of their width and
    the gap between them is under the upper one's height: a diagram node's
    name over its role line, which reading order splits when other nodes
    share its line."""
    try:
        data = json.loads(path.read_text())
    except (OSError, ValueError):
        return []

    def mul(a, b):  # 2x3 affine matrices
        return [[a[0][0] * b[0][0] + a[0][1] * b[1][0], a[0][0] * b[0][1] + a[0][1] * b[1][1],
                 a[0][0] * b[0][2] + a[0][1] * b[1][2] + a[0][2]],
                [a[1][0] * b[0][0] + a[1][1] * b[1][0], a[1][0] * b[0][1] + a[1][1] * b[1][1],
                 a[1][0] * b[0][2] + a[1][1] * b[1][2] + a[1][2]]]

    def collect(node, m, out):
        if not isinstance(node, dict) or node.get('visible') is False:
            return
        t = node.get('relativeTransform')
        if isinstance(t, list) and len(t) == 2:
            m = mul(m, t)
        if node.get('type') == 'TEXT' and isinstance(node.get('characters'), str):
            w, h = float(node.get('width') or 0), float(node.get('height') or 0)
            xs = [m[0][0] * x + m[0][1] * y + m[0][2] for x, y in ((0, 0), (w, 0), (0, h), (w, h))]
            ys = [m[1][0] * x + m[1][1] * y + m[1][2] for x, y in ((0, 0), (w, 0), (0, h), (w, h))]
            out.append((min(xs), min(ys), max(ys), node['characters'], max(xs)))
        for c in node.get('children') or []:
            collect(c, m, out)

    boards = []
    for page in data.get('pages') or []:
        for top in page.get('children') or []:
            if not isinstance(top, dict) or top.get('type') == 'TEXT':
                continue
            texts: list[tuple[float, float, float, str, float]] = []
            ident = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
            for c in top.get('children') or []:
                collect(c, ident, texts)
            if len(texts) < 2:
                continue  # one text is already matched on its own
            name = top.get('name') or '?'
            texts.sort(key=lambda t: (t[1], t[0]))
            lines: list[list] = []
            for x, y0, y1, s, _ in texts:
                if lines and lines[-1][0] <= (y0 + y1) / 2 <= lines[-1][1]:
                    lines[-1][2].append((x, s))
                else:
                    lines.append([y0, y1, [(x, s)]])
            joined = ' '.join(s for _, _, line in lines for _, s in sorted(line, key=lambda t: t[0]))
            boards.append((name, 'reading order', joined))
            # Stacks: chains of texts, each below the last.
            below: dict[int, int] = {}
            for i, (ax0, ay0, ay1, _, ax1) in enumerate(texts):
                for j in range(i + 1, len(texts)):
                    bx0, by0, by1, _, bx1 = texts[j]
                    shared = min(ax1, bx1) - max(ax0, bx0)
                    narrower = min(ax1 - ax0, bx1 - bx0)
                    if narrower > 0 and shared >= narrower / 2 and 0 <= by0 - ay1 < ay1 - ay0:
                        if j not in below.values():
                            below[i] = j
                        break
            for i in range(len(texts)):
                if i in below and i not in below.values():
                    chain, k = [texts[i][3]], i
                    while k in below:
                        k = below[k]
                        chain.append(texts[k][3])
                    boards.append((name, 'stacked texts', ' '.join(chain)))
    return boards


def source_strings(src: str) -> list[str]:
    """Quoted strings in a .kaku source, as a last resort for texts."""
    return [s.replace('\\n', ' ').replace('\\"', '"') for s in re.findall(r'"((?:[^"\\]|\\.)*)"', src)]


def source_themes(src: str) -> list[str]:
    """Theme names from `theme` lines, when kaku stats isn't there to say."""
    names = []
    for m in re.finditer(r'^theme\s+("([^"]+)"|(\S+))', src, re.M):
        n = m.group(2) or m.group(3)
        if n not in names:
            names.append(n)
    return names


# ------------------------------------------------------------------ the run

class Kaku:
    """The measuring kaku: one build for every run, so runs of different
    commits are measured alike."""

    def __init__(self, path: str, sha: str | None = None, dirty: bool = False):
        self.bin = path
        p = run([path, '--version'], timeout=60)
        self.info = {'path': path, 'version': p.stdout.strip() if p.returncode == 0 else None,
                     'sha': sha}
        if sha:
            self.info['dirty'] = dirty

    def __call__(self, *args: str) -> subprocess.CompletedProcess:
        return run([self.bin, *args])


def measuring_kaku(override: str | None) -> Kaku:
    """--kaku; else a clean release build of HEAD's commit, exported and
    built as run.py does it (.cache/<sha>/bin/kaku; built now if missing),
    so uncommitted changes in the working tree never reach a measurement;
    else (no git or cargo) `kaku` on PATH."""
    if override:
        return Kaku(str(Path(override).resolve()) if Path(override).exists() else override)
    p = subprocess.run(['git', '-C', str(REPO), 'rev-parse', '--verify', 'HEAD^{commit}'],
                       capture_output=True, text=True)
    sha = p.stdout.strip() if p.returncode == 0 else None
    if sha and (shutil.which('cargo') or (runner.CACHE / sha / 'bin' / 'kaku').is_file()):
        kaku_bin, _, _ = runner.prepare(sha)
        return Kaku(str(kaku_bin), sha, dirty=False)
    found = shutil.which('kaku')
    if not found:
        sys.exit('no kaku to measure with: give --kaku PATH, or install git and cargo')
    return Kaku(found)


def find_file(run_dir: Path, brief_dir: Path, notes: list[str]) -> tuple[str, Path | None]:
    brief = run_dir.parent.name
    name = None
    try:
        name = json.loads((brief_dir / f'{brief}.json').read_text()).get('file')
    except (OSError, ValueError) as e:
        notes.append(f'no checklist for brief {brief} ({e})')
    work = run_dir / 'work'
    if name and (work / name).is_file():
        return name, work / name
    found = sorted(work.glob('*.kaku')) if work.is_dir() else []
    if len(found) == 1:
        notes.append(f'{name or "the deliverable"} is missing; checked {found[0].name}, '
                     'the only .kaku file in work/')
        return name or found[0].name, found[0]
    if name:
        notes.append(f'work/{name} is missing' +
                     (f' (work/ has {len(found)} .kaku files)' if found else ''))
    return name or '', None


def requirements(reqs: list[dict], ctx: dict) -> list[dict]:
    out = []
    for r in reqs:
        rid = r.get('id', r.get('type', '?'))
        try:
            ok, detail = check_requirement(r, ctx)
        except Exception as e:  # a malformed requirement, not a crash
            ok, detail = False, f'cannot check: {e!r}'
        out.append({'id': rid, 'pass': bool(ok), 'detail': detail})
    return out


def find_component(stats: dict, want: str) -> list[dict]:
    comps = stats.get('components', {}).get('list', [])
    exact = [c for c in comps if fold(c['name']) == fold(want)]
    return exact or [c for c in comps if name_matches(want, c['name'])]


def check_requirement(r: dict, ctx: dict) -> tuple[bool, str]:
    if not ctx['parses']:
        return False, 'the drawing does not compile' if ctx['exists'] else 'no drawing'
    stats = ctx['stats'] or {}
    t = r.get('type')
    if t == 'board-size':
        w, h = r.get('w'), r.get('h')
        boards = ctx['boards']
        hits = [b for b in boards
                if (w is None or abs(b['w'] - w) <= 0.5) and (h is None or abs(b['h'] - h) <= 0.5)]
        want = f'{fmt(w) if w is not None else "*"}x{fmt(h) if h is not None else "*"}'
        if hits:
            return True, f"{hits[0]['name']} is {fmt(hits[0]['w'])}x{fmt(hits[0]['h'])}"
        top = [b for b in boards if b.get('top')]
        sizes = ', '.join(f"{b['name']} {fmt(b['w'])}x{fmt(b['h'])}" for b in top[:6])
        return False, f'no board is {want}; top-level boards: {sizes or "none"}'
    if t == 'themes':
        have = stats.get('tokens', {}).get('themes', []) or ctx['themes']
        missing = [n for n in r.get('names', []) if not any(name_matches(n, h) for h in have)]
        if missing:
            return False, f"missing {', '.join(missing)}; themes: {', '.join(have) or 'none'}"
        return True, ', '.join(have)
    if t == 'board':
        want = r.get('name', '')
        top = [b for b in ctx['boards'] if b.get('top') and fold(b['name']) == fold(want)]
        if top:
            return True, f"top-level {top[0]['kind']} {top[0]['name']} on page {top[0]['page']}"
        nested = [b for b in ctx['boards'] if fold(b['name']) == fold(want)]
        if nested:
            return True, f"nested board {nested[0]['name']}"
        names = ', '.join(b['name'] for b in ctx['boards'] if b.get('top'))
        return False, f'no board named {want}; top-level boards: {names or "none"}'
    if t == 'text-contains':
        want = fold(r.get('text', ''))
        for where, texts in (('a text', ctx['texts']), ('describe', ctx['describe_texts'])):
            hits = [x for x in texts if want in fold(x)]
            # Shown: the text itself, else one with it as a whole word,
            # else any ("Open" before "reopens"). The pass is the same.
            word = re.compile(r'(?<!\w)' + re.escape(want) + r'(?!\w)')
            hit = next((x for x in hits if fold(x) == want), None) \
                or next((x for x in hits if word.search(fold(x))), None) \
                or (hits[0] if hits else None)
            if hit is not None:
                shown = re.sub(r'\s+', ' ', hit)
                shown = shown if len(shown) <= 60 else shown[:57] + '...'
                return True, f'in {where}: "{shown}"'
        # Split over several texts ("CRUX" + "LAB", a headline in two, a
        # node's name over its role): a board's texts joined in reading
        # order, or a stack of them.
        for board, how, joined in ctx['board_texts']:
            f = fold(joined)
            i = f.find(want)
            if i >= 0:
                a, b = max(0, i - 20), min(len(f), i + len(want) + 20)
                shown = ('...' if a else '') + f[a:b] + ('...' if b < len(f) else '')
                return True, f'in board {board}\'s {how}: "{shown}"'
        hits = [x for x in ctx['source_strings'] if want in fold(x)]
        if hits:
            shown = re.sub(r'\s+', ' ', hits[0])
            shown = shown if len(shown) <= 60 else shown[:57] + '...'
            return False, f'in the source only: "{shown}"'
        return False, f'no text contains "{r.get("text", "")}"'
    if t == 'component':
        want = r.get('name', '')
        hits = find_component(stats, want)
        if hits:
            return True, ', '.join(f"{c['name']} ({c['uses']} use{'' if c['uses'] == 1 else 's'})"
                                   for c in hits[:6])
        names = ', '.join(c['name'] for c in stats.get('components', {}).get('list', []))
        return False, f'no component {want}; components: {names or "none"}'
    if t == 'uses-colour':
        want = hex6(str(r.get('value', '')))
        if not want:
            return False, f"not a hex colour: {r.get('value')}"
        where = []
        for theme, colours in ctx['describe_colours'].items():
            if want in colours:
                where.append(f'shapes ({theme})')
        palette = {n for n, v in stats.get('palette', {}).items() if hex6(v.split('@')[0]) == want}
        if palette:
            where.append('palette ' + ', '.join(sorted(palette)))
        if any(hex6(v) == want for v in stats.get('tokens', {}).get('colour_values', [])):
            where.append('a token value')
        if any(hex6(v) == want for v in stats.get('colours', {}).get('literals', [])):
            where.append('written out')
        if where:
            return True, f'{want}: ' + '; '.join(where)
        return False, f'{want} is used nowhere'
    if t == 'variant':
        comp, prop = r.get('component', ''), r.get('property', '')
        hits = find_component(stats, comp)
        if not hits:
            return False, f'no component {comp}'
        best = None
        for c in hits:
            for p in c.get('properties', []):
                if fold(p['name']) == fold(prop):
                    have = {fold(v) for v in p['values']}
                    missing = [v for v in r.get('values', []) if fold(v) not in have]
                    if not missing:
                        return True, f"{c['name']} {p['name']}: {', '.join(p['values'])}"
                    best = f"{c['name']} {p['name']} has {', '.join(p['values'])}; missing {', '.join(missing)}"
        if best:
            return False, best
        props = '; '.join(f"{c['name']}: {', '.join(p['name'] for p in c.get('properties', [])) or 'no variants'}"
                          for c in hits)
        return False, f'no property {prop} ({props})'
    return False, f'unknown requirement type {t!r}'


def render_all(kaku: Kaku, file: Path, run_dir: Path, pages: list[dict], themes: list[str],
               notes: list[str]) -> int:
    """The canonical renders; returns how many were written."""
    out_dir = run_dir / 'renders'
    out_dir.mkdir(exist_ok=True)
    for old in out_dir.glob('*.png'):
        old.unlink()
    shorts = [t.rsplit('/', 1)[-1] for t in themes]
    theme_tags = [(t, slug(s if shorts.count(s) == 1 else t)) for t, s in zip(themes, shorts)] \
        or [(None, 'default')]
    used: set[str] = set()

    def unique(stem: str) -> str:
        s, k = stem, 2
        while s in used:
            s, k = f'{stem}-{k}', k + 1
        used.add(s)
        return s

    # (stem, page id, board id or None, board or None, size or None, crop or None)
    jobs = []
    for p in pages:
        if p['library']:
            # The page: its boards' boxes together, with PAGE_MARGIN of canvas
            # round them, as in Penpot, so a set at the edge isn't read as
            # touching a frame.
            boxes = [b for b in p['boards'] if 'x' in b]
            size = crop = None
            if boxes and len(boxes) == len(p['boards']):
                x0 = min(b['x'] for b in boxes) - PAGE_MARGIN
                y0 = min(b['y'] for b in boxes) - PAGE_MARGIN
                size = (max(b['x'] + b['w'] for b in boxes) + PAGE_MARGIN - x0,
                        max(b['y'] + b['h'] for b in boxes) + PAGE_MARGIN - y0)
                crop = f'{x0:.2f},{y0:.2f},{size[0]:.2f}x{size[1]:.2f}'
            jobs.append((f"{slug(p['name'])}__all", p['id'], None, None, size, crop))
        else:
            for b in p['boards']:
                jobs.append((f"{slug(p['name'])}__{slug(b['name'])}", p['id'], b['id'], b,
                             (b['w'], b['h']), None))
    written = 0
    for stem, page_id, node, board, size, crop in jobs:
        for theme, tag in theme_tags:
            name = unique(f'{stem}__{tag}')
            target = out_dir / f'{name}.png'
            base = [str(file), '-p', page_id] + (['-n', node] if node else []) + \
                   (['--theme', theme] if theme else []) + \
                   (['--crop', crop] if crop else [])
            if not size or min(size) <= 0:
                # Its size is known once it is drawn.
                first = kaku(*base, '-e', str(target))
                size = png_size(target) if first.returncode == 0 else None
            scale = max(1.0, min(MAX_SCALE, FIT / max(size))) if size and max(size) > 0 else 1.0
            p = kaku(*base, '-s', f'{scale:.4g}', f'--preview={FIT}', '-e', str(target))
            if p.returncode != 0:
                notes.append(f'render {name}.png failed: {p.stderr.strip()[-300:]}')
                continue
            written += 1
            # Sliced only when the whole render had to shrink the board
            # below its real size (--preview fits it in FIT px): a phone
            # screen just over 2:1 is already sharp whole.
            shrunk = bool(size) and min(scale, FIT / max(size)) < 1
            if shrunk and board and 'x' in board and board['h'] > 2 * board['w'] > 0:
                written += render_slices(kaku, base, board, out_dir, name, notes)
    return written


def render_slices(kaku: Kaku, base: list[str], box: dict, out_dir: Path, name: str,
                  notes: list[str]) -> int:
    """A tall board in slices about SLICE px tall, at scale 1 or more."""
    scale = max(1.0, min(2.0, FIT / box['w']))
    overlap = OVERLAP / scale
    # As few slices as fit, all of the same height (at most SLICE px).
    n = max(1, math.ceil((box['h'] - overlap) / (SLICE / scale - overlap)))
    height = (box['h'] + (n - 1) * overlap) / n
    written = 0
    for k in range(n):
        y = box['y'] + k * (height - overlap)
        crop = f"{box['x']:.2f},{y:.2f},{box['w']:.2f}x{height:.2f}"
        target = out_dir / f'{name}__part{k + 1:0{len(str(n))}d}.png'
        p = kaku(*base, '-s', f'{scale:.4g}', '--crop', crop, '-e', str(target))
        if p.returncode != 0:
            notes.append(f'render {target.name} failed: {p.stderr.strip()[-300:]}')
        else:
            written += 1
    return written


def check_run(run_dir: Path, args, kaku: Kaku) -> dict:
    notes: list[str] = []
    auto = {'file': '', 'exists': False, 'parses': False, 'themes': [], 'lint': {},
            'font_fallbacks': 0, 'build_ok': False, 'figma_ok': False, 'stats': None,
            'requirements': [], 'gate': False, 'measured_with': kaku.info, 'notes': notes}
    try:
        _check(run_dir, args, kaku, auto, notes)
    except Exception:  # never stop the other runs
        notes.append('internal error: ' + traceback.format_exc(limit=3).strip()[-600:])
        auto['gate'] = False
    (run_dir / 'auto.json').write_text(json.dumps(auto, indent=2, ensure_ascii=False) + '\n')
    return auto


def _check(run_dir: Path, args, kaku: Kaku, auto: dict, notes: list[str]) -> None:
    brief = run_dir.parent.name
    reqs: list[dict] = []
    checklist = True
    try:
        reqs = json.loads((args.briefs_dir / f'{brief}.json').read_text()).get('requirements', [])
    except (OSError, ValueError):
        checklist = False  # find_file notes it; the gate can't pass without one
    name, file = find_file(run_dir, args.briefs_dir, notes)
    auto['file'] = file.name if file else name
    ctx = {'exists': file is not None, 'parses': False, 'stats': None, 'themes': [], 'boards': [],
           'texts': [], 'describe_texts': [], 'board_texts': [], 'source_strings': [],
           'describe_colours': {}}
    if file is None:
        auto['requirements'] = requirements(reqs, ctx)
        return
    auto['exists'] = True
    try:
        src = file.read_text(encoding='utf-8')
    except (OSError, UnicodeDecodeError) as e:
        notes.append(f'cannot read {file.name}: {e}')
        auto['requirements'] = requirements(reqs, ctx)
        return
    ctx['source_strings'] = source_strings(src)

    # Stats, and the themes.
    stats = None
    p = kaku('stats', str(file), '--format', 'json')
    if p.returncode == 0:
        try:
            stats = json.loads(p.stdout)
        except ValueError:
            notes.append('kaku stats printed no JSON')
    else:
        err = p.stderr.strip()
        if err:
            notes.append(f'kaku stats failed: {err[-300:]}')
    themes = stats['tokens']['themes'] if stats else source_themes(src)
    auto['stats'], auto['themes'] = stats, themes
    ctx['stats'], ctx['themes'] = stats, themes

    # Lint, per theme, with the font warnings it prints.
    families: set[str] = set()
    default_font_lines: set[int] = set()
    compiled = True
    for theme in themes or [None]:
        p = kaku('lint', str(file), '--format', 'json', *(['--theme', theme] if theme else []))
        key = theme or 'default'
        try:
            report = json.loads(p.stdout)
        except ValueError:
            notes.append(f'lint ({key}) printed no JSON: {p.stderr.strip()[-300:]}')
            compiled = False
            auto['lint'][key] = {'errors': 1, 'warnings': 0, 'hints': 0}
            continue
        auto['lint'][key] = {k: report.get(k, 0) for k in ('errors', 'warnings', 'hints')}
        compiled = compiled and bool(report.get('compiled'))
        for f in report.get('findings', []):
            if DEFAULT_FONT_FINDING in (f.get('message') or ''):
                default_font_lines.add(f.get('line') or 0)
        for line in p.stderr.splitlines():
            for r in FALLBACK_RES:
                m = r.search(line)
                if m:
                    families.add(m.group('family'))
    auto['parses'] = ctx['parses'] = compiled
    if not compiled:
        auto['requirements'] = requirements(reqs, ctx)
        return
    auto['font_fallbacks'] = len(families) + len(default_font_lines)
    for fam in sorted(families):
        notes.append(f"font '{fam}' is not available: its texts fall back to Source Sans Pro")
    if default_font_lines:
        notes.append('texts with no font, on the default Source Sans Pro, on line(s) '
                     + ', '.join(str(n) for n in sorted(default_font_lines)))

    with tempfile.TemporaryDirectory(prefix='kaku-checks-') as tmp:
        tmp = Path(tmp)
        p = kaku('build', str(file), '-o', str(tmp / 'out.penpot'))
        auto['build_ok'] = p.returncode == 0 and (tmp / 'out.penpot').is_file()
        if not auto['build_ok']:
            notes.append(f'build failed: {p.stderr.strip()[-300:]}')
        p = kaku('figma', str(file), '-o', str(tmp / 'out.figma.json'))
        auto['figma_ok'] = p.returncode == 0 and (tmp / 'out.figma.json').is_file()
        if auto['figma_ok']:
            ctx['texts'] = figma_texts(tmp / 'out.figma.json')
            ctx['board_texts'] = figma_boards(tmp / 'out.figma.json')
        else:
            notes.append(f'figma failed: {p.stderr.strip()[-300:]}')

    # Pages and boards: ids from --list, kinds and boxes from stats.
    p = kaku(str(file), '--list')
    listed = parse_list(p.stdout) if p.returncode == 0 else []
    if p.returncode != 0:
        notes.append(f'--list failed: {p.stderr.strip()[-300:]}')
    spages = (stats or {}).get('pages', [])
    pages = []
    for i, lp in enumerate(listed):
        sp = spages[i] if i < len(spages) and spages[i]['name'] == lp['name'] else None
        sboards = list((sp or {}).get('boards', []))
        boards = []
        for item in lp['items']:
            if item['kind'] != 'board':
                continue
            sb = next((b for b in sboards if b['name'] == item['name']), None)
            if sb:
                sboards.remove(sb)
            b = dict(sb) if sb else {'name': item['name'], 'kind': 'board', 'w': item['w'], 'h': item['h']}
            b['id'] = item['id']
            boards.append(b)
            ctx['boards'].append({**b, 'top': True, 'page': lp['name']})
        pages.append({'id': lp['id'], 'name': lp['name'], 'boards': boards,
                      'library': bool(sp and sp.get('library'))})

    # Describe, per theme: nested boards, texts and colours.
    for theme in themes or [None]:
        key = theme or 'default'
        p = kaku('describe', str(file), '--no-legend', *(['--theme', theme] if theme else []))
        if p.returncode != 0:
            notes.append(f'describe ({key}) failed: {p.stderr.strip()[-300:]}')
            continue
        d = parse_describe(p.stdout)
        ctx['describe_colours'][key] = d['colours']
        if theme == (themes[0] if themes else None):
            ctx['describe_texts'] = d['texts']
            ctx['boards'].extend({**b, 'top': False, 'kind': 'board'} for b in d['boards'] if b['depth'] > 0)

    auto['requirements'] = requirements(reqs, ctx)
    if not args.no_renders:
        render_all(kaku, file, run_dir, pages, themes, notes)

    lint_clean = all(v.get('errors', 1) == 0 and v.get('warnings', 1) == 0 for v in auto['lint'].values())
    auto['gate'] = bool(checklist and auto['exists'] and auto['parses'] and lint_clean and auto['font_fallbacks'] == 0
                        and auto['build_ok'] and auto['figma_ok']
                        and all(r['pass'] for r in auto['requirements']))


# --------------------------------------------------------------------- main

def run_dirs(args) -> list[Path]:
    if args.label:
        base = RUNS / args.label
        if not base.is_dir():
            sys.exit(f'no runs at {base}')
        return sorted(d for d in base.glob('*/*') if d.is_dir() and not d.name.startswith(('.', '_')))
    return [Path(d).resolve() for d in args.runs]


def summary(run_dir: Path, auto: dict) -> str:
    where = '/'.join(run_dir.parts[-3:])
    lint = auto.get('lint', {})
    e = sum(v.get('errors', 0) for v in lint.values())
    w = sum(v.get('warnings', 0) for v in lint.values())
    reqs = auto.get('requirements', [])
    ok = sum(1 for r in reqs if r['pass'])
    state = 'PASS' if auto.get('gate') else 'FAIL'
    extra = (' (no drawing)' if not auto.get('exists')
             else ' (does not compile)' if not auto.get('parses') else '')
    return (f'{where}: gate {state}{extra}  lint {e}E {w}W  fonts {auto.get("font_fallbacks", 0)}  '
            f'build {"ok" if auto.get("build_ok") else "no"}  figma {"ok" if auto.get("figma_ok") else "no"}  '
            f'requirements {ok}/{len(reqs)}')


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    ap.add_argument('runs', nargs='*', help='run folders (runs/<label>/<brief>/<n>)')
    ap.add_argument('--label', help='check every run under runs/LABEL')
    ap.add_argument('--jobs', type=int, default=os.cpu_count() and min(4, os.cpu_count()) or 2)
    ap.add_argument('--kaku', help="the kaku to measure with (default: a clean release build of HEAD)")
    ap.add_argument('--force', action='store_true', help='check runs that already have auto.json again')
    ap.add_argument('--briefs-dir', type=Path, default=BRIEFS)
    ap.add_argument('--no-renders', action='store_true', help='skip the renders (faster)')
    args = ap.parse_args()
    if bool(args.label) == bool(args.runs):
        ap.error('give run folders or --label, not both')
    dirs = run_dirs(args)
    if not args.force:
        done = [d for d in dirs if (d / 'auto.json').is_file()]
        if done:
            print(f'skipping {len(done)} run(s) that have auto.json (--force checks them again)')
        dirs = [d for d in dirs if d not in done]
    if not dirs:
        # Everything is checked already: not a failure (eval.py carries on).
        print('no runs to check')
        return
    kaku = measuring_kaku(args.kaku)
    print(f"measuring with {kaku.info['path']} ({kaku.info['version']}"
          + (f", {kaku.info['sha'][:7]}{' + changes' if kaku.info.get('dirty') else ''}" if kaku.info['sha'] else '')
          + ')', flush=True)
    failed = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, args.jobs)) as pool:
        futures = {pool.submit(check_run, d, args, kaku): d for d in dirs}
        for fut in concurrent.futures.as_completed(futures):
            d = futures[fut]
            auto = fut.result()
            failed += not auto.get('gate')
            print(summary(d, auto), flush=True)
            for n in auto.get('notes', []):
                print(f'    note: {n}', flush=True)
    print(f'{len(dirs) - failed} of {len(dirs)} runs pass the gate')


if __name__ == '__main__':
    main()

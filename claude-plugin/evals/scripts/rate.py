#!/usr/bin/env python3
"""Rate pairs of designs yourself, blind, in the browser.

    rate.py A B [--port 8765] [--limit N] [--no-open]
                [--runs-dir DIR] [--compare-dir DIR] [--briefs-dir DIR]

A and B are run labels (folders in runs/). The pairs are every brief and n
present in both runs/A and runs/B. When A == B (a calibration set), run n is
paired with the next run of the same brief in sorted order, wrapping around
(1-2, 2-3, 3-1), the same rule as judge.py. Like judge.py, it skips briefs
with no briefs/<brief>.md.

The page shows the brief and the two designs' renders side by side, left and
right randomised per pair, with no labels. Keys: 1 or Left picks left, 2 or
Right picks right, t tie, s skip (to the end of this session's queue; not
saved), u undo, n note, Esc closes the zoom or leaves the note.

Every pick is written at once to compare/A-vs-B/ratings.json, a JSON list of
    {"brief", "n", "a_run", "b_run", "winner": "a|b|tie", "note",
     "shown_left": "a|b", "time"}
where a_run and b_run are the run folders relative to runs/
("43428ef/ios-habits/1"). Restarting skips the pairs already rated.

The server listens on 127.0.0.1 only and serves nothing but the page, its
JSON API and the renders of the pairs, by opaque URLs, from inside the evals
folder.

Endpoints:
    GET  /                 the rating page
    GET  /api/pairs        {"a", "b", "total", "rated", "queue": [pair, ...]}
    POST /api/rate         {"id", "pick": "left|right|tie", "note"} -> {"ok", "rated", "rating"}
    POST /api/undo         {"id"?} removes that pair's rating, or the last one -> {"ok", "rated", "pair"}
    GET  /img/<id>/<L|R>/<k>.png   one render of one side of a pair
"""

import argparse
import hashlib
import json
import os
import random
import sys
import threading
import webbrowser
from datetime import datetime, timezone
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

EVALS = Path(__file__).resolve().parent.parent
RUNS = EVALS / "runs"
COMPARE = EVALS / "compare"
BRIEFS = EVALS / "briefs"


# --- pairs -----------------------------------------------------------------

def run_numbers(brief_dir):
    """The run numbers n present in runs/<label>/<brief>/, sorted."""
    if not brief_dir.is_dir():
        return []
    return sorted(int(p.name) for p in brief_dir.iterdir()
                  if p.is_dir() and p.name.isdigit())


def briefs_of(label_dir):
    return sorted(p.name for p in label_dir.iterdir()
                  if p.is_dir() and run_numbers(p))


def pair_runs(runs_dir, a, b):
    """[(brief, n, a_n, b_n)]: the pairs of A-vs-B, as judge.py makes them.

    A != B: every (brief, n) in both runs, a_n = b_n = n.
    A == B: each n of a brief with the next n of that brief, wrapping.
    """
    out = []
    da, db = runs_dir / a, runs_dir / b
    if a == b:
        for brief in briefs_of(da):
            ns = run_numbers(da / brief)
            if len(ns) < 2:
                continue
            for i, n in enumerate(ns):
                out.append((brief, n, n, ns[(i + 1) % len(ns)]))
    else:
        for brief in sorted(set(briefs_of(da)) & set(briefs_of(db))):
            for n in sorted(set(run_numbers(da / brief)) & set(run_numbers(db / brief))):
                out.append((brief, n, n, n))
    return out


def renders_of(run_dir):
    """[(theme, label, path)] for runs/.../renders/*.png, by theme then name.

    Names are <page>__<board>__<theme>.png; anything else is themeless.
    """
    rdir = run_dir / "renders"
    items = []
    if rdir.is_dir():
        for p in sorted(rdir.glob("*.png")):
            parts = p.stem.split("__")
            if len(parts) >= 3:
                theme = parts[-1]
                label = " / ".join(parts[:-1])
            else:
                theme, label = "", p.stem
            items.append((theme, label, p))
    items.sort(key=lambda t: (t[0], t[1]))
    return items


def themes_of(run_dir):
    try:
        auto = json.loads((run_dir / "auto.json").read_text())
        return [t for t in auto.get("themes") or [] if isinstance(t, str)]
    except (OSError, ValueError, AttributeError):
        return []


def theme_order(theme):
    """Light first, then Dark, then the rest by name."""
    return ({"light": 0, "dark": 1}.get(theme.lower(), 2), theme)


def pair_id(brief, n):
    return hashlib.sha1(f"{brief}/{n}".encode()).hexdigest()[:12]


# --- ratings ---------------------------------------------------------------

def load_ratings(path):
    try:
        data = json.loads(path.read_text())
    except FileNotFoundError:
        return []
    except ValueError as e:
        sys.exit(f"rate.py: {path} is not valid JSON ({e}); fix or move it")
    if isinstance(data, dict):
        data = data.get("ratings", [])
    return [r for r in data if isinstance(r, dict)]


def save_ratings(path, ratings):
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(ratings, indent=2) + "\n")
    os.replace(tmp, path)


class State:
    def __init__(self, a, b, runs_dir, compare_dir, briefs_dir, limit=None, rng=None):
        self.a, self.b = a, b
        self.lock = threading.Lock()
        self.rng = rng or random.Random()
        self.ratings_path = compare_dir / f"{a}-vs-{b}" / "ratings.json"
        self.ratings = load_ratings(self.ratings_path)
        self.pairs = {}
        self.no_brief = set()
        for brief, n, an, bn in pair_runs(runs_dir, a, b):
            if not (briefs_dir / f"{brief}.md").is_file():  # judge.py skips these too
                self.no_brief.add(brief)
                continue
            a_dir, b_dir = runs_dir / a / brief / str(an), runs_dir / b / brief / str(bn)
            pid = pair_id(brief, n)
            self.pairs[pid] = {
                "id": pid, "brief": brief, "n": n,
                "a_run": f"{a}/{brief}/{an}", "b_run": f"{b}/{brief}/{bn}",
                "shown_left": self.rng.choice("ab"),
                "renders": {"a": renders_of(a_dir), "b": renders_of(b_dir)},
                "themes": {"a": themes_of(a_dir), "b": themes_of(b_dir)},
                "brief_text": read_brief(briefs_dir, brief),
            }
        rated = {self.key(r) for r in self.ratings}
        unrated = [p for p in self.pairs.values() if self.key(p) not in rated]
        self.queue = [p["id"] for p in spread(unrated, self.rng)]
        if limit is not None:
            self.queue = self.queue[:limit]
        self.session = set(self.queue)  # ids of the pairs of this session

    @staticmethod
    def key(r):
        return (r.get("brief"), r.get("n"), r.get("a_run"), r.get("b_run"))

    def rated_count(self):
        keys = {self.key(p) for p in self.pairs.values()}
        return len({self.key(r) for r in self.ratings} & keys)

    def side(self, pair, lr):
        """'a' or 'b' for the left ('L') or right ('R') side of a pair."""
        left = pair["shown_left"]
        return left if lr == "L" else ("b" if left == "a" else "a")

    def view(self, pair):
        """The pair as the page sees it: blind, sides by position."""
        def column(lr):
            s = self.side(pair, lr)
            items = pair["renders"][s]
            groups = {}
            for k, (theme, label, _) in enumerate(items):
                groups.setdefault(theme, []).append(
                    {"label": label, "url": f"/img/{pair['id']}/{lr}/{k}.png"})
            return {"groups": groups, "missing": not items}
        left, right = column("L"), column("R")
        themes = []
        for t in (pair["themes"]["a"] + pair["themes"]["b"]
                  + sorted(set(left["groups"]) | set(right["groups"]), key=theme_order)):
            if t not in themes:
                themes.append(t)
        def ordered(col):
            return {"missing": col["missing"],
                    "groups": [{"theme": t, "images": col["groups"].get(t, [])}
                               for t in themes]}
        return {"id": pair["id"], "brief": pair["brief"],
                "brief_text": pair["brief_text"],
                "left": ordered(left), "right": ordered(right)}

    def listing(self):
        with self.lock:
            return {"a": self.a, "b": self.b, "total": len(self.session),
                    "rated": self.rated_count(), "pairs": len(self.pairs),
                    "queue": [self.view(self.pairs[i]) for i in self.queue]}

    def rate(self, pid, pick, note):
        pair = self.pairs.get(pid)
        if pair is None:
            raise KeyError("unknown pair")
        if pick == "tie":
            winner = "tie"
        elif pick in ("left", "right"):
            winner = self.side(pair, "L" if pick == "left" else "R")
        else:
            raise ValueError("pick must be left, right or tie")
        rating = {"brief": pair["brief"], "n": pair["n"],
                  "a_run": pair["a_run"], "b_run": pair["b_run"],
                  "winner": winner, "note": (note or "").strip()[:500],
                  "shown_left": pair["shown_left"],
                  "time": datetime.now(timezone.utc).isoformat(timespec="seconds")}
        with self.lock:
            k = self.key(rating)
            self.ratings = [r for r in self.ratings if self.key(r) != k]
            self.ratings.append(rating)
            save_ratings(self.ratings_path, self.ratings)
            if pid in self.queue:
                self.queue.remove(pid)
            return rating

    def undo(self, pid=None):
        with self.lock:
            if pid is not None:
                pair = self.pairs.get(pid)
                if pair is None:
                    raise KeyError("unknown pair")
                idx = [i for i, r in enumerate(self.ratings) if self.key(r) == self.key(pair)]
            else:
                keys = {self.key(p): p for p in self.pairs.values()}
                idx = [i for i, r in enumerate(self.ratings) if self.key(r) in keys]
                pair = keys[self.key(self.ratings[idx[-1]])] if idx else None
            if not idx:
                return None
            removed = self.ratings.pop(idx[-1])
            save_ratings(self.ratings_path, self.ratings)
            if removed.get("shown_left") in ("a", "b"):
                pair["shown_left"] = removed["shown_left"]
            if pair["id"] in self.queue:
                self.queue.remove(pair["id"])
            self.session.add(pair["id"])
            self.queue.insert(0, pair["id"])
            return pair

    def image(self, pid, lr, k):
        pair = self.pairs.get(pid)
        if pair is None or lr not in ("L", "R"):
            return None
        items = pair["renders"][self.side(pair, lr)]
        if not 0 <= k < len(items):
            return None
        return items[k][2]


def spread(pairs, rng):
    """Random order that reaches every brief early: shuffle each brief's pairs,
    then take one from each brief in turn (briefs in random order)."""
    by_brief = {}
    for p in pairs:
        by_brief.setdefault(p["brief"], []).append(p)
    lists = list(by_brief.values())
    rng.shuffle(lists)
    for lst in lists:
        rng.shuffle(lst)
    out = []
    while any(lists):
        for lst in lists:
            if lst:
                out.append(lst.pop())
    return out


def read_brief(briefs_dir, brief):
    try:
        return (briefs_dir / f"{brief}.md").read_text()
    except OSError:
        return f"(can't read briefs/{brief}.md)"


# --- server ----------------------------------------------------------------

def inside(path, root):
    try:
        path.resolve(strict=True).relative_to(root.resolve())
        return True
    except (OSError, ValueError):
        return False


class Handler(BaseHTTPRequestHandler):
    state: State = None
    page: bytes = b""

    def log_message(self, fmt, *args):
        if os.environ.get("RATE_VERBOSE"):
            super().log_message(fmt, *args)

    def send(self, status, body=b"", ctype="application/json"):
        if isinstance(body, (dict, list)):
            body = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.end_headers()
        self.wfile.write(body)

    def error(self, status, msg):
        self.send(status, {"ok": False, "error": msg})

    def host_ok(self):
        # Refuse other host names (DNS rebinding).
        host = (self.headers.get("Host") or "").rsplit(":", 1)[0]
        return host in ("127.0.0.1", "localhost", "[::1]")

    def do_GET(self):
        if not self.host_ok():
            return self.error(HTTPStatus.FORBIDDEN, "bad host")
        path = self.path.split("?", 1)[0]
        if path == "/":
            return self.send(HTTPStatus.OK, self.page, "text/html; charset=utf-8")
        if path == "/api/pairs":
            return self.send(HTTPStatus.OK, self.state.listing())
        parts = path.split("/")
        if (len(parts) == 5 and parts[1] == "img" and parts[4].endswith(".png")
                and parts[4][:-4].isdigit()):
            f = self.state.image(parts[2], parts[3], int(parts[4][:-4]))
            if f is not None and f.suffix == ".png" and inside(f, EVALS):
                return self.send(HTTPStatus.OK, f.read_bytes(), "image/png")
        return self.error(HTTPStatus.NOT_FOUND, "not found")

    def do_POST(self):
        if not self.host_ok():
            return self.error(HTTPStatus.FORBIDDEN, "bad host")
        # JSON only: a cross-site form can't send it without a CORS preflight,
        # which this server never answers.
        if not (self.headers.get("Content-Type") or "").startswith("application/json"):
            return self.error(HTTPStatus.UNSUPPORTED_MEDIA_TYPE, "send application/json")
        try:
            size = int(self.headers.get("Content-Length") or 0)
            body = json.loads(self.rfile.read(min(size, 65536)) or b"{}")
            if not isinstance(body, dict):
                raise ValueError
        except ValueError:
            return self.error(HTTPStatus.BAD_REQUEST, "bad JSON")
        st = self.state
        try:
            if self.path == "/api/rate":
                rating = st.rate(body.get("id"), body.get("pick"), body.get("note"))
                return self.send(HTTPStatus.OK, {"ok": True, "rated": st.rated_count(),
                                                 "total": len(st.session), "rating": rating})
            if self.path == "/api/undo":
                pair = st.undo(body.get("id"))
                if pair is None:
                    return self.send(HTTPStatus.OK, {"ok": False, "error": "nothing to undo",
                                                     "rated": st.rated_count()})
                return self.send(HTTPStatus.OK, {"ok": True, "rated": st.rated_count(),
                                                 "total": len(st.session), "pair": st.view(pair)})
        except KeyError as e:
            return self.error(HTTPStatus.NOT_FOUND, str(e.args[0]))
        except (ValueError, TypeError) as e:
            return self.error(HTTPStatus.BAD_REQUEST, str(e))
        return self.error(HTTPStatus.NOT_FOUND, "not found")


def main(argv=None):
    ap = argparse.ArgumentParser(description="Rate A-vs-B design pairs blind in the browser.")
    ap.add_argument("a", help="run label A (a folder in runs/)")
    ap.add_argument("b", help="run label B; the same as A for a calibration set")
    ap.add_argument("--port", type=int, default=8765)
    ap.add_argument("--limit", type=int, help="rate at most N unrated pairs this session")
    ap.add_argument("--no-open", action="store_true", help="don't open the browser")
    ap.add_argument("--runs-dir", type=Path, default=RUNS)
    ap.add_argument("--compare-dir", type=Path, default=COMPARE)
    ap.add_argument("--briefs-dir", type=Path, default=BRIEFS)
    args = ap.parse_args(argv)

    for label in (args.a, args.b):
        if "/" in label or label.startswith(".") or not (args.runs_dir / label).is_dir():
            sys.exit(f"rate.py: no run {label!r} in {args.runs_dir}")
    state = State(args.a, args.b, args.runs_dir, args.compare_dir, args.briefs_dir,
                  args.limit)
    for brief in sorted(state.no_brief):
        print(f"rate.py: skipped {brief}, no brief {args.briefs_dir / brief}.md", file=sys.stderr)
    if not state.pairs:
        sys.exit(f"rate.py: {args.a} and {args.b} have no pairs to rate")
    outside = [p for pair in state.pairs.values() for s in "ab"
               for _, _, p in pair["renders"][s] if not inside(p, EVALS)]
    if outside:
        print(f"rate.py: warning: {len(outside)} renders are outside {EVALS} "
              "and will not be served", file=sys.stderr)

    Handler.state = state
    Handler.page = PAGE.encode()
    try:
        server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    except OSError as e:
        sys.exit(f"rate.py: can't listen on 127.0.0.1:{args.port}: {e}")
    url = f"http://127.0.0.1:{args.port}/"
    print(f"{len(state.pairs)} pairs, {state.rated_count()} rated, "
          f"{len(state.queue)} to rate now -> {state.ratings_path}")
    print(f"rating page: {url}  (Ctrl-C to stop)", flush=True)
    if not args.no_open:
        webbrowser.open(url)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print()
    finally:
        server.server_close()


PAGE = r"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Rate designs</title>
<style>
  :root {
    --bg: #f3f2ef; --card: #ffffff; --ink: #1d1d1b; --muted: #6b6a66;
    --line: #dddbd5; --accent: #2f5bea; --accent-ink: #ffffff; --bad: #b3261e;
  }
  * { box-sizing: border-box; }
  html, body { margin: 0; background: var(--bg); color: var(--ink);
    font: 15px/1.45 -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif; }
  header { position: sticky; top: 0; z-index: 5; background: var(--card);
    border-bottom: 1px solid var(--line); padding: 10px 20px;
    display: flex; gap: 16px; align-items: center; flex-wrap: wrap; }
  .progress { font-variant-numeric: tabular-nums; font-weight: 600; min-width: 5em; }
  .bar { flex: 0 0 120px; height: 6px; border-radius: 3px; background: var(--line); overflow: hidden; }
  .bar > i { display: block; height: 100%; background: var(--accent); width: 0; transition: width .2s; }
  .brief-name { color: var(--muted); }
  .actions { display: flex; gap: 6px; margin-left: auto; }
  button { font: inherit; border: 1px solid var(--line); background: var(--card); color: var(--ink);
    padding: 6px 12px; border-radius: 6px; cursor: pointer; }
  button:hover { border-color: var(--muted); }
  button.pick { background: var(--accent); border-color: var(--accent); color: var(--accent-ink); }
  kbd { font: 12px ui-monospace, Menlo, monospace; padding: 0 4px; border: 1px solid currentColor;
    border-radius: 3px; opacity: .7; margin-left: 4px; }
  #note { flex: 1 1 260px; font: inherit; padding: 6px 10px; border: 1px solid var(--line);
    border-radius: 6px; background: var(--bg); color: var(--ink); }
  #note:focus { outline: 2px solid var(--accent); background: var(--card); }
  main { padding: 16px 20px 40px; }
  details.brief { background: var(--card); border: 1px solid var(--line); border-radius: 8px;
    padding: 10px 14px; margin-bottom: 16px; }
  details.brief summary { cursor: pointer; font-weight: 600; }
  details.brief pre { white-space: pre-wrap; font-family: inherit; font-size: 14px; line-height: 1.5;
    margin: 8px 0 0; max-height: 32vh; overflow: auto; }
  .cols { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; align-items: start; }
  .col { background: var(--card); border: 1px solid var(--line); border-radius: 8px; padding: 12px 14px; min-width: 0; }
  .col h2 { margin: 0 0 8px; font-size: 16px; display: flex; gap: 8px; align-items: baseline; }
  .col h2 .fail { color: var(--bad); font-size: 13px; font-weight: 600; }
  .col.chosen { outline: 3px solid var(--accent); }
  .theme { margin: 10px 0 4px; font-size: 12px; text-transform: uppercase; letter-spacing: .06em; color: var(--muted); }
  figure { margin: 0 0 12px; }
  figure img { display: block; max-width: 100%; height: auto; border: 1px solid var(--line);
    border-radius: 4px; cursor: zoom-in; background: repeating-conic-gradient(#eee 0 25%, #fff 0 50%) 0 0/16px 16px; }
  figcaption { font-size: 12px; color: var(--muted); margin-top: 3px; }
  .noimg { display: flex; align-items: center; justify-content: center; min-height: 120px;
    border: 1px dashed var(--bad); border-radius: 4px; color: var(--bad); font-weight: 600; margin-bottom: 12px; }
  #zoom { position: fixed; inset: 0; z-index: 10; background: rgba(20,20,20,.92); overflow: auto;
    display: none; cursor: zoom-out; padding: 24px; }
  #zoom img { display: block; margin: 0 auto; max-width: none; }
  #zoom.on { display: block; }
  .done { max-width: 520px; margin: 12vh auto; text-align: center; background: var(--card);
    border: 1px solid var(--line); border-radius: 10px; padding: 28px; }
  .toast { position: fixed; bottom: 16px; left: 50%; transform: translateX(-50%); background: var(--ink);
    color: var(--card); padding: 8px 14px; border-radius: 6px; font-size: 13px; opacity: 0; transition: opacity .2s; }
  .toast.on { opacity: .92; }
  @media (max-width: 800px) { .cols { grid-template-columns: 1fr; } }
</style>
</head>
<body>
<header>
  <span class="progress" id="progress">…</span>
  <span class="bar"><i id="bar"></i></span>
  <span class="brief-name" id="briefname"></span>
  <input id="note" type="text" maxlength="500" placeholder="Note (optional), n to type, Enter to finish">
  <span class="actions">
    <button class="pick" data-act="left">Left<kbd>1</kbd></button>
    <button data-act="tie">Tie<kbd>t</kbd></button>
    <button class="pick" data-act="right">Right<kbd>2</kbd></button>
    <button data-act="skip">Skip<kbd>s</kbd></button>
    <button data-act="undo">Undo<kbd>u</kbd></button>
  </span>
</header>
<main id="main"></main>
<div id="zoom"><img alt=""></div>
<div class="toast" id="toast"></div>
<script>
"use strict";
let queue = [], total = 0, history = [], busy = false;
const $ = (id) => document.getElementById(id);
const note = $("note"), zoom = $("zoom");

function esc(s) {
  return String(s).replace(/[&<>"']/g, c => ({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"}[c]));
}
function toast(msg) {
  const t = $("toast"); t.textContent = msg; t.classList.add("on");
  clearTimeout(toast.timer); toast.timer = setTimeout(() => t.classList.remove("on"), 1400);
}
async function post(url, body) {
  const r = await fetch(url, {method: "POST", headers: {"Content-Type": "application/json"},
                              body: JSON.stringify(body)});
  const j = await r.json().catch(() => ({ok: false, error: "bad response"}));
  if (!r.ok && j.ok !== false) j.ok = false;
  return j;
}

function column(side, col) {
  let h = `<section class="col" id="col-${side}"><h2>${side === "left" ? "Left" : "Right"}`;
  if (col.missing) h += `<span class="fail">no renders: counts as failing</span>`;
  h += `</h2>`;
  for (const g of col.groups) {
    if (g.theme) h += `<div class="theme">${esc(g.theme)}</div>`;
    if (!g.images.length) { h += `<div class="noimg">no image</div>`; continue; }
    for (const im of g.images) {
      h += `<figure><img src="${esc(im.url)}" alt="${esc(im.label)}" loading="lazy">` +
           `<figcaption>${esc(im.label)}</figcaption></figure>`;
    }
  }
  if (!col.groups.length) h += `<div class="noimg">no image</div>`;
  return h + `</section>`;
}

function render() {
  const done = total - queue.length;
  $("progress").textContent = `${Math.min(done + 1, total)}/${total}`;
  $("bar").style.width = total ? `${100 * done / total}%` : "0";
  const p = queue[0];
  if (!p) {
    $("progress").textContent = `${done}/${total}`;
    $("briefname").textContent = "";
    $("main").innerHTML = `<div class="done"><h2>All done</h2>` +
      `<p>${total} rated this session. Picks are saved in ratings.json.</p>` +
      `<p>Press <kbd>u</kbd> to undo the last pick, or close the tab.</p></div>`;
    return;
  }
  $("briefname").textContent = p.brief;
  const title = (p.brief_text.match(/^#+\s*(.+)$/m) || [null, p.brief])[1];
  $("main").innerHTML =
    `<details class="brief" open><summary>Brief: ${esc(title)}</summary><pre>${esc(p.brief_text)}</pre></details>` +
    `<div class="cols">${column("left", p.left)}${column("right", p.right)}</div>`;
  window.scrollTo(0, 0);
}

async function act(what) {
  if (busy) return;
  const p = queue[0];
  if (what === "undo") return undo();
  if (!p) return;
  if (what === "skip") {
    queue.push(queue.shift());
    history.push({type: "skip", id: p.id});
    note.value = "";
    toast("Skipped: it comes back at the end");
    return render();
  }
  busy = true;
  const col = what === "left" ? "col-left" : what === "right" ? "col-right" : null;
  if (col) $(col).classList.add("chosen");
  try {
    const r = await post("/api/rate", {id: p.id, pick: what, note: note.value});
    if (!r.ok) { toast("Not saved: " + r.error); if (col) $(col).classList.remove("chosen"); return; }
    history.push({type: "pick", id: p.id, pair: p, note: note.value});
    queue.shift(); total = r.total; note.value = "";
    toast(what === "tie" ? "Tie saved" : `${what[0].toUpperCase() + what.slice(1)} saved`);
    render();
  } catch (e) {
    toast("Not saved: server unreachable");
    if (col) $(col).classList.remove("chosen");
  } finally { busy = false; }
}

async function undo() {
  const last = history.pop();
  if (last && last.type === "skip") {
    const i = queue.findIndex(q => q.id === last.id);
    if (i >= 0) queue.unshift(queue.splice(i, 1)[0]);
    toast("Skip undone"); return render();
  }
  busy = true;
  try {
    const r = await post("/api/undo", last ? {id: last.id} : {});
    if (!r.ok) { toast(r.error || "Nothing to undo"); return; }
    const i = queue.findIndex(q => q.id === r.pair.id);
    if (i >= 0) queue.splice(i, 1);
    queue.unshift(r.pair);
    total = r.total;
    if (last) note.value = last.note || "";
    toast("Undone"); render();
  } catch (e) { if (last) history.push(last); toast("Undo failed: server unreachable"); }
  finally { busy = false; }
}

document.addEventListener("keydown", (e) => {
  if (zoom.classList.contains("on")) {
    if (e.key === "Escape") { zoom.classList.remove("on"); e.preventDefault(); }
    return;
  }
  if (e.target === note) {
    if (e.key === "Enter" || e.key === "Escape") { note.blur(); e.preventDefault(); }
    return;
  }
  if (e.metaKey || e.ctrlKey || e.altKey) return;
  const map = {"1": "left", "ArrowLeft": "left", "2": "right", "ArrowRight": "right",
               "t": "tie", "s": "skip", "u": "undo"};
  if (map[e.key]) { e.preventDefault(); act(map[e.key]); }
  else if (e.key === "n") { e.preventDefault(); note.focus(); }
});
document.querySelectorAll("button[data-act]").forEach(b =>
  b.addEventListener("click", () => { b.blur(); act(b.dataset.act); }));
$("main").addEventListener("click", (e) => {
  if (e.target.tagName === "IMG") {
    zoom.querySelector("img").src = e.target.src;
    zoom.classList.add("on"); zoom.scrollTo(0, 0);
  }
});
zoom.addEventListener("click", () => zoom.classList.remove("on"));

fetch("/api/pairs").then(r => r.json()).then(d => {
  queue = d.queue; total = d.total;
  if (!total) {
    $("main").innerHTML = `<div class="done"><h2>Nothing to rate</h2><p>All ${d.pairs} pairs are rated. ` +
      `Press <kbd>u</kbd> to undo the last pick.</p></div>`;
    $("progress").textContent = "0/0";
    return;
  }
  render();
}).catch(() => { $("main").innerHTML = `<div class="done">Can't reach the rating server.</div>`; });
</script>
</body>
</html>
"""

if __name__ == "__main__":
    main()

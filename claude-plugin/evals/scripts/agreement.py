#!/usr/bin/env python3
"""How well the judge agrees with your own ratings, for A-vs-B.

    agreement.py A B [--json] [--runs-dir DIR] [--compare-dir DIR]

Reads compare/A-vs-B/ratings.json (written by rate.py) and the judge's
verdicts compare/A-vs-B/<brief>/<n>.json (field "result"), and compares them
over the pairs that have both. Prints a markdown summary, or with --json the
full result.

For the scorecard:

    from agreement import agreement, agreement_markdown
    result = agreement(compare_dir / f"{a}-vs-{b}")   # dict, shape below
    text = agreement_markdown(result)                 # str

The result:

    {"a": "A", "b": "B", "rated": 30, "judged": 36, "both": 28,
     "exact": {"agree": 21, "n": 28, "pct": 75.0},
     "decisive": {"agree": 17, "n": 20, "pct": 85.0},   # neither said tie
     "confusion": {"a": {"a": 9, "b": 1, "tie": 2}, "b": {...}, "tie": {...}},
                  # rows: human pick, columns: judge result
     "disagreements": [{"brief", "n", "human", "judge", "order_ab", "order_ba",
                        "why_ab", "why_ba", "note"}]}

pct is null when n is 0.
"""

import argparse
import json
import sys
from pathlib import Path

EVALS = Path(__file__).resolve().parent.parent
COMPARE = EVALS / "compare"
PICKS = ("a", "b", "tie")


def _load(path):
    try:
        return json.loads(path.read_text())
    except (OSError, ValueError):
        return None


def _pct(agree, n):
    return {"agree": agree, "n": n, "pct": round(100 * agree / n, 1) if n else None}


def load_ratings(pair_dir):
    data = _load(Path(pair_dir) / "ratings.json") or []
    if isinstance(data, dict):
        data = data.get("ratings", [])
    out = {}
    for r in data:  # the last rating of a pair wins
        if isinstance(r, dict) and r.get("winner") in PICKS:
            out[(r.get("brief"), r.get("n"))] = r
    return out


def load_verdicts(pair_dir):
    out = {}
    pair_dir = Path(pair_dir)
    if not pair_dir.is_dir():
        return out
    for f in sorted(pair_dir.glob("*/*.json")):
        if not f.stem.isdigit():
            continue
        v = _load(f)
        if isinstance(v, dict) and v.get("result") in PICKS:
            out[(f.parent.name, int(f.stem))] = v
    return out


def agreement(pair_dir, a=None, b=None):
    """Judge-human agreement for one compare/<A>-vs-<B>/ folder."""
    pair_dir = Path(pair_dir)
    if a is None or b is None:
        name = pair_dir.name
        a, _, b = name.partition("-vs-")
    ratings = load_ratings(pair_dir)
    verdicts = load_verdicts(pair_dir)
    both = sorted(set(ratings) & set(verdicts), key=lambda k: (str(k[0]), k[1]))
    confusion = {h: {j: 0 for j in PICKS} for h in PICKS}
    agree = decisive = decisive_agree = 0
    disagreements = []
    for key in both:
        r, v = ratings[key], verdicts[key]
        human, judge = r["winner"], v["result"]
        confusion[human][judge] += 1
        if human == judge:
            agree += 1
        if "tie" not in (human, judge):
            decisive += 1
            decisive_agree += human == judge
        if human != judge:
            ab, ba = v.get("order_ab") or {}, v.get("order_ba") or {}
            disagreements.append({
                "brief": key[0], "n": key[1], "human": human, "judge": judge,
                "order_ab": ab.get("winner"), "order_ba": ba.get("winner"),
                "why_ab": ab.get("why", ""), "why_ba": ba.get("why", ""),
                "note": r.get("note", ""),
            })
    return {"a": a, "b": b, "rated": len(ratings), "judged": len(verdicts),
            "both": len(both), "exact": _pct(agree, len(both)),
            "decisive": _pct(decisive_agree, decisive),
            "confusion": confusion, "disagreements": disagreements}


def _fmt(p):
    return "n/a" if p["pct"] is None else f"{p['pct']:.0f}% ({p['agree']}/{p['n']})"


def _cell(s, limit=300):
    s = " ".join(str(s or "").split()).replace("|", "\\|")
    return s if len(s) <= limit else s[:limit - 1] + "…"


def agreement_markdown(res, heading="##"):
    lines = [f"{heading} Judge-human agreement: {res['a']} vs {res['b']}", ""]
    if not res["both"]:
        lines.append(f"No pair has both a rating and a verdict yet "
                     f"({res['rated']} rated, {res['judged']} judged).")
        return "\n".join(lines) + "\n"
    lines += [
        f"{res['both']} pairs with both a rating and a verdict "
        f"({res['rated']} rated, {res['judged']} judged).",
        "",
        f"- Exact agreement: {_fmt(res['exact'])}",
        f"- Excluding ties (neither said tie): {_fmt(res['decisive'])}",
        "",
        "| human \\ judge | a | b | tie |",
        "|---|---:|---:|---:|",
    ]
    for h in PICKS:
        row = res["confusion"][h]
        lines.append(f"| {h} | {row['a']} | {row['b']} | {row['tie']} |")
    if res["disagreements"]:
        lines += ["", f"{heading}# Disagreements", "",
                  "| brief | n | human | judge (ab, ba) | judge's reasons | note |",
                  "|---|---:|---|---|---|---|"]
        for d in res["disagreements"]:
            why = f"ab: {_cell(d['why_ab'])}<br>ba: {_cell(d['why_ba'])}"
            lines.append(f"| {d['brief']} | {d['n']} | {d['human']} | {d['judge']} "
                         f"({d['order_ab']}, {d['order_ba']}) | {why} | {_cell(d['note'])} |")
    return "\n".join(lines) + "\n"


def main(argv=None):
    ap = argparse.ArgumentParser(description="Judge-human agreement for A-vs-B.")
    ap.add_argument("a")
    ap.add_argument("b")
    ap.add_argument("--json", action="store_true", help="print the full result as JSON")
    ap.add_argument("--compare-dir", type=Path, default=COMPARE)
    args = ap.parse_args(argv)
    pair_dir = args.compare_dir / f"{args.a}-vs-{args.b}"
    if not pair_dir.is_dir():
        sys.exit(f"agreement.py: no {pair_dir}")
    res = agreement(pair_dir, args.a, args.b)
    if args.json:
        print(json.dumps(res, indent=2))
    else:
        print(agreement_markdown(res), end="")


if __name__ == "__main__":
    main()

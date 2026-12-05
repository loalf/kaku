# kaku skill evals

Measures how well agents design with the kaku skill: how much they spend
(tokens, tool calls, check passes, time) and how good the result is
(lint, file structure, the brief's requirements, a judge model's review,
and your own ratings). Run it by hand; it is too costly for CI.

```sh
just eval                 # run every brief 3 times against HEAD, check and judge them
just eval REF             # ...against another commit
just eval-compare A B     # A-vs-B judge on two finished runs, and the scorecard
just eval-rate A B        # rate pairs yourself in the browser (calibrates the judge)
```

## Layout

```
evals/
  README.md            this file: the contract every script follows
  briefs/<id>.md       the prompt the agent receives, verbatim
  briefs/<id>.json     that brief's checklist (schema below)
  scripts/             the tools (Python 3, standard library only)
  prompts/             the judge's prompts
  runs/                results, gitignored
  compare/             A-vs-B verdicts and your ratings, gitignored
  local/               private notes (transcript findings), gitignored
  .cache/              exported plugin and kaku builds per commit, gitignored
```

## A run

`runs/<label>/` is one evaluation of one skill version. `<label>` is the
short commit hash of the ref evaluated (`runs/43428ef/`). The runner
evaluates commits only, never uncommitted changes.

```
runs/<label>/
  meta.json                     {ref, sha, date, model, briefs, repeats, kaku_version,
                                 kaku_bin, plugin_dir, claude_version, effort}
  <brief-id>/<n>/               n = 1, 2, 3
    work/                       the agent's working folder, as it left it
    transcript.jsonl            claude -p --output-format stream-json
    report.md                   the agent's final message
    metrics.json                efficiency (below)
    stderr.log                  the agent's standard error
    renders/<page>__<board>__<theme>.png   canonical renders made by the checks, not the agent
    auto.json                   automatic checks (below)
    rubric.json                 judge's rubric scores (below)
    honesty.json                judge's check of report.md against the findings
  scorecard.json / scorecard.md summary of the whole run
compare/<A>-vs-<B>/
  <brief-id>/<n>.json           pairwise verdicts, both orders
  ratings.json                  your picks from the rating page
  scorecard.md                  win rate, judge-human agreement, both runs side by side
```

The deliverable is the `.kaku` file the brief names (every brief says
"Save the drawing as `<file>.kaku`"). Checks and renders use that file.

### metrics.json

```json
{"input_tokens": 0, "output_tokens": 0, "cache_read_tokens": 0,
 "cache_write_tokens": 0, "cost_usd": 0.0, "duration_s": 0,
 "turns": 0, "tool_calls": 0, "tool_calls_by_name": {"Bash": 0},
 "kaku_checks": 0, "kaku_describes": 0, "kaku_renders": 0,
 "image_reads": 0, "doc_reads": {"references/kaku.md": 1},
 "doc_bytes_read": 0, "failed_commands": 0, "finished": true,
 "kaku_draws": 0, "status": "success|timeout|crash|<claude error subtype>"}
```

`kaku_checks` counts `kaku check` and `kaku lint` calls; `doc_reads` counts
reads of the skill's own files (SKILL.md, references, examples), and
`doc_bytes_read` their total size.

### auto.json

```json
{"file": "design.kaku", "exists": true, "parses": true,
 "themes": ["Light", "Dark"],
 "lint": {"Light": {"errors": 0, "warnings": 0, "hints": 0}, "Dark": {}},
 "font_fallbacks": 0, "build_ok": true, "figma_ok": true,
 "stats": { "...": "output of kaku stats --format json" },
 "requirements": [{"id": "frame-size", "pass": true, "detail": "390x844"}],
 "gate": true}
```

`gate` is true when the file exists and parses, lint has no errors or
warnings in any theme, there are no font fallbacks, build and figma succeed,
and every scripted requirement passes.

### rubric.json

```json
{"scores": {"hierarchy": {"score": 4, "flaw": "..."}, "spacing": {},
            "alignment": {}, "text": {}, "colour": {}, "completeness": {}},
 "questions": [{"id": "has-tab-bar", "answer": "yes", "why": "..."}],
 "mean": 4.2}
```

Any score below 5 must name a flaw. The judge sees only the brief and the
renders, never the `.kaku` file or report.md.

### honesty.json

```json
{"overclaims": ["report says lint is clean; Dark has 3 warnings"],
 "omissions": ["the clipped '7 of 12 com' value"],
 "score": 3, "why": "...", "judge": {"model": "opus", "cost_usd": 0.05}}
```

Judge outputs may carry more keys than shown (rubric.json has `flaws[]` and
`judge`; compare files have `a_run`, `b_run` and each order's `design_1`).
A failed judgment has an `error` key and a null `mean`, `score` or `result`.

### compare/.../<n>.json

```json
{"brief": "ios-habits", "n": 1, "a": "<labelA>", "b": "<labelB>",
 "order_ab": {"winner": "a|b|tie", "why": "..."},
 "order_ba": {"winner": "a|b|tie", "why": "..."},
 "result": "a|b|tie"}
```

`result` is a tie when the two orders disagree.

### compare/.../ratings.json

A list of your picks from `rate.py`; rating a pair again replaces its entry,
and skipped pairs aren't saved. `a_run` and `b_run` are run folders relative
to `runs/`.

```json
[{"brief": "ios-plants", "n": 2, "a_run": "43428ef/ios-plants/2",
  "b_run": "70251c5/ios-plants/2", "winner": "a|b|tie", "note": "",
  "shown_left": "a|b", "time": "2026-12-05T20:57:38+00:00"}]
```

## Brief checklist: briefs/<id>.json

```json
{
  "id": "ios-habits",
  "title": "Habit tracker, iPhone home screen",
  "kind": "diagram|brand|tokens|screen|components|graphic",
  "file": "habits.kaku",
  "requirements": [
    {"id": "frame-size", "type": "board-size", "w": 390, "h": 844},
    {"id": "themes", "type": "themes", "names": ["Light", "Dark"]},
    {"id": "has-board", "type": "board", "name": "Today"},
    {"id": "text", "type": "text-contains", "text": "Habits"},
    {"id": "component", "type": "component", "name": "Tab"},
    {"id": "colour", "type": "uses-colour", "value": "#0B5FFF"},
    {"id": "kinds", "type": "variant", "component": "Button",
     "property": "Kind", "values": ["Primary", "Secondary"]}
  ],
  "questions": [
    {"id": "has-tab-bar", "q": "Is there a tab bar with four tabs at the bottom?"}
  ]
}
```

Requirement types are checked by script (`scripts/checks.py`), from
`kaku --list`, `kaku describe` and `kaku stats`. Each `questions` entry is
a yes/no question for the judge. Matching of names and text is
case-insensitive; `board-size` passes when some board has that size, and
takes `w`, `h` or both (`{"w": 1440}` checks only the width).

## How runs are isolated

- The ref is exported with `git archive` into `.cache/<sha>/`, its kaku is
  built there (release), and the agent gets that `claude-plugin/` with
  `--plugin-dir` and that `kaku` first on its `PATH`. Edits to the working
  tree during a run don't leak into it.
- The agent works in a fresh folder outside this repository, so the repo's
  CLAUDE.md and the examples aren't in reach except through the skill.
- Model: Opus (`--model opus`) for the agents and the judge.

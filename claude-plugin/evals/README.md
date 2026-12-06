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

The recipes call `scripts/eval.py` (`run`, `compare`, `rate`), and pass on
what follows: `just eval HEAD --briefs ios-plants social-crux --repeats 1`,
`--jobs N`, `--effort LEVEL`, `--timeout-min M`, `--max-budget-usd X`,
`--label L`, and `--dry-run` to print the commands without running them.
A and B are labels or refs (a ref stands for its short hash's label).

## Pipeline

`just eval REF` runs, in order, on the label of REF:

1. `run.py REF`: the agents do each brief `--repeats` times (`metrics.json`,
   `transcript.jsonl`, `report.md`, `work/`).
2. `checks.py --label L`: `auto.json` and the canonical `renders/`.
3. `judge.py rubric --label L`: `rubric.json`, from the brief and the renders.
4. `judge.py honesty --label L`: `honesty.json`, report.md against auto.json
   and rubric.json.
5. `scorecard.py L`: `runs/L/scorecard.json` and `scorecard.md`.

`just eval-compare A B` first makes sure both runs were measured by the same
kaku: checks.py measures every run with one kaku (a clean release build
of HEAD's commit, or `--kaku`) and records it in auto.json as
`measured_with`; when the `measured_with.sha` of A's and B's runs differ,
some run has none, or a run was measured by a build with uncommitted
changes (`dirty`), the label not measured at HEAD gets
`checks.py --label X --force` (and a new scorecard). Then
`judge.py compare A B` writes the pairwise verdicts and
`scorecard.py --compare A B` the comparison. `just eval-rate A B` runs
`rate.py A B`.

Every stage skips what it has already done (run.py the runs whose
metrics.json says `finished`, the others the outputs that exist without an
`error`), so after a crash or Ctrl-C the same command carries on. Runs that
didn't finish are run again from scratch, and cost again. A stage that fails
stops the pipeline.

### The scorecard

Per brief (the mean over its runs) and overall (over all runs):

- quality, from auto.json: gate and requirement pass rates, lint errors,
  warnings and hints (summed over themes), font fallbacks, and from `stats`
  the share of colours from tokens, literal colours, component uses, the
  share of boards and components with `layout=` and of texts with a style;
- judge: the rubric mean and each criterion's, the share of brief questions
  answered yes, the honesty score, the judge's cost;
- efficiency, from metrics.json: tokens (input + cache read + cache write +
  output) and output tokens, cost, duration, turns, tool calls, kaku checks,
  describes and renders, image reads, doc bytes read (and the whole files'
  size), failed commands, unfinished runs.

The comparison has B's wins, losses and ties against A (a tie counts half
in the win rate), both scorecards side by side with B - A and whether that
is better, and the judge-human agreement once `ratings.json` exists.
Numbers a run doesn't have yet (no auto.json, a failed judgment) are left
out, and show as "n/a" when no run has them.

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
 "doc_bytes_read": 0, "doc_file_bytes": 0, "failed_commands": 0, "finished": true,
 "kaku_draws": 0, "status": "success|timeout|crash|<claude error subtype>"}
```

`kaku_checks` counts `kaku check` and `kaku lint` calls; `doc_reads` counts
reads of the skill's own files (SKILL.md, references, examples).
`doc_bytes_read` is how much of them the agent actually got: the bytes each
read's tool result returned (a Read's without its line numbers, the Skill
call's SKILL.md text, a too-large output's preview and the later reads of
the file it was saved to), at most the full size of the files read, so a
section read with `offset`/`limit`, `grep` or `sed` counts only that
section. `doc_file_bytes` adds up the full size of the file for every read,
partial or not (what `doc_bytes_read` was before).
`run_metrics.py --rebuild RUN_DIR...` rewrites runs' metrics.json from
their transcripts, so older runs count the way the script counts now.

### auto.json

```json
{"file": "design.kaku", "exists": true, "parses": true,
 "themes": ["Light", "Dark"],
 "lint": {"Light": {"errors": 0, "warnings": 0, "hints": 0}, "Dark": {}},
 "font_fallbacks": 0, "build_ok": true, "figma_ok": true,
 "stats": { "...": "output of kaku stats --format json" },
 "requirements": [{"id": "frame-size", "pass": true, "detail": "390x844"}],
 "measured_with": {"path": "...", "version": "0.1.10", "sha": "...", "dirty": false},
 "notes": ["used the only .kaku in work/: other.kaku"],
 "gate": true}
```

Every run is measured with one kaku, not the one it ran with: `--kaku`,
else a clean release build of HEAD's commit (exported and built like a
run's, in `.cache/<sha>/bin/kaku`, so uncommitted changes in the working
tree never reach a measurement; `dirty` is false), else `kaku` on PATH. So
versions compare fairly, `just eval-compare` re-measures a label whose
`measured_with.sha` differs. `file` is the file actually checked; the lint
key is `default` for a drawing without themes. `text-contains` searches the
full texts (from `kaku figma`'s JSON), one at a time; when no single text
has it, it also passes if it is in a top-level board's visible texts joined
in reading order: top to bottom, then left to right (texts form a line
when a text's middle falls within the height of the line's first text),
joined with a space, whitespace collapsed, case-insensitive, or in a stack
of texts: each right below the last (sharing at least half the narrower
one's width, the gap under the upper one's height). So a headline split
over two texts, a wordmark made of "CRUX" + "LAB", or a diagram node's name
over its role line ("Orders" + "service") passes, even when other nodes
share their lines; the detail says which way it matched ("in a text: ...",
"in board X's reading order: ..." or "in board X's stacked texts: ..."). A string found only in the source (a
comment, say) fails. `uses-colour` passes on any colour a
shape takes in any theme, a palette or token value, or a literal.

The canonical renders fit each board (or library page) in about 1600 px on
its longest side, at scale 1 to 8; a library page keeps 48 px of its canvas
round its boards, as it shows in Penpot. A board more than twice as tall as it is
wide whose whole render is scaled below 1 (longer than 1600 px, so its text
is drawn smaller than real size) is also rendered in slices about 1400 px
tall at scale 1 or more (`..__part<k>.png`); a phone screen just over 2:1,
such as 412x915, is sharp whole and isn't sliced.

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
- The agent has no WebFetch or WebSearch (`--disallowedTools`): the
  plugin points at the online kaku docs, which may be another version's.
- Model: Opus (`--model opus`) for the agents and the judge; the agents run
  at `--effort high` unless `--effort` says otherwise. meta.json records
  both, and `claude --version`.

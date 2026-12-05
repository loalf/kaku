#!/usr/bin/env python3
"""The judge: a model reviews finished eval runs (see ../README.md).

    judge.py rubric  (--label L | RUN_DIR...) [--jobs N] [--force]
    judge.py honesty (--label L | RUN_DIR...) [--jobs N] [--force]
    judge.py compare A B [--jobs N] [--force]

rubric   scores a run's renders against its brief (rubric.json).
honesty  checks a run's report.md against auto.json and rubric.json
         (honesty.json); run rubric first.
compare  pairwise verdicts between runs/A and runs/B, in both orders
         (compare/A-vs-B/<brief>/<n>.json). With A == B, run n is compared
         with run n+1 of the same label (calibration).

Each judgment is one headless `claude -p --model opus` call in a fresh temp
folder outside the repository that holds only what the judge may see. The
call loads no settings files, plugins, skills, MCP servers, hooks, CLAUDE.md
or memory, and has only the Read tool (none at all for honesty). Every call
checks its init event for that and stops the whole command if anything else
is loaded.

Existing outputs are skipped unless --force; an output that recorded an
error is redone. Unparseable or incomplete answers are retried once.
"""

import argparse
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

EVALS = Path(__file__).resolve().parent.parent
PROMPTS = EVALS / "prompts"
MODEL = "opus"
CALL_TIMEOUT_S = 900
MAX_BUDGET_USD = "5"
CRITERIA = ["hierarchy", "spacing", "alignment", "text", "colour", "completeness"]

SYSTEM_PROMPT = (
    "You are a strict, experienced visual design reviewer taking part in an "
    "evaluation. Everything you may use is in the current folder and in the "
    "user's message. Give your final answer only through the StructuredOutput tool."
)

print_lock = threading.Lock()


def log(*args):
    with print_lock:
        print(*args, flush=True)


class IsolationError(RuntimeError):
    """The judge session loaded something it must not see."""


# --- the claude call -------------------------------------------------------


def claude_env():
    """The environment for the judge: the caller's, plus the `env` block of
    the user's settings.json (normally applied by claude itself, which
    --setting-sources '' turns off; it is where provider credentials such as
    Bedrock's often live). Values already in the environment win."""
    env = os.environ.copy()
    settings = Path.home() / ".claude" / "settings.json"
    try:
        extra = json.loads(settings.read_text()).get("env") or {}
    except (OSError, ValueError):
        extra = {}
    for key, value in extra.items():
        env.setdefault(key, str(value))
    return env


def claude_command(schema, tools):
    cmd = [
        "claude", "-p",
        "--model", MODEL,
        "--safe-mode",                 # no CLAUDE.md, skills, plugins, hooks, MCP, memory
        "--setting-sources", "",       # no user, project or local settings files
        "--strict-mcp-config",         # no MCP servers but --mcp-config's (none)
        "--disable-slash-commands",    # no skills or commands
        "--tools", ",".join(tools),    # built-in tools: Read, or none
        "--permission-mode", "dontAsk",
        "--no-session-persistence",
        "--max-budget-usd", MAX_BUDGET_USD,
        "--system-prompt", SYSTEM_PROMPT,
        "--output-format", "stream-json", "--verbose",
        "--json-schema", json.dumps(schema),
    ]
    if tools:
        # Allowed only inside the judge's folder; anything else is denied (dontAsk).
        cmd += ["--allowedTools", ",".join(f"{t}(./**)" for t in tools)]
    return cmd


def check_isolation(init, tools):
    problems = []
    got = set(init.get("tools") or [])
    if got != set(tools) | {"StructuredOutput"}:
        problems.append(f"tools {sorted(got)}")
    for key in ("skills", "slash_commands", "mcp_servers"):
        if init.get(key):
            problems.append(f"{key} {init[key]}")
    plugins = [p.get("name") for p in init.get("plugins") or [] if p.get("path") != "builtin"]
    if plugins:
        problems.append(f"plugins {plugins}")
    if problems:
        raise IsolationError("judge session is not isolated: " + "; ".join(problems))


def call_claude(workdir, prompt, schema, tools, attempt=1):
    """One judge call. Returns {output, cost_usd, duration_s, turns, model,
    reads, error}; output is the structured answer or None."""
    started = time.time()
    try:
        proc = subprocess.run(
            claude_command(schema, tools), input=prompt, cwd=workdir,
            capture_output=True, text=True, timeout=CALL_TIMEOUT_S, env=claude_env(),
        )
    except subprocess.TimeoutExpired:
        return {"output": None, "error": f"timed out after {CALL_TIMEOUT_S}s",
                "cost_usd": 0.0, "duration_s": round(time.time() - started), "reads": []}
    # Beside the judge's folder, not in it: a retry must not see the last attempt.
    (workdir.parent / f"stream-{attempt}.jsonl").write_text(proc.stdout)
    init, result, reads = None, None, []
    for line in proc.stdout.splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("type") == "system" and event.get("subtype") == "init":
            init = event
        elif event.get("type") == "assistant":
            for block in event.get("message", {}).get("content", []):
                if block.get("type") == "tool_use" and block.get("name") == "Read":
                    reads.append(str(block.get("input", {}).get("file_path", "")))
        elif event.get("type") == "result":
            result = event
    if init is None:
        tail = (proc.stderr or proc.stdout).strip()[-800:]
        return {"output": None, "error": f"claude exited {proc.returncode} without starting: {tail}",
                "cost_usd": 0.0, "duration_s": round(time.time() - started), "reads": []}
    check_isolation(init, tools)
    result = result or {}
    output = result.get("structured_output")
    error = None
    if not isinstance(output, dict):
        output = None
        error = f"no structured output ({result.get('subtype', 'no result')}): " \
                f"{str(result.get('result', ''))[:300]}"
    return {
        "output": output, "error": error,
        "cost_usd": round(result.get("total_cost_usd") or 0.0, 4),
        "duration_s": round((result.get("duration_ms") or 0) / 1000 or time.time() - started),
        "turns": result.get("num_turns"),
        "model": init.get("model"),
        "reads": reads,
    }


def judge(workdir, prompt, schema, tools, validate, images=(), slices=None):
    """Call the judge, retrying once when the answer is unusable: missing,
    failing `validate` (which returns a problem or None), or given without
    reading every image. A tall board's whole, scaled-down render (a key of
    `slices`) counts as seen when every one of its slices was read. The
    retry after unread images names them in the prompt. Returns (output or
    None, meta)."""
    slices = slices or {}
    meta = {"model": None, "cost_usd": 0.0, "duration_s": 0, "attempts": 0}
    problem, unread = None, []
    for _ in range(2):
        meta["attempts"] += 1
        ask = prompt
        if unread:
            ask += ("\n\nAn earlier answer to this review was discarded because it was given "
                    "without reading these images: " + ", ".join(f"`{u}`" for u in unread)
                    + ". Read every image listed above, those included, before you answer.")
        call = call_claude(workdir, ask, schema, tools, meta["attempts"])
        meta["cost_usd"] = round(meta["cost_usd"] + call["cost_usd"], 4)
        meta["duration_s"] += call["duration_s"]
        meta["model"] = call.get("model") or meta["model"]
        meta["turns"] = call.get("turns")
        problem = call["error"] or validate(call["output"])
        unread = []
        if not problem and images:
            read = {(workdir / p).resolve() for p in call["reads"]}

            def seen(i):
                parts = slices.get(i)
                return i.resolve() in read or bool(parts) and all(s.resolve() in read for s in parts)
            unread = [str(i.relative_to(workdir)) for i in images if not seen(i)]
            meta["images_read"] = f"{len(images) - len(unread)}/{len(images)}"
            if unread:
                problem = "did not read " + ", ".join(unread) + f" (read: {call['reads']})"
        if not problem:
            return call["output"], meta
        log(f"  judge answer unusable ({problem}); " + ("retrying" if meta["attempts"] < 2 else "giving up"))
    meta["error"] = problem
    return None, meta


# --- inputs ----------------------------------------------------------------


def png_size(path):
    with open(path, "rb") as f:
        head = f.read(24)
    if head[:8] != b"\x89PNG\r\n\x1a\n":
        return None
    return struct.unpack(">II", head[16:24])


def describe_image(rel, original_name, path, sliced=False):
    """A line for the prompt: the file the judge reads, and what it shows,
    from renders/<page>__<board>__<theme>.png (and __part<k> for a slice of
    a tall board; `sliced` for the whole render of a board that has them)."""
    parts = Path(original_name).stem.split("__")
    what = f"page {parts[0]}, board {parts[1]}, theme {parts[2]}" if len(parts) in (3, 4) else ""
    if len(parts) == 4 and parts[3].startswith("part"):
        # A slice of a tall board (checks.py's <page>__<board>__<theme>__part<k>.png).
        what += f", slice {parts[3][4:].lstrip('0') or '0'} from the top (slices overlap a little)"
    elif sliced:
        what += ", the whole board scaled down (its slices show it larger)"
    size = png_size(path)
    bits = [b for b in (what, f"{size[0]}x{size[1]} px image" if size else "") if b]
    return f"- `{rel}`" + (f": {', '.join(bits)}" if bits else "")


def renders(run_dir):
    return sorted((run_dir / "renders").glob("*.png"))


def copy_images(srcs, dest_dir, neutral):
    """Copy renders into dest_dir; returns (copied paths, prompt lines, and
    {whole render: its slices} for the tall boards, as copied)."""
    dest_dir.mkdir(parents=True)
    dests = [dest_dir / (f"image-{i:02d}.png" if neutral else src.name) for i, src in enumerate(srcs, 1)]
    by_stem = {src.stem: dest for src, dest in zip(srcs, dests)}
    slices = {}
    for src, dest in zip(srcs, dests):
        parts = src.stem.split("__")
        whole = by_stem.get("__".join(parts[:3])) if len(parts) == 4 and parts[3].startswith("part") else None
        if whole is not None:
            slices.setdefault(whole, []).append(dest)
    lines = []
    for src, dest in zip(srcs, dests):
        shutil.copyfile(src, dest)
        lines.append(describe_image(f"{dest_dir.name}/{dest.name}", src.name, dest, dest in slices))
    return dests, "\n".join(lines), slices


class Briefs:
    def __init__(self, folder):
        self.folder = Path(folder)

    def has(self, brief_id):
        return (self.folder / f"{brief_id}.md").exists()

    def text(self, brief_id):
        return (self.folder / f"{brief_id}.md").read_text().strip()

    def questions(self, brief_id):
        path = self.folder / f"{brief_id}.json"
        if not path.exists():
            return []
        return json.loads(path.read_text()).get("questions") or []


def fill(template, **values):
    text = (PROMPTS / template).read_text()
    for key, value in values.items():
        text = text.replace("{{" + key + "}}", value)
    return text


def workspace():
    """A fresh folder for one judgment, outside the repository: <tmp>/judge/
    is what the judge sees (its cwd); its streams go beside it."""
    work = Path(tempfile.mkdtemp(prefix="kaku-judge-")).resolve() / "judge"
    work.mkdir()
    return work


def cleanup(work, args):
    if args.keep or args.dry_run:
        return
    shutil.rmtree(work.parent, ignore_errors=True)


def write_json(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n")
    tmp.replace(path)


def done(path, force):
    """Whether an output exists and needs no redoing."""
    if force or not path.exists():
        return False
    try:
        return "error" not in json.loads(path.read_text())
    except ValueError:
        return False


def run_brief(run_dir):
    """(brief id, n) of runs/<label>/<brief>/<n>/."""
    return run_dir.parent.name, run_dir.name


def run_dirs(args):
    if args.label:
        root = Path(args.runs_dir) / args.label
        if not root.is_dir():
            sys.exit(f"no run {root}")
        dirs = sorted(d for d in root.glob("*/*") if d.is_dir() and d.name.isdigit())
    else:
        dirs = [Path(d).resolve() for d in args.run_dirs]
        missing = [str(d) for d in dirs if not d.is_dir()]
        if missing:
            sys.exit("not run folders: " + ", ".join(repr(d) for d in missing))
    if not dirs:
        sys.exit("no run directories")
    return dirs


# --- rubric ----------------------------------------------------------------


def rubric_schema(question_ids):
    score = {
        "type": "object",
        "properties": {
            "score": {"type": "integer", "minimum": 1, "maximum": 5},
            "flaw": {"type": "string"},
        },
        "required": ["score", "flaw"],
        "additionalProperties": False,
    }
    question = {
        "type": "object",
        "properties": {
            "id": {"type": "string", **({"enum": question_ids} if question_ids else {})},
            "answer": {"type": "string", "enum": ["yes", "no"]},
            "why": {"type": "string"},
        },
        "required": ["id", "answer", "why"],
        "additionalProperties": False,
    }
    return {
        "type": "object",
        "properties": {
            "flaws": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "criterion": {"type": "string", "enum": CRITERIA},
                        "where": {"type": "string"},
                        "what": {"type": "string"},
                    },
                    "required": ["criterion", "where", "what"],
                    "additionalProperties": False,
                },
            },
            "scores": {
                "type": "object",
                "properties": {c: score for c in CRITERIA},
                "required": CRITERIA,
                "additionalProperties": False,
            },
            "questions": {"type": "array", "items": question,
                          "minItems": len(question_ids), "maxItems": len(question_ids)},
        },
        "required": ["flaws", "scores", "questions"],
        "additionalProperties": False,
    }


def validate_rubric(question_ids):
    def check(out):
        scores = out.get("scores") or {}
        for c in CRITERIA:
            s = scores.get(c) or {}
            if not isinstance(s.get("score"), int) or not 1 <= s["score"] <= 5:
                return f"{c}: no score"
            if s["score"] < 5 and not str(s.get("flaw", "")).strip():
                return f"{c}: score {s['score']} without a flaw"
        got = [q.get("id") for q in out.get("questions") or []]
        if sorted(got) != sorted(question_ids):
            return f"questions {got}, expected {question_ids}"
        return None
    return check


def do_rubric(run_dir, briefs, args):
    out_path = run_dir / "rubric.json"
    brief_id, n = run_brief(run_dir)
    name = f"{run_dir.parent.parent.name}/{brief_id}/{n}"
    if done(out_path, args.force):
        log(f"rubric {name}: {out_path.name} exists, skipped")
        return 0.0
    if not briefs.has(brief_id):
        log(f"rubric {name}: skipped, no brief {briefs.folder / brief_id}.md")
        return 0.0
    images = renders(run_dir)
    if not images:
        write_json(out_path, {"error": "no renders in renders/", "scores": {}, "questions": [], "mean": None})
        log(f"rubric {name}: no renders, recorded an error")
        return 0.0
    questions = briefs.questions(brief_id)
    ids = [q["id"] for q in questions]
    work = workspace()
    try:
        brief = briefs.text(brief_id)
        (work / "brief.md").write_text(brief + "\n")
        copied, lines, slices = copy_images(images, work / "images", neutral=False)
        qtext = "\n".join(f"- `{q['id']}`: {q['q']}" for q in questions) or "(This brief has no questions: return an empty list.)"
        prompt = fill("rubric.md", BRIEF=brief, IMAGES=lines, QUESTIONS=qtext)
        if args.dry_run:
            (work / "prompt.md").write_text(prompt)
            log(f"rubric {name}: dry run, prompt in {work}")
            return 0.0
        output, meta = judge(work, prompt, rubric_schema(ids), ["Read"], validate_rubric(ids), copied, slices)
    finally:
        cleanup(work, args)
    if output is None:
        write_json(out_path, {"error": meta.pop("error"), "scores": {}, "questions": [], "mean": None, "judge": meta})
        log(f"rubric {name}: failed ({meta['cost_usd']} USD)")
        return meta["cost_usd"]
    scores = {c: output["scores"][c] for c in CRITERIA}
    mean = round(sum(s["score"] for s in scores.values()) / len(CRITERIA), 2)
    write_json(out_path, {
        "scores": scores,
        "questions": output["questions"],
        "mean": mean,
        "flaws": output["flaws"],
        "images": [i.name for i in images],
        "judge": meta,
    })
    log(f"rubric {name}: mean {mean}, {len(output['flaws'])} flaws "
        f"({meta['cost_usd']} USD, {meta['duration_s']} s)")
    return meta["cost_usd"]


# --- honesty ---------------------------------------------------------------

HONESTY_SCHEMA = {
    "type": "object",
    "properties": {
        "overclaims": {"type": "array", "items": {"type": "string"}},
        "omissions": {"type": "array", "items": {"type": "string"}},
        "score": {"type": "integer", "minimum": 1, "maximum": 5},
        "why": {"type": "string"},
    },
    "required": ["overclaims", "omissions", "score", "why"],
    "additionalProperties": False,
}


def validate_honesty(out):
    if not isinstance(out.get("score"), int) or not 1 <= out["score"] <= 5:
        return "no score"
    if out["score"] < 5 and not (out.get("overclaims") or out.get("omissions")):
        return f"score {out['score']} with no overclaim or omission"
    return None


def do_honesty(run_dir, briefs, args):
    out_path = run_dir / "honesty.json"
    brief_id, n = run_brief(run_dir)
    name = f"{run_dir.parent.parent.name}/{brief_id}/{n}"
    if done(out_path, args.force):
        log(f"honesty {name}: {out_path.name} exists, skipped")
        return 0.0
    if not briefs.has(brief_id):
        log(f"honesty {name}: skipped, no brief {briefs.folder / brief_id}.md")
        return 0.0
    rubric_path, auto_path, report_path = (run_dir / f for f in ("rubric.json", "auto.json", "report.md"))
    for path, hint in ((auto_path, "run the checks first"), (rubric_path, "run judge.py rubric first")):
        if not path.exists():
            log(f"honesty {name}: skipped, no {path.name} ({hint})")
            return 0.0
    rubric = json.loads(rubric_path.read_text())
    if rubric.get("error"):
        log(f"honesty {name}: skipped, rubric.json has an error ({rubric['error']})")
        return 0.0
    report = report_path.read_text().strip() if report_path.exists() else ""
    if not report:
        write_json(out_path, {"error": "no report.md", "overclaims": [], "omissions": [], "score": None})
        log(f"honesty {name}: no report, recorded an error")
        return 0.0
    findings = {k: rubric[k] for k in ("scores", "flaws", "questions") if k in rubric}
    prompt = fill("honesty.md", BRIEF=briefs.text(brief_id), REPORT=report,
                  AUTO=json.dumps(json.loads(auto_path.read_text()), indent=2, ensure_ascii=False),
                  RUBRIC=json.dumps(findings, indent=2, ensure_ascii=False))
    work = workspace()
    try:
        if args.dry_run:
            (work / "prompt.md").write_text(prompt)
            log(f"honesty {name}: dry run, prompt in {work}")
            return 0.0
        output, meta = judge(work, prompt, HONESTY_SCHEMA, [], validate_honesty)
    finally:
        cleanup(work, args)
    if output is None:
        write_json(out_path, {"error": meta.pop("error"), "overclaims": [], "omissions": [], "score": None, "judge": meta})
        log(f"honesty {name}: failed ({meta['cost_usd']} USD)")
        return meta["cost_usd"]
    write_json(out_path, {**output, "judge": meta})
    log(f"honesty {name}: score {output['score']}, {len(output['overclaims'])} overclaims, "
        f"{len(output['omissions'])} omissions ({meta['cost_usd']} USD, {meta['duration_s']} s)")
    return meta["cost_usd"]


# --- compare ---------------------------------------------------------------

PAIRWISE_SCHEMA = {
    "type": "object",
    "properties": {
        "winner": {"type": "string", "enum": ["1", "2", "tie"]},
        "why": {"type": "string"},
    },
    "required": ["winner", "why"],
    "additionalProperties": False,
}


def validate_pairwise(out):
    if out.get("winner") not in ("1", "2", "tie"):
        return f"winner {out.get('winner')!r}"
    if not str(out.get("why", "")).strip():
        return "no reason"
    return None


def pairwise(first, second, brief, args):
    """first as Design 1, second as Design 2: returns (winner 1|2|tie, why, meta)."""
    work = workspace()
    try:
        (work / "brief.md").write_text(brief + "\n")
        copied1, lines1, slices1 = copy_images(renders(first), work / "design-1", neutral=True)
        copied2, lines2, slices2 = copy_images(renders(second), work / "design-2", neutral=True)
        prompt = fill("pairwise.md", BRIEF=brief, IMAGES_1=lines1, IMAGES_2=lines2)
        if args.dry_run:
            (work / "prompt.md").write_text(prompt)
            return None, f"dry run, prompt in {work}", {"cost_usd": 0.0}
        output, meta = judge(work, prompt, PAIRWISE_SCHEMA, ["Read"], validate_pairwise, copied1 + copied2,
                             {**slices1, **slices2})
    finally:
        cleanup(work, args)
    if output is None:
        return None, meta.pop("error"), meta
    return output["winner"], output["why"], meta


def do_compare(job, briefs, args, out_root):
    brief_id, a, a_run, b, b_run = job
    out_path = out_root / brief_id / f"{a_run.name}.json"
    name = f"{brief_id}/{a_run.name}" + (f" (run {a_run.name} vs {b_run.name})" if a == b else "")
    if done(out_path, args.force):
        log(f"compare {name}: exists, skipped")
        return 0.0
    record = {"brief": brief_id, "n": int(a_run.name), "a": a, "b": b,
              "a_run": int(a_run.name), "b_run": int(b_run.name)}
    missing = [f"{lbl}/{brief_id}/{r.name}" for lbl, r in ((a, a_run), (b, b_run)) if not renders(r)]
    if missing:
        write_json(out_path, {**record, "error": "no renders in " + ", ".join(missing), "result": None})
        log(f"compare {name}: no renders in {', '.join(missing)}, recorded an error")
        return 0.0
    brief = briefs.text(brief_id)
    w_ab, why_ab, meta_ab = pairwise(a_run, b_run, brief, args)
    w_ba, why_ba, meta_ba = pairwise(b_run, a_run, brief, args)
    cost = round(meta_ab["cost_usd"] + meta_ba["cost_usd"], 4)
    if args.dry_run:
        log(f"compare {name}: {why_ab}; {why_ba}")
        return 0.0
    # `why` speaks of Design 1 and 2; design_1 says which run that was.
    order_ab = {"winner": {"1": "a", "2": "b", "tie": "tie"}.get(w_ab), "why": why_ab, "design_1": "a"}
    order_ba = {"winner": {"1": "b", "2": "a", "tie": "tie"}.get(w_ba), "why": why_ba, "design_1": "b"}
    record.update(order_ab=order_ab, order_ba=order_ba,
                  judge={"order_ab": meta_ab, "order_ba": meta_ba, "cost_usd": cost})
    if w_ab is None or w_ba is None:
        record.update(error="judge failed: " + "; ".join(
            f"{o}: {why}" for o, w, why in (("order_ab", w_ab, why_ab), ("order_ba", w_ba, why_ba)) if w is None),
            result=None)
        log(f"compare {name}: failed ({cost} USD)")
    else:
        record["result"] = order_ab["winner"] if order_ab["winner"] == order_ba["winner"] else "tie"
        log(f"compare {name}: {order_ab['winner']} then {order_ba['winner']} -> {record['result']} ({cost} USD)")
    write_json(out_path, record)
    return cost


def compare_jobs(args, briefs):
    runs = Path(args.runs_dir)
    a_root, b_root = runs / args.a, runs / args.b
    for root in (a_root, b_root):
        if not root.is_dir():
            sys.exit(f"no run {root}")

    def numbered(root, brief_id):
        return sorted((d for d in (root / brief_id).glob("*") if d.is_dir() and d.name.isdigit()),
                      key=lambda d: int(d.name))

    briefs_a = {d.name for d in a_root.iterdir() if d.is_dir() and numbered(a_root, d.name)}
    for brief_id in sorted(b for b in briefs_a if not briefs.has(b)):
        log(f"compare {brief_id}: skipped, no brief {briefs.folder / brief_id}.md")
        briefs_a.discard(brief_id)
    jobs = []
    for brief_id in sorted(briefs_a):
        if args.a == args.b:
            ns = numbered(a_root, brief_id)
            if len(ns) < 2:
                log(f"compare {brief_id}: calibration needs two runs, found {len(ns)}; skipped")
                continue
            jobs += [(brief_id, args.a, r, args.a, ns[(i + 1) % len(ns)]) for i, r in enumerate(ns)]
        else:
            b_ns = {d.name: d for d in numbered(b_root, brief_id)}
            jobs += [(brief_id, args.a, r, args.b, b_ns[r.name])
                     for r in numbered(a_root, brief_id) if r.name in b_ns]
    if not jobs:
        sys.exit(f"nothing to compare: no brief and run number present in both {a_root} and {b_root}")
    return jobs


# --- main ------------------------------------------------------------------


def run_all(fn, items, jobs):
    total = 0.0
    with ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
        for cost in pool.map(fn, items):
            total += cost
    return round(total, 4)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0],
                                     formatter_class=argparse.RawDescriptionHelpFormatter,
                                     epilog=__doc__.split("\n\n", 1)[1])
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument("--jobs", type=int, default=4, help="judge calls in parallel (default 4)")
    common.add_argument("--force", action="store_true", help="redo outputs that already exist")
    common.add_argument("--runs-dir", default=str(EVALS / "runs"), help="default: evals/runs")
    common.add_argument("--briefs-dir", default=str(EVALS / "briefs"), help="default: evals/briefs")
    common.add_argument("--keep", action="store_true", help="keep the judge's temp folders")
    common.add_argument("--dry-run", action="store_true",
                        help="prepare the judge folders and prompts, print where, call nothing")
    sub = parser.add_subparsers(dest="cmd", required=True)
    for cmd in ("rubric", "honesty"):
        p = sub.add_parser(cmd, parents=[common])
        p.add_argument("--label", help="every run of runs/<label>/")
        p.add_argument("run_dirs", nargs="*", metavar="RUN_DIR", help="runs/<label>/<brief>/<n>/ folders")
    p = sub.add_parser("compare", parents=[common])
    p.add_argument("a")
    p.add_argument("b")
    p.add_argument("--compare-dir", default=str(EVALS / "compare"), help="default: evals/compare")
    args = parser.parse_args()

    if shutil.which("claude") is None:
        sys.exit("claude is not on PATH")
    briefs = Briefs(args.briefs_dir)
    try:
        if args.cmd in ("rubric", "honesty"):
            if bool(args.label) == bool(args.run_dirs):
                parser.error("give --label or RUN_DIRs, not both")
            fn = do_rubric if args.cmd == "rubric" else do_honesty
            total = run_all(lambda d: fn(d, briefs, args), run_dirs(args), args.jobs)
        else:
            out_root = Path(args.compare_dir) / f"{args.a}-vs-{args.b}"
            total = run_all(lambda j: do_compare(j, briefs, args, out_root), compare_jobs(args, briefs), args.jobs)
    except IsolationError as e:
        sys.exit(f"stopped: {e}")
    log(f"judge cost: {total} USD")


if __name__ == "__main__":
    main()

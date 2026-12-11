#!/usr/bin/env python3
"""Makes everything else in this folder from frames.kaku:

  frames/NN.png     each frame
  storyboard.kaku   the sheets: frames, narration, motion and times
  storyboard-*.png  the sheets, drawn
  narration.json    what voice.py reads
  script.md         the script, scene by scene
"""
import json, pathlib, re, subprocess

HERE = pathlib.Path(__file__).resolve().parent
LAST = 13.5  # seconds: the last frame goes nowhere, so it has no after=
src = (HERE / "frames.kaku").read_text().split("\npage Components")[0]


def unquote(s):
    return s.replace('\\"', '"')


def quote(s):
    return '"' + s.replace('"', '\\"') + '"'


def clock(t):
    return f"{int(t) // 60}:{int(t) % 60:02d}"


scenes, now = [], 0.0
for part in re.split(r"^# ---- ", src, flags=re.M)[1:]:
    title = part.split("\n", 1)[0]
    number, name = title.split(". ")
    scene = {"number": number, "name": name, "why": re.search(r"^# Why: (.*)", part, re.M)[1], "start": now, "frames": []}
    for board in re.split(r"^(?=board )", part, flags=re.M)[1:]:
        voice, motion = (unquote(n) for n in re.findall(r'^  note "(.*)"$', board, re.M)[:2])
        after = re.search(r"^  on after=([\d.]+)s", board, re.M)
        seconds = float(after[1]) if after else LAST
        scene["frames"].append({"id": re.match(r'board "(\d\d)"', board)[1], "voice": voice,
                                "motion": motion.removeprefix("Motion: "), "start": now, "seconds": seconds})
        now += seconds
    scene["end"] = now
    scenes.append(scene)

(HERE / "frames").mkdir(exist_ok=True)
for old in (HERE / "frames").glob("*.png"):
    old.unlink()
for s in scenes:
    for f in s["frames"]:
        subprocess.run(["kaku", "frames.kaku", "-n", f["id"], "-e", f"frames/{f['id']}.png"], cwd=HERE, check=True, capture_output=True)

clips = [{"id": f"{s['number']}-{s['name'].lower().replace(' ', '-')}", "text": " ".join(f["voice"] for f in s["frames"])} for s in scenes]
(HERE / "narration.json").write_text("[\n" + ",\n".join("  " + json.dumps(c, ensure_ascii=False) for c in clips) + "\n]\n")

md = [f"# Draw it before you build it\n\nThe film's script, {clock(now)} long. Made from `frames.kaku` by `build.py`: change it there.\n"]
for s in scenes:
    md.append(f"## {s['number']}. {s['name']} ({clock(s['start'])}–{clock(s['end'])})\n\n*{s['why']}*\n")
    md.append("| Frame | Voice | Picture |\n|---|---|---|")
    md += [f"| {f['id']} | {f['voice']} | {f['motion']} |" for f in s["frames"]]
    md.append("")
(HERE / "script.md").write_text("\n".join(md))

out = ["""# The storyboard, on two sheets. Made from frames.kaku by build.py: change it there.
# Each scene is a row: its name and purpose in a 296 column, then its frames,
# 591 wide, with the voice in bold and the motion under it.
file "kaku film storyboard sheets"

palette paper=#FBF7EF night=#17171C seal=#B02A22 muted=#5E584E border=#D9CEB9
style sheet font=Newsreader size=72 weight=500 lh=1.2 ls=-1.5 night
style scene font=Newsreader size=46 weight=500 lh=1.2 ls=-0.8 night
style why font="Instrument Sans" size=24 weight=400 lh=1.45 muted
style time font="JetBrains Mono" size=22 weight=500 lh=1.4 seal
style voice font="Instrument Sans" size=26 weight=600 lh=1.4 night
style motion font="Instrument Sans" size=23 weight=400 lh=1.45 muted
"""]
half = [scenes[:4], scenes[4:]]
for i, group in enumerate(half, 1):
    out.append(f'board "Sheet {i}" w=2996 h=hug paper layout=column gap=72 padding=96')
    out.append(f'  text Title "Draw it before you build it: storyboard, {i} of 2" style=sheet')
    for s in group:
        out.append(f'  rect "Rule {s["number"]}" w=fill h=2 border')
        out.append(f'  board "Scene {s["number"]}" w=fill h=hug none layout=row gap=36')
        out.append("    board About w=296 h=hug none layout=column gap=12")
        out.append(f'      text Time "{clock(s["start"])}–{clock(s["end"])}" style=time')
        out.append(f'      text Name {quote(s["number"] + ". " + s["name"])} style=scene w=fill')
        out.append(f'      text Why {quote(s["why"])} style=why w=fill')
        out.append("    board Frames w=fill h=hug none layout=grid cols=4 gap=48,36")
        for f in s["frames"]:
            out.append(f'      board "Frame {f["id"]}" w=fill h=hug none layout=column gap=14')
            out.append(f'        image Picture w=591 h=332 "frames/{f["id"]}.png" r=10 stroke=border/2')
            out.append(f'        text Time "{f["id"]}  ·  {clock(f["start"])}  ·  {f["seconds"]:g} s" style=time')
            out.append(f'        text Voice {quote(f["voice"])} style=voice w=fill')
            out.append(f'        text Motion {quote(f["motion"])} style=motion w=fill')
    out.append("")
(HERE / "storyboard.kaku").write_text("\n".join(out))
# What matters here is errors and warnings: the text is what it is.
print(subprocess.run(["kaku", "lint", "storyboard.kaku"], cwd=HERE, capture_output=True, text=True).stdout.strip()[-1500:])
for i in (1, 2):
    subprocess.run(["kaku", "storyboard.kaku", "-n", f"Sheet {i}", "-e", f"storyboard-{i}.png"], cwd=HERE, check=True, capture_output=True)
print(f"{sum(len(s['frames']) for s in scenes)} frames, {clock(now)}")

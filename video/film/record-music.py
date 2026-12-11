#!/usr/bin/env python3
"""Makes the film's music with ElevenLabs: python3 video/film/record-music.py NAME

Writes music/NAME.mp3: an instrumental as long as the film, whose parts start
where the film's do. Each run uses credits and gives different music.
"""
import json, pathlib, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from voice import call  # noqa: E402

times = [line.split() for line in subprocess.run(["node", "render.cjs", "times"], cwd=HERE, capture_output=True, text=True, check=True).stdout.splitlines()]
start = {name: float(a) for name, a, _ in times}
end = float(times[-1][2])
PARTS = [
    ("The problem", "1-the-problem", ["sparse single felt piano notes", "open and a little unresolved", "no percussion"]),
    ("The idea", "2-the-idea", ["warm soft piano chords arrive", "gentle hopeful lift", "soft sustained pad"]),
    ("The app", "3-the-app", ["light plucked marimba pattern", "soft brushed pulse", "steady and calm"]),
    ("Adjust", "5-adjust", ["same pattern, slightly brighter", "soft upright bass", "playful but restrained"]),
    ("Build", "7-build", ["warm and confident", "fuller pad", "still quiet"]),
    ("Close", "8-close", ["pulse drops away", "warm piano resolves to the home chord", "long gentle ending"]),
]
at = [start[p[1]] for p in PARTS] + [end]
plan = {
    "positive_global_styles": ["minimal", "warm", "quiet background music under a narrator", "felt piano", "soft marimba", "instrumental", "84 bpm", "major key", "intimate, dry, close"],
    "negative_global_styles": ["vocals", "choir", "lead melody", "loud drums", "big drops", "risers", "corporate ukulele", "claps", "whistling", "distortion", "epic"],
    "sections": [{"section_name": name, "positive_local_styles": styles, "negative_local_styles": ["vocals", "sudden loud hits"],
                  "duration_ms": round((b - a) * 1000), "lines": []} for (name, _, styles), a, b in zip(PARTS, at, at[1:])],
}
audio = call("/v1/music?output_format=mp3_44100_128", {"composition_plan": plan, "model_id": "music_v1"})
(HERE / "music" / f"{sys.argv[1]}.mp3").write_bytes(audio)
print(len(audio), "bytes")

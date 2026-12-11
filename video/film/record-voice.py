#!/usr/bin/env python3
"""Records the film's narration with ElevenLabs, with the time of each letter.

  python3 video/film/record-voice.py            # the clips that are missing or whose text changed
  python3 video/film/record-voice.py 4-ask      # this one again

Reads ../storyboard/narration.json; writes voice/ID.mp3 and voice/ID.json.
"""
import base64, json, pathlib, sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from voice import call  # noqa: E402  (../voice.py: the key and the request)

RIVER = "SAz9YHcvj6GT2YYXdXww"
clips = json.loads((HERE.parent / "storyboard/narration.json").read_text())
for i, c in enumerate(clips):
    meta = HERE / "voice" / f"{c['id']}.json"
    if c["id"] not in sys.argv[1:] and meta.exists() and json.loads(meta.read_text())["text"] == c["text"]:
        continue
    if sys.argv[1:] and c["id"] not in sys.argv[1:]:
        continue
    body = {"text": c["text"], "model_id": "eleven_multilingual_v2",
            "voice_settings": {"stability": 0.5, "similarity_boost": 0.75, "style": 0.0, "use_speaker_boost": True}}
    # The text around a clip keeps the voice's tone the same from one to the next.
    if i:
        body["previous_text"] = clips[i - 1]["text"]
    if i + 1 < len(clips):
        body["next_text"] = clips[i + 1]["text"]
    r = json.loads(call(f"/v1/text-to-speech/{RIVER}/with-timestamps?output_format=mp3_44100_128", body))
    (HERE / "voice" / f"{c['id']}.mp3").write_bytes(base64.b64decode(r["audio_base64"]))
    a = r["alignment"]
    assert "".join(a["characters"]) == c["text"], c["id"]
    meta.write_text(json.dumps({"id": c["id"], "text": c["text"], "starts": a["character_start_times_seconds"], "ends": a["character_end_times_seconds"]}))
    print(f"{a['character_end_times_seconds'][-1]:5.1f} s  {c['id']}")

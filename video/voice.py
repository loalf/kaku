#!/usr/bin/env python3
"""Turns narration.json into one audio file per clip, in video/audio/.

  python3 video/voice.py --draft            # macOS voice, offline, for timing
  python3 video/voice.py --voices           # your ElevenLabs voices and their ids
  python3 video/voice.py --voice ID         # every clip, with ElevenLabs
  python3 video/voice.py --voice ID 3-check # only this clip, after a rewrite

ElevenLabs reads its key from ELEVENLABS_API_KEY, or video/.env.local. Each clip uses credits.
Needs ffprobe (and ffmpeg for --draft).
"""
import argparse, json, os, pathlib, subprocess, sys, urllib.error, urllib.request

HERE = pathlib.Path(__file__).resolve().parent
API = "https://api.elevenlabs.io"


def key_from_file():
    try:
        lines = (HERE / ".env.local").read_text().splitlines()
    except FileNotFoundError:
        return None
    for line in lines:
        name, _, value = line.strip().removeprefix("export ").partition("=")
        if name.strip() == "ELEVENLABS_API_KEY":
            return value.strip().strip("\"'")
    return None


def call(path, body=None):
    key = os.environ.get("ELEVENLABS_API_KEY") or key_from_file()
    if not key:
        sys.exit("ELEVENLABS_API_KEY is not set, nor in video/.env.local")
    request = urllib.request.Request(
        API + path,
        data=json.dumps(body).encode() if body else None,
        headers={"xi-api-key": key, "Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(request, timeout=120) as response:
            return response.read()
    except urllib.error.HTTPError as e:
        sys.exit(f"ElevenLabs answered {e.code}: {e.read().decode(errors='replace')[:400]}")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("clips", nargs="*", help="clip ids (default: all)")
    p.add_argument("--draft", action="store_true")
    p.add_argument("--voices", action="store_true")
    p.add_argument("--voice", metavar="ID")
    p.add_argument("--script", metavar="DIR", default=str(HERE), help="the folder with narration.json; the audio goes there too")
    p.add_argument("--out", metavar="NAME", help="the audio's folder name (default: draft or elevenlabs)")
    p.add_argument("--model", default="eleven_multilingual_v2")
    p.add_argument("--say-kaku", metavar="SPELLING", help='spell "kaku" this way for the voice, e.g. kah-koo')
    a = p.parse_args()

    if a.voices:
        for v in json.loads(call("/v1/voices"))["voices"]:
            labels = ", ".join(str(x) for x in (v.get("labels") or {}).values())
            print(f"{v['voice_id']}  {v['name']}  ({labels})")
        return
    if not a.draft and not a.voice:
        p.error("pass --draft, --voices or --voice ID")

    script = pathlib.Path(a.script).resolve()
    clips = json.loads((script / "narration.json").read_text())
    unknown = set(a.clips) - {c["id"] for c in clips}
    if unknown:
        p.error("no such clip: " + ", ".join(sorted(unknown)))
    out = script / "audio" / (a.out or ("draft" if a.draft else "elevenlabs"))
    out.mkdir(parents=True, exist_ok=True)
    total = 0.0
    for c in clips:
        if a.clips and c["id"] not in a.clips:
            continue
        text = c["text"].replace("kaku", a.say_kaku) if a.say_kaku else c["text"]
        target = out / (c["id"] + ".mp3")
        if a.draft:
            aiff = target.with_suffix(".aiff")
            subprocess.run(["say", "-r", "165", "-o", str(aiff), text], check=True)
            subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-i", str(aiff), str(target)], check=True)
            aiff.unlink()
        else:
            target.write_bytes(call(f"/v1/text-to-speech/{a.voice}?output_format=mp3_44100_128",
                                    {"text": text, "model_id": a.model}))
        seconds = float(subprocess.check_output(
            ["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(target)]))
        total += seconds
        print(f"{seconds:5.1f} s  {target.relative_to(HERE.parent)}")
    print(f"{total:5.1f} s  in all")


if __name__ == "__main__":
    main()

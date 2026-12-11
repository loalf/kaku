# The film

The 2:33 film on the website (`site/film/`), and its cut for X. The
storyboard is drawn with kaku; the film is that storyboard animated in a web
page, with real footage of VS Code, Claude Code and the page it built, and
filmed frame by frame in Chrome.

It needs kaku, ffmpeg, Node, Google Chrome and `html2kaku/node_modules`
(`npm install` there), which has Playwright.

## Making it

```sh
python3 video/storyboard/build.py        # frames.kaku → script, narration, sheets
node video/film/capture.cjs              # the footage, in film/footage/ (once)
node video/film/render.cjs               # film/kaku.mp4 and kaku.srt
node video/film/render.cjs --cut x       # film/kaku-x.mp4: under 2:20, captions in the picture
```

`render.cjs --fps 15` is a quicker look, and `render.cjs at 12 13.5` draws
only those seconds, into `film/work/`. `node video/film/see-sound.cjs` draws
the sound as a waveform with the words and the cuts on it, to check by eye
that no word is cut off.

For the website, encode it smaller and draw the poster:

```sh
ffmpeg -i video/film/kaku.mp4 -c:v libx264 -preset slow -crf 26 -c:a copy -sn -movflags +faststart site/film/kaku.mp4
kaku site/design/film.kaku -e site/film/poster.jpg
```

## What is where

- `storyboard/frames.kaku` is the source of truth: every frame, with the
  narration and the motion in its notes. Change the film there first.
  `card.kaku` is the end card; `shots/` the pictures the frames use.
- `film/film.js` draws the film at any second (`seek(t)`); `timing.js` says
  when each scene starts and how long each pause is, for both cuts;
  `voices.cjs` finds where the recordings can be cut for those pauses.
- `film/voice/` is the narration (ElevenLabs, River's voice, with the time
  of each letter) and `film/music/` the music. Recording them again uses
  credits and gives a different take: `film/record-voice.py`,
  `film/record-music.py`. Both read the key from `ELEVENLABS_API_KEY` or
  `video/.env.local`, which is never committed.
- `demo/` is the Habits app's drawing before and after the film's changes.
  `film/session/` is the real Claude Code session that designed the weekly
  screen (`film/record-session.py` records it again), and `film/page/` the
  sign-in page Claude built from the drawing.
- `film/footage/` isn't committed (130 MB): `capture.cjs` makes it again
  from the above, with the kaku extension installed in VS Code. The terminal
  frames come out the same; the VS Code ones look like the VS Code you have.

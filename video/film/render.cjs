// Makes the film.
//   node render.cjs              kaku.mp4 and kaku.srt, at 60 pictures a second
//   node render.cjs --fps 15     a quicker look at it
//   node render.cjs at 12 13.5   only the pictures at those seconds, in work/
//   node render.cjs sound        only the sound: work/sound.wav (and work/voice.wav, without music)
//   node render.cjs remix        the sound again, in the film that is there
//   --cut x                      (with any of them) the cut for X: kaku-x.mp4, under
//                                2:20, with the captions in the picture
// Needs kaku, Chrome and ffmpeg. The picture is film.js, the times timing.js.
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync, spawn } = require('node:child_process');
const ROOT = path.resolve(__dirname, '../..');
const { chromium } = require(path.join(ROOT, 'html2kaku/node_modules/playwright-core'));
const timing = require('./timing.js');
const WORK = path.join(__dirname, 'work');
const BOARD = path.join(ROOT, 'video/storyboard');
const run = (cmd, args) => execFileSync(cmd, args, { stdio: ['ignore', 'pipe', 'inherit'], maxBuffer: 1e9 });
const ff = (...args) => run('ffmpeg', ['-y', '-loglevel', 'error', ...args]);

const argv = process.argv.slice(2);
const CUT = argv.includes('--cut') ? argv.splice(argv.indexOf('--cut'), 2)[1] : 'film';
const NAME = CUT === 'film' ? 'kaku' : `kaku-${CUT}`;
const BURN = CUT !== 'film'; // captions in the picture: X plays videos without sound
const voices = require('./voices.cjs')();
const { scenes, length } = timing(voices, CUT);

function drawings() {
  fs.mkdirSync(WORK, { recursive: true });
  const frames = {};
  const draw = (id, file, board) => {
    const out = path.join(WORK, id);
    if (!fs.existsSync(`${out}.svg`) || fs.statSync(`${out}.svg`).mtimeMs < fs.statSync(file).mtimeMs) {
      run('kaku', [file, '-n', board, '-e', `${out}.svg`, '--outline-text', '--layers', `${out}.json`]);
    }
    frames[id] = { svg: fs.readFileSync(`${out}.svg`, 'utf8').replace(/^<\?xml.*?\?>/, ''), layers: JSON.parse(fs.readFileSync(`${out}.json`)).layers };
  };
  for (let i = 1; i <= 23; i++) { const id = String(i).padStart(2, '0'); draw(id, `${BOARD}/frames.kaku`, id); }
  draw('card', `${BOARD}/card.kaku`, 'Card');
  // The captions' font, from kaku's font cache (the frames above use it).
  const caption = `${WORK}/instrument-sans-600.ttf`;
  if (!fs.existsSync(caption)) {
    const home = os.homedir(), cache = process.platform === 'darwin' ? `${home}/Library/Caches` : process.env.XDG_CACHE_HOME || `${home}/.cache`;
    fs.copyFileSync(`${cache}/kaku/fonts/instrument-sans-600.ttf`, caption);
  }
  draw('week', `${ROOT}/video/demo/after.kaku`, 'Last week');
  if (!fs.existsSync(`${WORK}/green-sign-in.png`)) run('kaku', [`${ROOT}/video/demo/after.kaku`, '-n', 'Sign in', '-s', '2', '-e', `${WORK}/green-sign-in.png`]);
  return frames;
}

async function open(browser, frames) {
  const page = await (await browser.newContext({ viewport: { width: 1920, height: 1080 }, deviceScaleFactor: 1 })).newPage();
  page.on('pageerror', (e) => { console.error(e); process.exit(1); });
  await page.goto(`file://${__dirname}/film.html`);
  const marks = JSON.parse(fs.readFileSync(`${__dirname}/footage/marks.json`));
  await page.evaluate((d) => start(d), { voices, frames, marks, cut: CUT, cues: BURN ? cues() : [] });
  const cdp = await page.context().newCDPSession(page);
  return async (t) => {
    await page.evaluate((t) => seek(t), t);
    const r = await cdp.send('Page.captureScreenshot', { format: 'png', optimizeForSpeed: true });
    return Buffer.from(r.data, 'base64');
  };
}

function sound() {
  const args = [], chain = [];
  const pieces = scenes.flatMap((s) => s.pieces.map((p) => ({ ...p, id: s.id })));
  pieces.forEach((p, i) => {
    args.push('-i', `${__dirname}/voice/${p.id}.mp3`);
    const cut = `atrim=start=${p.from}:end=${p.to},asetpts=PTS-STARTPTS`;
    // Very short fades, so that a cut in the silence can't click.
    const out = `,afade=t=out:st=${p.to - p.from - 0.02}:d=0.02`;
    chain.push(`[${i}]aresample=48000,aformat=channel_layouts=mono,${cut},afade=t=in:d=0.01${out},adelay=${Math.round(p.at * 1000)}[a${i}]`);
  });
  const mixed = `${chain.join(';')};${pieces.map((_, i) => `[a${i}]`).join('')}amix=inputs=${pieces.length}:normalize=0:duration=longest,apad,atrim=end=${length}`;
  ff(...args, '-filter_complex', `${mixed},highpass=f=60[o]`, '-map', '[o]', `${WORK}/voice.wav`);
  // Two passes, so that the level is set once and doesn't move.
  const log = require('node:child_process').spawnSync('ffmpeg', ['-hide_banner', '-i', `${WORK}/voice.wav`, '-af', 'loudnorm=I=-16:TP=-1.5:LRA=11:print_format=json', '-f', 'null', '-']).stderr.toString();
  const m = JSON.parse(log.slice(log.lastIndexOf('{'), log.lastIndexOf('}') + 1));
  ff('-i', `${WORK}/voice.wav`, '-af', `loudnorm=I=-16:TP=-1.5:LRA=11:linear=true:measured_I=${m.input_i}:measured_TP=${m.input_tp}:measured_LRA=${m.input_lra}:measured_thresh=${m.input_thresh}:offset=${m.target_offset}`, '-ar', '48000', '-ac', '2', `${WORK}/level.wav`);
  fs.renameSync(`${WORK}/level.wav`, `${WORK}/voice.wav`);
  music(pieces);
}

// The music under the voice: UNDER decibels while it speaks, BETWEEN in the
// pauses long enough to notice, against a voice at -16 LUFS.
const MUSIC = `${__dirname}/music/river.mp3`, UNDER = -32, BETWEEN = -26;
function music(pieces) {
  const rate = 1000, n = Math.ceil(length * rate), env = new Float32Array(n);
  const talk = [];
  for (const p of pieces) {
    const a = p.at - 0.3, b = p.at + p.to - p.from + 0.25;
    if (talk.length && a - talk.at(-1)[1] < 0.9) talk.at(-1)[1] = b; else talk.push([a, b]);
  }
  let db = BETWEEN;
  for (let i = 0; i < n; i++) {
    const t = i / rate, speaking = talk.some(([a, b]) => t >= a && t < b);
    db += ((speaking ? UNDER : BETWEEN) - db) * (1 - Math.exp(-1 / rate / (speaking ? 0.12 : 0.45)));
    env[i] = 10 ** ((db - BETWEEN) / 20) * Math.min(1, t / 0.8) * Math.min(1, (length - t) / 2.5);
  }
  fs.writeFileSync(`${WORK}/env.f32`, Buffer.from(env.buffer));
  // Its quiet start is brought up first, so that one level suits all of it.
  ff('-i', MUSIC, '-af', 'dynaudnorm=f=1000:g=21:p=0.5:m=4,aresample=48000', '-ac', '2', `${WORK}/flat.wav`);
  const log = require('node:child_process').spawnSync('ffmpeg', ['-hide_banner', '-i', `${WORK}/flat.wav`, '-af', 'ebur128', '-f', 'null', '-']).stderr.toString();
  const loud = Number(log.slice(log.lastIndexOf('Integrated')).match(/I:\s+(-[\d.]+)/)[1]);
  ff('-i', `${WORK}/voice.wav`, '-i', `${WORK}/flat.wav`, '-f', 'f32le', '-ar', String(rate), '-ac', '1', '-i', `${WORK}/env.f32`, '-filter_complex',
    `[2]aresample=48000,pan=stereo|c0=c0|c1=c0[e];[1]volume=${BETWEEN - loud}dB,apad[m];[m][e]amultiply,atrim=end=${length},asplit[a][b];[0][a]amix=inputs=2:normalize=0:duration=first[o]`,
    '-map', '[o]', `${WORK}/sound.wav`, '-map', '[b]', `${WORK}/music.wav`);
}

// Captions of one or two short lines, cut where the voice pauses.
function cues() {
  const all = [];
  for (const s of scenes) {
    for (const m of s.text.matchAll(/[^.?!]+[.?!]+/g)) {
      const at = m.index + m[0].search(/\S/);
      const text = m[0].trim(), bits = [];
      if (text.length <= 84) bits.push([0, text.length]);
      else {
        const half = [...text.matchAll(/[,:] /g)].map((c) => c.index + 2).sort((a, b) => Math.abs(a - text.length / 2) - Math.abs(b - text.length / 2))[0];
        bits.push([0, half], [half, text.length]);
      }
      for (const [a, b] of bits) all.push({ from: s.when(at + a), last: s.when(at + a + text.slice(a, b).trimEnd().lastIndexOf(' ') + 1), text: text.slice(a, b).trim() });
    }
  }
  const wrap = (t) => {
    if (t.length <= 42) return t;
    const cut = [...t.matchAll(/ /g)].map((m) => m.index).sort((a, b) => Math.abs(a - t.length / 2) - Math.abs(b - t.length / 2))[0];
    return `${t.slice(0, cut)}\n${t.slice(cut + 1)}`;
  };
  return all.map((c, i) => ({ from: c.from, to: Math.min(c.last + 1.3, all[i + 1] ? all[i + 1].from - 0.04 : length), text: wrap(c.text) }));
}
function captions() {
  const stamp = (t) => { const ms = Math.round(t * 1000); const f = (n, w = 2) => String(n).padStart(w, '0'); return `${f(Math.floor(ms / 3600000))}:${f(Math.floor(ms / 60000) % 60)}:${f(Math.floor(ms / 1000) % 60)},${f(ms % 1000, 3)}`; };
  fs.writeFileSync(`${__dirname}/${NAME}.srt`, cues().map((c, i) => `${i + 1}\n${stamp(c.from)} --> ${stamp(c.to)}\n${c.text}\n`).join('\n'));
}

async function film(fps) {
  const frames = drawings(), total = Math.round(length * fps), browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--force-color-profile=srgb'] });
  const jobs = Math.max(2, Math.min(6, os.cpus().length - 3)), size = Math.ceil(total / (jobs * 4)), parts = [];
  for (let a = 0; a < total; a += size) parts.push([a, Math.min(total, a + size)]);
  let done = 0;
  const left = parts.map((r, i) => [i, ...r]);
  await Promise.all(Array.from({ length: jobs }, async () => {
    const at = await open(browser, frames);
    for (let job; (job = left.shift());) {
      const [i, a, b] = job;
      const enc = spawn('ffmpeg', ['-y', '-loglevel', 'error', '-f', 'image2pipe', '-c:v', 'png', '-framerate', String(fps), '-i', '-', '-c:v', 'libx264rgb', '-qp', '0', '-preset', 'ultrafast', `${WORK}/part-${i}.mkv`], { stdio: ['pipe', 'inherit', 'inherit'] });
      const end = new Promise((r) => enc.on('close', r));
      for (let n = a; n < b; n++) {
        if (!enc.stdin.write(await at(n / fps))) await new Promise((r) => enc.stdin.once('drain', r));
        if (++done % 600 === 0) console.log(`${done} of ${total}`);
      }
      enc.stdin.end();
      if (await end) throw new Error(`part ${i} failed`);
    }
  }));
  await browser.close();
  fs.writeFileSync(`${WORK}/parts.txt`, parts.map((_, i) => `file part-${i}.mkv`).join('\n'));
  sound();
  captions();
  const subs = BURN ? [] : ['-i', `${__dirname}/${NAME}.srt`, '-map', '2:s', '-c:s', 'mov_text', '-metadata:s:s:0', 'language=eng'];
  ff('-f', 'concat', '-i', `${WORK}/parts.txt`, '-i', `${WORK}/sound.wav`, ...subs, '-map', '0:v', '-map', '1:a',
    '-vf', 'scale=out_color_matrix=bt709:out_range=tv:flags=accurate_rnd+full_chroma_int,format=yuv420p', '-c:v', 'libx264', '-preset', 'slow', '-crf', '17', '-tune', 'animation', '-profile:v', 'high',
    '-color_range', 'tv', '-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709', '-c:a', 'aac', '-b:a', '192k', '-metadata:s:a:0', 'language=eng',
    '-movflags', '+faststart', '-t', String(length), `${__dirname}/${NAME}.mp4`);
  parts.forEach((_, i) => fs.unlinkSync(`${WORK}/part-${i}.mkv`));
}

(async () => {
  const [mode, ...rest] = argv;
  if (mode === 'at') {
    const browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--force-color-profile=srgb'] });
    const at = await open(browser, drawings());
    for (const t of rest) fs.writeFileSync(`${WORK}/at-${Number(t).toFixed(2).padStart(6, '0')}.png`, await at(Number(t)));
    await browser.close();
  } else if (mode === 'sound') { fs.mkdirSync(WORK, { recursive: true }); sound(); captions(); }
  else if (mode === 'remix') {
    sound(); captions();
    const subs = BURN ? [] : ['-i', `${__dirname}/${NAME}.srt`, '-map', '2:s', '-c:s', 'mov_text', '-metadata:s:s:0', 'language=eng'];
    ff('-i', `${__dirname}/${NAME}.mp4`, '-i', `${WORK}/sound.wav`, ...subs, '-map', '0:v', '-map', '1:a', '-c:v', 'copy', '-c:a', 'aac', '-b:a', '192k',
      '-metadata:s:a:0', 'language=eng', '-movflags', '+faststart', `${WORK}/remix.mp4`);
    fs.renameSync(`${WORK}/remix.mp4`, `${__dirname}/${NAME}.mp4`);
  } else if (mode === 'times') for (const s of scenes) console.log(s.id, s.start.toFixed(2), s.end.toFixed(2));
  else await film(mode === '--fps' ? Number(rest[0]) : 60);
})().catch((e) => { console.error(e); process.exit(1); });

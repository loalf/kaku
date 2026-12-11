// Draws the film's sound, to check it by eye: node see-sound.cjs [file] [out]
// Eight seconds a row, in decibels, so that the quiet end of a word shows.
// Each word is where it is spoken; a red line is a pause added by timing.js,
// a blue one the start or end of a recording. A bar that meets a red or blue
// line while it is still tall is a word cut off.
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { chromium } = require(path.join(__dirname, '../../html2kaku/node_modules/playwright-core'));
const timing = require('./timing.js');
const [file = `${__dirname}/kaku.mp4`, out = `${__dirname}/work/sound`] = process.argv.slice(2);
const voices = require('./voices.cjs')();
const { scenes, length } = timing(voices);
const raw = execFileSync('ffmpeg', ['-loglevel', 'error', '-i', file, '-map', '0:a:0', '-ac', '1', '-ar', '16000', '-f', 's16le', '-'], { maxBuffer: 1e9 });
const pcm = new Int16Array(raw.buffer, raw.byteOffset, raw.length >> 1);
const PX = 230, SEC = 8, HOP = 16000 / PX; // pixels a second
const level = Array.from({ length: Math.floor(pcm.length / HOP) }, (_, i) => {
  let m = 1;
  for (let k = Math.floor(i * HOP); k < (i + 1) * HOP; k++) m = Math.max(m, Math.abs(pcm[k] || 0));
  return Math.max(0, 1 + (20 * Math.log10(m / 32768)) / 70);
});
const words = scenes.flatMap((s) => [...s.text.matchAll(/\S+/g)].map((m) => [s.when(m.index), m[0]]));
const cuts = scenes.flatMap((s) => s.pieces.flatMap((p, i) => [[p.at, i ? 'red' : 'blue'], [p.at + p.to - p.from, i < s.pieces.length - 1 ? 'red' : 'blue']]));
(async () => {
  const browser = await chromium.launch({ channel: 'chrome', headless: true });
  const rows = Math.ceil(length / SEC), page = await browser.newPage({ viewport: { width: PX * SEC + 60, height: 1000 } });
  for (let n = 0, from = 0; from < rows; n++, from += 7) {
    const count = Math.min(7, rows - from);
    await page.setContent(`<body style="margin:0"><canvas width="${PX * SEC + 60}" height="${count * 190}"></canvas>`);
    await page.evaluate(({ level, words, cuts, from, count, PX, SEC }) => {
      const c = document.querySelector('canvas').getContext('2d');
      c.fillStyle = '#fff'; c.fillRect(0, 0, 9999, 9999);
      for (let r = 0; r < count; r++) {
        const t0 = (from + r) * SEC, y = r * 190 + 170, x = (t) => 50 + (t - t0) * PX, here = (t) => t >= t0 && t < t0 + SEC;
        c.fillStyle = '#eee'; for (const k of [0, 1 / 7, 2 / 7, 3 / 7, 4 / 7, 5 / 7]) c.fillRect(50, y - k * 130 * 1.0, PX * SEC, 1);
        c.fillStyle = '#333'; c.font = '15px Menlo'; c.fillText(`${t0}s`, 4, y);
        for (let i = 0; i < PX * SEC; i++) { const v = level[t0 * PX + i] || 0; c.fillStyle = '#5b8a72'; c.fillRect(50 + i, y - v * 130, 1, v * 130); }
        for (const [t, color] of cuts) if (here(t)) { c.fillStyle = color; c.fillRect(x(t), y - 140, 2, 140); }
        c.font = '15px Helvetica'; words.filter(([t]) => here(t)).forEach(([t, w], i) => { c.fillStyle = '#111'; c.fillText(w, x(t), y - 138 - (i % 2) * 16); c.fillStyle = '#0003'; c.fillRect(x(t), y - 134, 1, 134); });
      }
    }, { level, words, cuts, from, count, PX, SEC });
    await page.locator('canvas').screenshot({ path: `${out}-${n + 1}.png` });
  }
  await browser.close();
})();

// The recordings, as timing.js wants them: the words and their times, and
//   cuts  for each phrase with a pause before it, where to cut: in the
//         silence before it, and before the breath, if there is one
//   stop  where the voice ends. A recording can have a breath or a click
//         after its last word: what follows the first silence is left out.
const fs = require('node:fs');
const { execFileSync } = require('node:child_process');
const { SCENES } = require('./timing.js');
const BIT = 160; // 10 ms at 16 kHz
module.exports = function voices() {
  const all = {};
  for (const [id, , pauses] of SCENES) {
    const v = JSON.parse(fs.readFileSync(`${__dirname}/voice/${id}.json`));
    const raw = execFileSync('ffmpeg', ['-loglevel', 'error', '-i', `${__dirname}/voice/${id}.mp3`, '-ac', '1', '-ar', '16000', '-f', 's16le', '-'], { maxBuffer: 1e9 });
    const pcm = new Int16Array(raw.buffer, raw.byteOffset, raw.length >> 1);
    const peak = Array.from({ length: Math.ceil(pcm.length / BIT) }, (_, i) => pcm.subarray(i * BIT, (i + 1) * BIT).reduce((m, x) => Math.max(m, Math.abs(x)), 0));
    const word = (i) => v.starts[v.text.lastIndexOf(' ', i) + 1];
    const cuts = {};
    for (const phrase of Object.keys(pauses)) {
      const i = v.text.indexOf(phrase);
      if (i < 1) throw new Error(`${id}: no "${phrase}"`);
      const from = Math.round((word(i - 2) + 0.12) * 100), to = Math.round((v.starts[i] + 0.04) * 100);
      // The longest stretch under a level, for the lowest level that has one.
      for (const level of [25, 60, 120, 250, 500, 1e9]) {
        let best = [0, 0];
        for (let a = from, b; a < to; a = b + 1) { b = a; while (b < to && peak[b] <= level) b++; if (b - a > best[0]) best = [b - a, b]; }
        if (best[0] >= 2) { cuts[phrase] = (best[1] - Math.min(3, best[0] / 2)) / 100; break; }
      }
    }
    let quiet = 0, n = Math.round((word(v.text.length - 1) + 0.15) * 100);
    for (; n < peak.length && quiet < 12; n++) quiet = peak[n] > 25 ? 0 : quiet + 1;
    all[id] = { ...v, cuts, stop: n / 100 };
  }
  return all;
};

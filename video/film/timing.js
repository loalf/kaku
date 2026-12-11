// When everything happens: where each scene starts, and when each phrase is
// spoken. The picture (film.js) and the sound (render.cjs) both use it.
(function (root) {
  // lead: before the voice. pauses: seconds of silence added before a phrase
  // (voices.cjs finds where the recording can be cut for it).
  // tail: after the last word.
  const SCENES = [
    ['1-the-problem', 1.0, {}, 1.5],
    ['2-the-idea', 0.9, { 'Your agent': 0.9 }, 1.5],
    ['3-the-app', 0.5, { "It's one file": 0.4 }, 1.6],
    ['4-ask', 0.6, { 'It reuses': 0.7, 'About a minute': 0.5, "We haven't": 2.0 }, 1.6],
    ['5-adjust', 0.4, { 'These are': 0.3, 'I choose': 0.5, 'And because': 2.6 }, 2.2],
    ['6-try-it', 0.5, { 'Continue with': 1.4, 'And if': 1.0 }, 2.2],
    ['7-build', 0.5, { "It doesn't": 0.5, "Here's the": 0.9, 'And when': 2.7, 'it does': 1.1 }, 3.0],
    ['8-close', 0.8, { 'kaku is': 0.3, 'Install it': 0.4 }, 5.2],
  ];
  // The cut for X, which takes 2:20 at most: the same film with the silences
  // shortened (the leads by a fifth, the pauses and tails by about half).
  const CUTS = {
    film: { lead: 1, pause: 1, tail: 1 },
    x: { lead: 0.8, pause: 0.55, tail: 0.6 },
  };
  function timing(voices, cut = 'film') {
    const k = CUTS[cut];
    if (!k) throw new Error(`no cut "${cut}"`);
    let now = 0;
    const scenes = SCENES.map(([id, lead0, pauses0, tail0]) => {
      const lead = lead0 * k.lead, tail = Math.max(0.9, tail0 * k.tail);
      const pauses = Object.fromEntries(Object.entries(pauses0).map(([w, s]) => [w, s * k.pause]));
      const v = voices[id];
      const cuts = Object.entries(pauses).map(([phrase, add]) => {
        const i = v.text.indexOf(phrase);
        if (i < 1) throw new Error(`${id}: no "${phrase}"`);
        return { i, at: v.cuts[phrase], add };
      }).sort((a, b) => a.i - b.i);
      const start = now;
      const when = (i, end) => start + lead + (end ? v.ends : v.starts)[i] + cuts.filter((c) => c.i <= i).reduce((s, c) => s + c.add, 0);
      const last = when(v.text.lastIndexOf(' ') + 1) + 0.6;
      now = last + tail;
      // The recording, in pieces: from, to (in the recording), at (in the film).
      const edges = [0, ...cuts.map((c) => c.at), v.stop];
      let shift = 0;
      const pieces = edges.slice(0, -1).map((from, n) => {
        if (n) shift += cuts[n - 1].add;
        return { from, to: edges[n + 1], at: start + lead + from + shift };
      });
      return { id, text: v.text, start, end: now, when, pieces };
    });
    // say(4, 'new screen'): when the voice starts saying it, in scene 4.
    const say = (n, phrase) => {
      const i = scenes[n - 1].text.indexOf(phrase);
      if (i < 0) throw new Error(`scene ${n}: no "${phrase}"`);
      return scenes[n - 1].when(i);
    };
    return { scenes, say, length: now };
  }
  timing.SCENES = SCENES;
  timing.CUTS = CUTS;
  if (typeof module !== 'undefined') module.exports = timing;
  else root.timing = timing;
})(this);

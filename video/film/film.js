// The film, as a function of time: seek(t) draws the picture at t seconds.
// What each shot shows comes from ../storyboard/frames.kaku, exported by
// render.cjs as SVG with a group per layer; this file only moves it.
'use strict';
const NIGHT = '#17171C', SEAL = '#C8322A', BORDER = '#E5DCCB';
const clamp = (x) => Math.min(1, Math.max(0, x));
const mix = (a, b, k) => (Array.isArray(a) ? a.map((x, i) => mix(x, b[i], k)) : a + (b - a) * k);
const out = (k) => 1 - (1 - k) ** 4;
const inout = (k) => (k < 0.5 ? 4 * k ** 3 : 1 - (-2 * k + 2) ** 3 / 2);
const linear = (k) => k;
const pop = (k) => (k <= 0 ? 0 : k >= 1 ? 1 : 1 + 2.2 * (k - 1) ** 3 + 1.2 * (k - 1) ** 2);
let now = 0;
const p = (at, d = 0.6, e = out) => e(clamp((now - at) / d));
// keys([t0, v0], [t1, v1, d], ...): v0, then moves to v1 from t1 in d seconds.
const keys = (first, ...rest) => rest.reduce((v, [at, to, d = 1, e = inout]) => mix(v, to, p(at, d, e)), first);
const step = (first, ...rest) => rest.reduce((v, [at, to]) => (now >= at ? to : v), first);

const stage = document.getElementById('stage');
const el = (html, parent) => { const t = document.createElement('template'); t.innerHTML = html.trim(); return parent.appendChild(t.content.firstChild); };
const NS = 'http://www.w3.org/2000/svg';

async function start({ voices, frames, marks, cut, cues = [] }) {
  const { scenes, say, length } = timing(voices, cut);
  let uid = 0;

  // ---- The pieces a shot is made of

  // A frame of the storyboard. f('Steps/Ask') is one of its layers.
  function frame(id, parent, paper = true) {
    const { svg, layers } = frames[id];
    const key = `k${uid++}-`;
    const box = el(`<div>${svg.replace(/ id="/g, ` id="${key}`).replace(/url\(#/g, `url(#${key}`).replace(/href="#/g, `href="#${key}`)}</div>`, parent);
    const root = layers[0];
    const find = (l) => box.querySelector(`[id="${key}kaku-shape-${l.id}"]`);
    if (paper) box.querySelector(`[id="${key}kaku-fills-${root.id}"]`).style.display = 'none';
    const memo = {};
    const f = (path) => {
      if (memo[path]) return memo[path];
      const l = layers.find((l) => l.path === `${root.path}/${path}`);
      if (!l) throw new Error(`${id}: no layer ${path}: ${layers.map((l) => l.path).join(', ')}`);
      const g = find(l);
      const n = { g, x: l.x - root.x, y: l.y - root.y, w: l.width, h: l.height, X: l.x, Y: l.y };
      // The layer moved by x, y; scaled by s around its middle (or ox, oy: 0..1); at opacity o.
      n.pose = ({ x = 0, y = 0, s = 1, o = 1, ox = 0.5, oy = 0.5 }) => {
        const cx = l.x + l.width * ox, cy = l.y + l.height * oy;
        g.setAttribute('transform', `translate(${x + cx} ${y + cy}) scale(${s}) translate(${-cx} ${-cy})`);
        g.style.opacity = o;
        g.style.display = o <= 0 ? 'none' : '';
      };
      n.hide = () => { g.style.display = 'none'; };
      // Only what is inside the path d (in the frame's own coordinates).
      n.clip = (d) => {
        if (!n.cut) {
          const c = document.createElementNS(NS, 'clipPath');
          c.id = `${key}cut${uid++}`;
          n.cut = c.appendChild(document.createElementNS(NS, 'path'));
          box.querySelector('defs').appendChild(c);
          const inner = document.createElementNS(NS, 'g');
          inner.append(...g.childNodes);
          g.appendChild(inner);
          inner.setAttribute('clip-path', `url(#${c.id})`);
        }
        n.cut.setAttribute('d', d);
      };
      n.wipe = (k, pad = 30) => n.clip(`M${l.x - pad},${l.y - pad}h${(l.width + 2 * pad) * k}v${l.height + 2 * pad}h${-(l.width + 2 * pad) * k}z`);
      return (memo[path] = n);
    };
    f.box = box;
    f.root = box.querySelector('svg > g');
    f.pose = ({ x = 0, y = 0, s = 1, o = 1, ox = 960, oy = 540 } = {}) => {
      box.style.transformOrigin = `${ox}px ${oy}px`;
      box.style.transform = `translate(${x}px,${y}px) scale(${s})`;
      box.style.opacity = o;
      box.style.display = o <= 0 ? 'none' : '';
    };
    return f;
  }

  // Comes up into place from at on, and leaves from until on.
  const enter = (n, at, { y = 36, x = 0, d = 0.7, until = Infinity, s = 1, e = out, uy = -24, ux = 0 } = {}) => {
    const k = p(at, d, e), u = p(until, 0.35, inout);
    n.pose({ x: x * (1 - k) + ux * u, y: y * (1 - k) + uy * u, s: mix(s, 1, k), o: clamp((now - at) / (d * 0.6)) * (1 - u) });
  };

  // Text typed in a fixed-width font, with a cursor. lines: how it wraps.
  function typing(f, path, lines, size, lh, from, to, { cursor = NIGHT, stay = 0, waits = true } = {}) {
    const n = f(path), cw = size * 0.6, total = lines.reduce((s, l) => s + l.length, 0);
    let bar;
    return () => {
      if (!bar) {
        bar = document.createElementNS(NS, 'rect');
        for (const [k, v] of Object.entries({ width: Math.max(3, size / 12), height: size * 1.15, fill: cursor })) bar.setAttribute(k, v);
      }
      let left = Math.floor(clamp((now - from) / (to - from)) * total + 1e-6), d = 'M0,0', row = 0, col = 0;
      lines.forEach((l, i) => {
        const c = Math.min(left, l.length);
        left -= c;
        if (c) { d += `M${n.X - 6},${n.Y + i * lh}h${c * cw + 6}v${lh}h${-(c * cw + 6)}z`; row = i; col = c; }
      });
      n.clip(d);
      n.g.appendChild(bar); // outside what is clipped
      bar.setAttribute('x', n.X + col * cw + 3);
      bar.setAttribute('y', n.Y + row * lh + (lh - size * 1.15) / 2);
      const busy = now >= from && now <= to;
      bar.style.display = now > to + stay || (!waits && now < from) || !(busy || Math.floor((now - from + 100) / 0.5) % 2 === 0) ? 'none' : '';
    };
  }

  const imgs = new Set();
  const image = (src, parent) => { const i = el(`<img decoding="sync" src="${src}">`, parent); imgs.add(i); return i; };
  const setSrc = (i, src) => { if (i.dataset.src !== src) { i.dataset.src = src; i.src = src; } };
  const SHOTS = '../storyboard/shots/';

  // A phone screen that can go anywhere: place([x, y, width], {h, edge, o}).
  function phone(parent, ...srcs) {
    const box = el('<div class="phone"></div>', parent);
    const pics = srcs.map((s) => image(s, box));
    const edge = el('<div class="edge"></div>', box);
    return {
      box, pics, edge,
      place([x, y, w], { h = (w * 844) / 390, o = 1, color = BORDER, line = 2, r = 28, shade = 0 } = {}) {
        const s = w / 390;
        box.style.transform = `translate(${x}px,${y}px) scale(${s})`;
        box.style.height = `${h / s}px`;
        box.style.borderRadius = edge.style.borderRadius = `${r / s}px`;
        edge.style.border = `${line / s}px solid ${color}`;
        box.style.boxShadow = shade ? `0 ${18 / s}px ${50 / s}px rgba(23,23,28,${0.16 * shade})` : '';
        box.style.opacity = o;
        box.style.display = o <= 0 ? 'none' : '';
      },
    };
  }

  // A window onto VS Code: src [x, y, w] in its own pixels (1360x765), shown
  // in dest [x, y, w, h] of the film. at() says where a point of it is.
  function win(parent) {
    const box = el('<div class="win"><div></div></div>', parent), inner = box.firstChild;
    const line = el(`<svg class="abs" width="1920" height="1080"><rect fill="none" stroke="${BORDER}" stroke-width="2"/></svg>`, parent);
    const pics = {};
    let map = [1, 0, 0];
    return {
      box, inner, pics,
      add(name, src) { pics[name] = image(src, inner); return pics[name]; },
      show(name) { for (const [n, i] of Object.entries(pics)) i.style.visibility = n === name ? 'visible' : 'hidden'; },
      place(src, dest, { r = 20, o = 1 } = {}) {
        const s = dest[2] / src[2];
        map = [s, dest[0] - src[0] * s, dest[1] - src[1] * s];
        inner.style.transform = `translate(${map[1]}px,${map[2]}px) scale(${s})`;
        box.style.clipPath = `inset(${dest[1]}px ${1920 - dest[0] - dest[2]}px ${1080 - dest[1] - dest[3]}px ${dest[0]}px round ${r}px)`;
        const q = line.firstChild;
        ['x', 'y', 'width', 'height'].forEach((a, i) => q.setAttribute(a, dest[i]));
        q.setAttribute('rx', r);
        box.style.opacity = line.style.opacity = o;
        box.style.display = line.style.display = o <= 0 ? 'none' : '';
      },
      at: ([x, y]) => [x * map[0] + map[1], y * map[0] + map[2]],
    };
  }
  const middle = ([x, y, w, h]) => [x + w / 2, y + h / 2];

  // The pointer. clicks: the times it presses.
  function pointer(parent, clicks) {
    const g = el(`<svg class="abs" width="1920" height="1080"><circle fill="none" stroke="${SEAL}"/><g><path d="M4,4 V46 L14,37 L21,55 L30,51 L22,34 H36 Z" fill="${NIGHT}" stroke="#fff" stroke-width="4" stroke-linejoin="round" paint-order="stroke"/></g></svg>`, parent);
    const [ring, arrow] = g.children;
    return (pos, o = 1) => {
      let s = 1, r = null;
      for (const c of clicks) {
        s -= 0.16 * (p(c - 0.1, 0.1) - p(c + 0.04, 0.2));
        if (now >= c && now < c + 0.55) r = (now - c) / 0.55;
      }
      arrow.setAttribute('transform', `translate(${pos[0]} ${pos[1]}) scale(${s}) translate(-4 -4)`);
      ring.style.display = r === null ? 'none' : '';
      if (r !== null) {
        ring.setAttribute('cx', pos[0]); ring.setAttribute('cy', pos[1]);
        ring.setAttribute('r', 12 + 44 * out(r)); ring.setAttribute('stroke-width', 7 * (1 - r) + 0.5);
      }
      g.style.opacity = o;
      g.style.display = o <= 0 ? 'none' : '';
    };
  }

  // The logo: the red stroke first, then the rest.
  function logo(f, path) {
    const n = f(path);
    n.g.innerHTML = `<svg x="${n.X}" y="${n.Y}" width="${n.w}" height="${n.h}" viewBox="0 0 240 240"><defs><clipPath id="lg${uid}"><rect x="90" y="100" height="100"/></clipPath></defs>
      <path d="M34,73L88,118L34,163" fill="none" stroke="#FBF7EF" stroke-width="24" pathLength="1" stroke-dasharray="1 2"/>
      <path clip-path="url(#lg${uid++})" d="M114,148C146,144,178,144,198,146C204,146,208,141,210,134C213,152,206,168,194,169C168,168,142,168,116,172C102,174,101,149,114,148Z" fill="${SEAL}"/></svg>`;
    const cut = n.g.querySelector('rect'), chevron = n.g.querySelector('path');
    return (at) => {
      cut.setAttribute('width', 130 * p(at, 0.6, inout));
      const k = p(at + 0.5, 0.45, inout);
      chevron.setAttribute('stroke-dashoffset', 1 - k);
      chevron.style.display = k <= 0 ? 'none' : '';
    };
  }

  // ---- The shots

  const shots = [];
  const shot = (from, to, build) => {
    const box = el('<div class="scene"></div>', stage);
    shots.push({ from, to, box, draw: build(box) });
  };

  // 1. The problem
  shot(0, scenes[0].end, (box) => {
    const a = frame('01', box), morph = el('<svg class="abs" width="1920" height="1080"><rect/></svg>', box).firstChild;
    const b = frame('02', box), c = frame('03', box);
    const code = say(1, 'you get code') - 0.15, look = say(1, 'what it looks'), loop = say(1, 'And if') - 0.2;
    const type = typing(a, 'Ask/Message', ['Add a weekly summary screen.'], 46, 69, 0.8, say(1, 'screen,') + 0.1, { stay: 1 });
    const card = a('Ask'), panel = b('Code');
    const rows = 'ABCDEFGHIJKLM'.split('').map((r) => b(`Code/${r}`));
    const again = c('Again').g, stroke = again.querySelectorAll('path')[1], head = stroke.nextSibling;
    const len = stroke.getTotalLength();
    stroke.setAttribute('stroke-dasharray', `${len} ${len}`);
    const dot = document.createElementNS(NS, 'circle');
    dot.setAttribute('r', 17); dot.setAttribute('fill', SEAL);
    c.root.appendChild(dot);
    const X = c('Explain').X - c('Explain').x; // the frame's place in the drawing
    return () => {
      const near = mix(1.3, 1.36, clamp(now / code));
      a.pose({ s: near, o: now < code ? 1 : 1 - p(code, 0.12, linear) });
      enter(card, 0.15);
      type();
      const k = p(code, 0.6, inout), gone = p(loop - 0.1, 0.4, inout);
      const r = mix([960 - card.w * near / 2, 540 - card.h * near / 2, card.w * near, card.h * near], [panel.x, panel.y, panel.w, panel.h], k);
      ['x', 'y', 'width', 'height'].forEach((n, i) => morph.setAttribute(n, r[i]));
      morph.setAttribute('rx', 28);
      morph.setAttribute('fill', `rgb(${mix([255, 255, 255], [23, 23, 28], k).map(Math.round)})`);
      morph.style.display = now < code || gone >= 1 ? 'none' : '';
      morph.style.opacity = 1 - gone;
      morph.setAttribute('transform', `translate(${-90 * gone} 0)`);
      b.pose({ x: -90 * gone, o: now < code ? 0 : 1 - gone });
      panel.g.querySelector('[id*="kaku-fills-"]').style.display = 'none';
      rows.forEach((n, i) => n.wipe(p(code + 0.4 + i * 0.12, 0.35), 2));
      enter(b('Question'), look - 0.1);

      c.pose({ o: now < loop ? 0 : 1 });
      const first = loop + 0.1;
      const explain = say(1, 'explain again'), wait = say(1, 'wait for more'), run = scenes[0].when(scenes[0].text.lastIndexOf('code')) + 0.35;
      [['Explain', 0, explain], ['Wait', 0.3, wait], ['Run', 0.6, run]].forEach(([n, d, hit]) => {
        const q = p(first + d, 0.6), bump = Math.sin(Math.PI * clamp((now - hit) / 0.4)) * 0.05;
        c(n).pose({ y: 30 * (1 - q), s: 1 + bump, o: q });
      });
      c('ToWait').wipe(p(first + 0.35, 0.4, inout));
      c('ToRun').wipe(p(first + 0.65, 0.4, inout));
      const one = first + 1.0, two = run + 0.35;
      const go = now < two ? p(one, 0.95, inout) : p(two, 0.85, inout);
      again.style.display = now < one ? 'none' : '';
      stroke.setAttribute('stroke-dashoffset', len * (1 - go));
      head.style.display = go > 0.985 ? '' : 'none';
      const q = p(one + 0.4, 0.5);
      c('NotIt').pose({ s: mix(0.9, 1, q), o: q });
      // The request, going round again.
      const at = keys([360, 400], [wait - 0.35, [960, 400], 0.55], [run - 0.35, [1560, 400], 0.55]);
      dot.setAttribute('cx', X + at[0]); dot.setAttribute('cy', at[1]);
      dot.style.opacity = p(explain - 0.1, 0.2) * (1 - p(two, 0.2));
    };
  });

  // 2. The idea
  shot(scenes[1].start, scenes[1].end, (box) => {
    const dark = el('<svg class="abs" width="1920" height="1080"><rect fill="#17171C"/></svg>', box).firstChild;
    const a = frame('04', box), b = frame('05', box), c = frame('06', box);
    const t0 = scenes[1].start, text = say(2, 'Your agent') - 0.45, agree = say(2, 'So you can') - 0.25, ask = say(2, 'ask for') - 0.25;
    const draw = logo(a, 'Brand/Icon'), panel = b('Text/Code');
    panel.g.querySelector('[id*="kaku-fills-"]').style.display = 'none';
    const L = [say(2, 'writes the'), say(2, 'with a line') + 0.02, say(2, 'each shape')];
    const E = [say(2, 'text,') + 0.35, say(2, 'each shape') - 0.02, say(2, 'kaku turns') + 0.25];
    const src = ['board Card 340x142 white r=16', '  text Number 24,20 "18" style=big', '  text Caption 24,96 "of 28 check-ins done"'];
    // The text starts after its spaces: the layer's box is the whole line.
    const types = ['One', 'Two', 'Three'].map((n, i) => typing(b, `Text/Code/${n}`, [src[i]], 31, 52.7, L[i], E[i], { cursor: '#EDE7DB', waits: false, stay: i === 2 ? 1.5 : 0.02 }));
    const ground = b('Picture/Ground'), spot = b('Picture/Ground/Card');
    spot.hide();
    const card = frame('card', b.box, false);
    card.box.style.cssText += `;position:absolute;left:${spot.x}px;top:${spot.y}px;transform-origin:0 0;transform:scale(1.4)`;
    const whole = card.box.querySelector('svg > g');
    const tick = el('<svg class="abs" width="96" height="96" viewBox="0 0 52 52"><circle cx="26" cy="26" r="26" fill="#2F6B4F"/><path d="M15,27 l8,8 l15,-17" fill="none" stroke="#fff" stroke-width="5" stroke-linecap="round" pathLength="1" stroke-dasharray="1 2"/></svg>', b.box);
    return () => {
      const k = p(text, 0.75, inout);
      const r = mix([0, 0, 1920, 1080], [panel.x, panel.y, panel.w, panel.h], k);
      const push = p(agree, 1.1, inout), gone = p(ask - 0.35, 0.35, inout);
      ['x', 'y', 'width', 'height'].forEach((n, i) => dark.setAttribute(n, r[i]));
      dark.setAttribute('rx', 28 * k);
      a.pose({ o: 1 - p(text, 0.25, linear) });
      draw(t0 + 0.15);
      const name = a('Brand/Name');
      name.wipe(p(t0 + 0.85, 0.6, inout));
      enter(a('Line'), say(2, 'a drawing') - 0.1);

      // Everything moves as one when the picture comes to the middle.
      const s = mix(1, 1.45, push), ox = 1520, oy = 570, x = (960 - ox) * push;
      b.pose({ o: now < text ? 0 : 1 - gone, s, ox, oy, x });
      dark.parentNode.style.cssText += `;transform-origin:${ox}px ${oy}px;transform:translate(${x}px,0px) scale(${s})`;
      dark.parentNode.style.opacity = (1 - push) * (1 - gone);
      enter(b('Text'), text + 0.5, { y: 0 });
      b('Text').g.style.opacity *= 1 - push;
      enter(b('Arrow'), text + 0.8, { y: 0 });
      b('Arrow').wipe(p(text + 0.8, 0.5, inout));
      b('Arrow').g.style.opacity *= 1 - push;
      enter(b('Picture'), text + 0.65);
      types.forEach((f) => f());
      whole.style.opacity = p(E[0] - 0.05, 0.3);
      enter(card('Number'), E[1] - 0.05, { y: 10, d: 0.45 });
      enter(card('Caption'), E[2] - 0.05, { y: 8, d: 0.45 });
      const yes = say(2, 'design first') + 0.1;
      const z = p(yes, 0.45, pop);
      tick.style.transform = `translate(${ground.x + ground.w - 60}px,${ground.y - 40}px) scale(${z * 0.8})`;
      tick.style.display = z ? '' : 'none';
      tick.lastChild.setAttribute('stroke-dashoffset', 1 - p(yes + 0.15, 0.3));

      const bye = scenes[1].end - 0.35;
      c.pose({ o: now < ask ? 0 : 1 - p(bye, 0.35, inout), y: -30 * p(bye, 0.35, inout) });
      enter(c('Step'), ask, { y: 60 });
      enter(c('Two'), say(2, 'adjust it') - 0.2, { y: 60 });
      enter(c('Three'), say(2, 'build it') - 0.2, { y: 60 });
    };
  });

  // 3. The app
  shot(scenes[2].start, scenes[2].end, (box) => {
    const a = frame('07', box), cam = el('<div class="scene"></div>', box), w = win(cam), b = frame('08', cam);
    const t0 = scenes[2].start, code = say(3, 'This is its') - 0.35, bye = scenes[2].end - 0.35;
    const names = ['Welcome', 'Today', 'Habit'];
    const phones = names.map((n) => phone(box, `${SHOTS}app-${n.toLowerCase()}.png`));
    names.forEach((n) => a(`Screens/${n}`).hide());
    w.add('app', `${SHOTS}vs-app-before.png`);
    b('Window').hide();
    return () => {
      const u = p(code - 0.15, 0.4, inout);
      a.pose({ o: 1 - u, y: -30 * u });
      enter(a('Words'), say(3, 'small app') - 0.1);
      names.forEach((n, i) => {
        const q = p(t0 + 0.1 + i * 0.22, 0.9), at = a(`Screens/${n}`);
        phones[i].place([at.x + 260 * (1 - q), at.y - 30 * u, at.w], { o: clamp(q * 2) * (1 - u) });
      });
      const q = p(code, 0.8), v = p(bye, 0.35, inout);
      const zoom = mix(1, 1.09, clamp((now - code) / (scenes[2].end - code)));
      w.place([0, 0, 1360], [110, 62, 1700, 956], { o: q * (1 - v) });
      w.show('app');
      cam.style.transformOrigin = '800px 430px';
      cam.style.transform = `translate(0px,${60 * (1 - q)}px) scale(${mix(0.97, 1, q) * zoom})`;
      b.pose({ o: 1 - v });
      const one = say(3, 'one file') - 0.1, two = say(3, 'the drawing instead') - 0.1;
      b('FileRing').pose({ s: mix(1.15, 1, p(one, 0.4)), o: p(one, 0.25) });
      b('File').pose({ s: mix(0.7, 1, p(one + 0.1, 0.45, pop)), o: p(one + 0.1, 0.2), ox: 0 });
      b('Drawing').pose({ s: mix(0.7, 1, p(two, 0.45, pop)), o: p(two, 0.2) });
    };
  });

  // 4. Ask
  shot(scenes[3].start, scenes[3].end, (box) => {
    const a = frame('09', box), b = frame('10', box), c = frame('11', box);
    const today = phone(box, `${SHOTS}app-today.png`), next = phone(box, `${SHOTS}app-today-new.png`), week = phone(box);
    const art = frame('week', week.box, false);
    art.box.className = 'art';
    week.box.appendChild(week.edge);
    const parts = ['Back', 'Header', 'Total', 'Habits', 'Habits/Weekdays', 'Habits/Read', 'Habits/Walk', 'Habits/Water', 'Habits/Stretch'].map(art);
    a('Today').hide(); b('Draft').hide(); b('Steps').hide(); c('Steps').hide(); c('Today').hide(); c('New').hide();
    const t0 = scenes[3].start, ask = say(4, 'So I ask') - 0.25, make = say(4, 'It reuses') - 0.3, done = say(4, 'About a minute') - 0.15, bye = scenes[3].end - 0.35;
    const type = typing(a, 'Prompt/Message', ['Add a weekly summary screen to', 'habits.kaku, using the components', 'that are already there.'], 46, 69, ask + 0.45, make - 0.75, { stay: 2 });
    // Where the missing screen would be.
    const gap = el('<svg class="abs" width="1920" height="1080"><rect x="610" y="200" width="370" height="801" rx="28" fill="none" stroke="#B9AE99" stroke-width="4" stroke-dasharray="18 16"/></svg>', box);
    const clip = b('Checks/Terminal/Clip');
    clip.hide();
    const term = el('<div class="abs" style="overflow:hidden"></div>', b.box);
    term.style.cssText += `;left:${clip.x}px;top:${clip.y}px;width:1088px;height:432px`;
    const tape = image('footage/term-000.png', term);
    tape.style.cssText = 'position:absolute;left:0;top:-396px;width:1440px;height:1080px';
    el('<div class="abs" style="left:968px;width:120px;height:432px;background:linear-gradient(90deg,#17171C00,#17171C)"></div>', term);
    // "no issues found" appears at 42.4 s of the session, as the voice says "own work".
    const play = (t) => t - (say(4, 'own work') + 0.1) + 42.4;
    return () => {
      const v = p(bye, 0.35, inout);
      a.pose({ o: 1 - v });
      enter(a('Steps'), t0 + 0.1, { y: -30 });
      gap.style.opacity = p(say(4, 'a way to') - 0.1, 0.5, linear) * (1 - p(ask - 0.2, 0.3, linear));
      enter(a('Prompt'), ask, { until: make });
      type();
      const q = p(t0 + 0.2, 0.8), u = p(make, 0.5, inout);
      today.place([160 - 120 * u, mix(260, 200, q), 370], { o: clamp(q * 1.6) * (1 - u) });

      const m = p(make + 0.15, 0.5), go = p(done, 0.95, inout);
      const red = p(say(4, 'new screen') - 0.1, 0.35, linear);
      week.place(mix([160, 200, 370], [1010, 200, 370], go), {
        o: m * (1 - v), line: mix(2, 6, red), shade: Math.sin(Math.PI * go),
        color: `rgb(${mix([229, 220, 203], [200, 50, 42], red).map(Math.round)})`,
      });
      parts.forEach((n, i) => enter(n, make + 0.5 + i * 0.26, { y: 26, d: 0.55 }));

      b.pose({ o: now < make || now > done + 0.5 ? 0 : 1 - p(done, 0.35, inout), x: 60 * p(done, 0.35, inout) });
      enter(b('Checks/Title'), say(4, 'Then it checks') - 0.25);
      const s = p(make + 1.5, 0.6);
      b('Checks/Terminal').pose({ y: 40 * (1 - s), o: s });
      term.style.transform = `translateY(${40 * (1 - s)}px)`;
      term.style.opacity = p(make + 1.75, 0.35);
      setSrc(tape, `footage/term-${String(Math.max(0, Math.min(299, Math.floor((play(now) - marks.term.from) * 30)))).padStart(3, '0')}.png`);
      [['Check', 'is any text'], ['Faint', 'too faint']].forEach(([n, words]) => {
        const at = say(4, words) - 0.1, mark = b(`Checks/Both/${n}/Mark`);
        enter(b(`Checks/Both/${n}`), at);
        mark.pose({ s: p(at + 0.65, 0.45, pop), o: now > at + 0.65 ? 1 : 0 });
        b(`Checks/Both/${n}/Mark/Tick`).wipe(p(at + 0.8, 0.3), 5);
      });

      const n = p(done + 0.25, 0.9);
      next.place([mix(400, 560, n), 200, 370], { o: n * (1 - v) });
      c.pose({ o: now < done ? 0 : 1 - v });
      const tag = say(4, 'new screen');
      c('Tag').pose({ s: mix(0.7, 1, p(tag, 0.45, pop)), o: p(tag, 0.2), ox: 0 });
      const button = say(4, 'new screen') + 1.15;
      enter(c('Button'), button);
      c('ToButton').wipe(p(button + 0.3, 0.6, inout));
    };
  });

  // 5. Adjust
  shot(scenes[4].start, scenes[4].end, (box) => {
    const w = win(box), a = frame('12', box), b = frame('13', box), c = frame('14', box), d = frame('15', box), e = frame('16', box);
    for (const n of ['week', 'drawer']) w.add(n, `footage/vs-${n}.jpg`);
    const drag = w.add('drag', 'footage/drag-000.jpg');
    const cover = el('<div style="position:absolute;overflow:hidden"></div>', w.inner), slide = image('footage/vs-drawer.jpg', cover);
    a('Window').hide(); b('Close').hide(); c('Close').hide(); d('Close').hide();
    for (const f of [a, b, c, d]) f('Pointer').hide();
    const t0 = scenes[4].start, push = say(5, 'I click') - 1.15, click = say(5, 'Tokens.') + 0.3, list = say(5, 'These are') - 0.1;
    const glide = say(5, 'I choose') - 0.35, brand = say(5, 'brand colour') + 0.25, pull = say(5, 'And because') - 0.35;
    const hold = say(5, 'and drag') + 0.1, bye = scenes[4].end - 0.35;
    const point = pointer(box, [click, brand]);
    const names = ['Welcome', 'Sign in', 'Today', 'Habit', 'Last week'];
    const file = (n) => n.toLowerCase().replace(' ', '-');
    const greens = { Welcome: 'app-welcome', 'Sign in': 'green-sign-in', Today: 'app-today-new', Habit: 'app-habit' };
    const phones = names.map((n) => phone(box, ...(greens[n] ? [greens[n] === 'green-sign-in' ? 'work/green-sign-in.png' : `${SHOTS}${greens[n]}.png`] : []), `${SHOTS}indigo-${file(n)}.png`));
    names.forEach((n) => e(`Screens/${n}`).hide());
    const close = [872, 54, 480], all = [682, 80, 670], pick = [394, 90, 960];
    return () => {
      const q = p(t0 + 0.1, 0.8), k = p(push, 1.15, inout), off = p(pull, 0.6, inout);
      const src = keys([0, 0, 1360], [push, close, 1.15], [list, all, 1.1], [glide, pick, 1.0]);
      const near = clamp((now - t0) / (push + 0.6 - t0));
      const dest = mix(mix([160, 130 + 60 * (1 - q), 1600, 900], [128, 124, 1664, 936], near), [0, 0, 1920, 1080], k);
      w.place(src, dest, { r: 20 * (1 - k), o: clamp(q * 1.5) * (1 - off) });
      const n = now < hold ? 0 : Math.min(121, (() => {
        const f = Math.floor((now - hold) * 30);
        return f < 76 ? f : Math.max(75, f - 8);
      })());
      w.show(now < click + 0.4 ? 'week' : now < brand + 0.06 ? 'drawer' : 'drag');
      setSrc(drag, `footage/drag-${String(n).padStart(3, '0')}.jpg`);
      // The drawer slides in over the toolbar's right side.
      const s = p(click + 0.05, 0.35), [dx, dy, dw, dh] = marks.drawer;
      const open = now >= click && now < click + 0.4;
      cover.style.display = open ? '' : 'none';
      cover.style.cssText += `;left:${dx - 12}px;top:${dy - 1}px;width:${1360 - dx + 12}px;height:${dh}px`;
      slide.style.transform = `translate(${-(dx - 12) + (dw + 20) * (1 - s)}px,${-(dy - 1)}px)`;

      a.pose({ o: 1 - p(push, 0.4, inout) });
      enter(a('Steps'), t0 + 0.1, { y: 0 });
      const ring = push + 1.1;
      b.pose({ o: now < push || now > list + 0.4 ? 0 : 1 });
      const hit = w.at(middle(marks.tokens)), rg = b('Ring');
      rg.pose({ x: hit[0] - rg.x - rg.w / 2, y: hit[1] - rg.y - rg.h / 2, s: mix(1.35, 1, p(ring - 0.35, 0.4)) * 1.25, o: p(ring - 0.35, 0.2) * (1 - p(click, 0.15, linear)) });
      b('Place').pose({ s: mix(0.8, 1, p(ring, 0.45, pop)), o: p(ring, 0.2) * (1 - p(list, 0.25, linear)), ox: 0 });
      const chosen = glide + 0.9;
      c.pose({ o: now < chosen ? 0 : 1 });
      c('Place').pose({ s: mix(0.8, 1, p(chosen, 0.45, pop)), o: p(chosen, 0.2) * (1 - p(hold + 0.1, 0.2, linear)), ox: 0 });
      d.pose({ o: now < hold ? 0 : 1 - off });
      d('Place').pose({ s: mix(0.8, 1, p(hold + 0.3, 0.45, pop)), o: p(hold + 0.3, 0.2), ox: 0 });

      // The pointer: in the film's pixels first, then held to VS Code's.
      const tokens = w.at(middle(marks.tokens)), row = w.at([marks.brand[0] + 40, marks.brand[1] + 9]);
      let pos = mix([1330, 600], tokens, p(push - 0.2, 1.35, inout));
      if (now > click + 0.4) pos = mix(tokens, w.at([1180, 190]), p(list + 0.1, 0.9, inout));
      if (now > glide) pos = mix(w.at([1180, 190]), row, p(glide + 0.1, 0.9, inout));
      if (now > brand + 0.15) pos = mix(row, w.at(marks.drag[0]), p(brand + 0.15, Math.max(0.35, hold - brand - 0.2), inout));
      if (now > hold) {
        pos = w.at(marks.drag[n]);
        const f = (now - hold) * 30;
        if (f > 75 && f < 84) pos = w.at(mix(marks.drag[75], marks.drag[76], inout((f - 75) / 9)));
      }
      point(pos, p(t0 + 0.6, 0.3) * (1 - p(pull, 0.2, linear)));

      const bv = 1 - p(bye, 0.35, inout);
      e.pose({ o: now < pull ? 0 : bv });
      enter(e('Steps'), pull + 0.5, { y: -20 });
      const turn = say(5, "they've all") - 0.1;
      names.forEach((name, i) => {
        const at = e(`Screens/${name}`), to = [at.x, at.y, at.w];
        if (i === 4) {
          const [x, y] = [(412.4 - pick[0]) * 2, (121 - pick[1]) * 2];
          const g = p(pull, 1.0, inout);
          phones[i].place(mix([x, y, 530.4], to, g), { o: now < pull - 0.1 ? 0 : p(pull - 0.1, 0.15, linear) * bv, r: 28 * g, shade: Math.sin(Math.PI * g) });
        } else {
          const g = p(pull + 0.45 + (3 - i) * 0.1, 0.7), z = p(turn + i * 0.22, 0.45, inout);
          phones[i].place([to[0], to[1] + 50 * (1 - g), to[2]], { o: g * bv });
          phones[i].pics[1].style.clipPath = `inset(0 ${100 * (1 - z)}% 0 0)`;
        }
      });
    };
  });

  // 6. Try it
  shot(scenes[5].start, scenes[5].end, (box) => {
    const w = win(box), a = frame('17', box), b = frame('18', box);
    for (const n of ['app', 'menu', 'welcome', 'welcome-over', 'sign-in', 'wrong']) w.add(n, `footage/vs-${n}.jpg`);
    for (const f of [a, b]) f('Close').hide();
    a('Pointer').hide();
    const t0 = scenes[5].start, push = say(6, 'So I can') - 0.75, play = say(6, 'Play,') + 0.15, flow = play + 1.0;
    const over = say(6, 'Continue with') + 0.25, go = say(6, 'email') + 0.35, near = say(6, 'And if') - 0.2, wrong = say(6, "We've designed") - 0.15, bye = scenes[5].end - 0.35;
    const point = pointer(box, [play, flow, go, wrong]);
    return () => {
      const q = p(t0 + 0.05, 0.8), k = p(push, 1.1, inout), v = p(bye, 0.35, inout);
      const src = keys([0, 0, 1360], [push, [760, 52, 600], 1.1], [flow + 0.1, [223.5, 112, 960], 1.0], [near, [363.5, 112, 680], 1.1]);
      w.place(src, mix([110, 62 + 60 * (1 - q), 1700, 956], [0, 0, 1920, 1080], k), { r: 20 * (1 - k), o: clamp(q * 1.5) * (1 - v) });
      w.show(step('app', [play + 0.05, 'menu'], [flow + 0.05, 'welcome'], [over, 'welcome-over'], [go + 0.05, 'sign-in'], [wrong + 0.05, 'wrong']));
      const P = { play: w.at(middle(marks.play)), flow: w.at(middle(marks.flow)), email: w.at([730, 583]), when: w.at(middle(marks.when)), rest: w.at([905, 330]) };
      let pos = mix([1250, 640], P.play, p(push, 1.15, inout));
      if (now > play + 0.2) pos = mix(P.play, P.flow, p(play + 0.25, 0.6, inout));
      if (now > flow + 0.1) pos = mix(P.flow, P.email, p(flow + 0.2, over - flow - 0.1, inout));
      if (now > go + 0.2) pos = mix(P.email, P.when, p(go + 0.4, wrong - go - 0.6, inout));
      if (now > wrong + 0.15) pos = mix(P.when, P.rest, p(wrong + 0.35, 0.8, inout));
      point(pos, p(t0 + 0.5, 0.3) * (1 - v));
      const ring = push + 1.0;
      a.pose({ o: 1 - v });
      a('Place').pose({ s: mix(0.8, 1, p(ring, 0.45, pop)), o: p(ring, 0.2) * (1 - p(flow, 0.2, linear)), ox: 0 });
      const still = flow + 1.2;
      b('Place').pose({ s: mix(0.8, 1, p(still, 0.45, pop)), o: p(still, 0.2) * (1 - v), ox: 0 });
    };
  });

  // 7. Build
  shot(scenes[6].start, scenes[6].end, (box) => {
    const a = frame('19', box), b = frame('20', box), c = frame('21', box), d = frame('22', box);
    const page = phone(box, ...['filled', '00', '01', '02', '03', '04', '05', '06', '07', '08', '09', '10', 'busy-0', 'busy-1', 'busy-2', 'busy-3', 'busy-4', 'busy-5', 'wrong'].map((n) => `footage/page-${n}.jpg`));
    const draw = phone(box, `${SHOTS}drawing-sign-in.png`);
    a('Drawing').hide(); b('Drawing').hide(); b('Steps').hide(); c('Steps').hide();
    c('Drawing/Screen').hide(); c('Page/Screen').hide(); d('Page').hide();
    const t0 = scenes[6].start, spec = say(7, 'kaku tells') - 0.35, look = say(7, "Here's the drawing") - 0.35, real = say(7, "here's the real") - 0.1, bad = say(7, 'And when') - 0.9;
    const type = typing(a, 'Prompt/Message', ['Build the sign-in screen', 'from this design.'], 46, 69, say(7, 'so I ask') - 0.05, say(7, 'screen. It') + 0.35, { stay: 2.5 });
    // One fact at a time: a ring round the part of the drawing, and a line to it.
    const lines = el(`<svg class="abs" width="1920" height="1080" fill="none" stroke="${SEAL}" stroke-width="5">${'<g><rect/><path pathLength="1" stroke-dasharray="1 2"/></g>'.repeat(3)}</svg>`, box);
    const facts = ['Fact', 'Colour', 'Behaviour'].map((n) => b(`Spec/${n}`));
    const K = 370 / 390;
    [...lines.children].forEach((g, i) => {
      const f = facts[i], y = f.y + f.h / 2, m = marks[i === 2 ? 'page-password' : 'page-submit'];
      const [x0, y0, w0, h0] = [160 + m[0] * K - 8, 200 + m[1] * K - 8, m[2] * K + 16, m[3] * K + 16];
      Object.entries({ x: x0, y: y0, width: w0, height: h0, rx: 18 }).forEach(([k, v]) => g.firstChild.setAttribute(k, v));
      g.lastChild.setAttribute('d', `M${f.x},${y} H586 V${y0 + h0 / 2} H${x0 + w0}`);
    });
    const words = ['exact sizes', 'colours', 'what should'], pass = marks['page-password'], sub = marks['page-submit'];
    const typeAt = say(7, 'get the password') + 0.15, press = say(7, 'wrong, it') + 0.65, error = press + 0.95;
    const point = pointer(box, [typeAt - 0.12, press]);
    return () => {
      a.pose({ o: 1 - p(bad, 0.35, inout) });
      enter(a('Steps'), t0 + 0.1, { y: -30 });
      enter(a('Prompt'), say(7, 'so I ask') - 0.55, { until: spec - 0.1 });
      type();
      b.pose({ o: now < spec ? 0 : 1 - p(look, 0.35, inout), x: 60 * p(look, 0.35, inout) });
      enter(b('Spec/Title'), spec + 0.05);
      facts.forEach((f, i) => enter(f, say(7, words[i]) - 0.15));
      lines.style.opacity = 1 - p(look - 0.05, 0.25, linear);
      [...lines.children].forEach((g, i) => {
        const at = say(7, words[i]) - 0.1, k = p(at, 0.4, inout);
        g.style.opacity = i < 2 ? 1 - p(say(7, words[i + 1]) - 0.2, 0.2, linear) : 1;
        g.style.display = k <= 0 ? 'none' : '';
        g.lastChild.setAttribute('stroke-dashoffset', 1 - k);
        g.firstChild.style.opacity = p(at + 0.3, 0.15, linear);
      });

      const q = p(t0 + 0.2, 0.8), m = p(look, 0.9, inout), u = p(bad, 0.45, inout);
      const left = c('Drawing/Screen'), side = c('Page/Screen');
      draw.place(mix([160, mix(260, 200, q), 370], [left.x - 80 * u, left.y, left.w], m), { o: clamp(q * 1.6) * (1 - u), shade: p(real, 0.2) * (1 - p(real + 0.6, 0.4)) });
      c.pose({ o: now < look ? 0 : 1 - p(bad, 0.25, linear) });
      enter(c('Drawing/Label'), look + 0.6, { y: 16 });
      enter(c('Page/Label'), real + 0.55, { y: 16 });
      const r = p(real, 0.85, inout), big = p(bad, 1.0, inout), at = d('Page');
      const small = [mix(left.x, side.x, r), side.y, side.w];
      page.place(mix(small, [at.x, at.y, at.w], big), {
        o: now < real ? 0 : 1, h: mix((side.w * 844) / 390, at.h, big), line: mix(mix(2, 6, r), 2, big),
        color: `rgb(${mix(mix([229, 220, 203], [200, 50, 42], r), [229, 220, 203], big).map(Math.round)})`,
      });
      let n = 0;
      if (now > bad + 0.15) n = 1;
      if (now > typeAt) n = 1 + Math.min(10, Math.floor((now - typeAt) / 0.085));
      if (now > press + 0.05) n = 12 + Math.min(5, Math.floor((now - press - 0.05) / 0.15));
      if (now > error) n = 18;
      page.pics.forEach((i, j) => { i.style.visibility = j === n ? 'visible' : 'hidden'; });
      const on = (b, dx = 0) => [at.x + (b[0] + b[2] / 2 + dx) * 2, at.y + (b[1] + b[3] / 2) * 2];
      let pos = mix([1500, 1000], on(pass, 20), p(bad + 0.3, typeAt - bad - 0.5, inout));
      if (now > typeAt + 0.5) pos = mix(on(pass, 20), on(sub, 60), p(typeAt + 0.75, press - typeAt - 0.95, inout));
      if (now > press + 0.2) pos = mix(on(sub, 60), [1660, 985], p(press + 0.35, 0.7, inout));
      point(pos, p(bad + 0.4, 0.3));
      d.pose({ o: now < bad ? 0 : 1 });
      const says = error + 0.1;
      enter(d('Words/Title'), says);
      enter(d('Words/About'), says + 1.0);
    };
  });

  // 8. Close
  shot(scenes[7].start, length + 1, (box) => {
    el(`<div style="width:1920px;height:1080px;background:${NIGHT}"></div>`, box);
    const a = frame('23', box), t0 = scenes[7].start, draw = logo(a, 'Brand/Icon');
    const cmd = [['One', 'brew install loalf/tap/kaku'], ['Two', '/plugin marketplace add loalf/kaku'], ['Three', '/plugin install kaku@kaku']];
    const T = [[say(8, 'Install it') - 0.05, 0.75], [say(8, 'add the plugin') - 0.05, 0.75], [say(8, 'Claude Code') + 0.1, 0.65]];
    const types = cmd.map(([n, s], i) => typing(a, `Commands/${n}`, [s], 38, 64.6, T[i][0], T[i][0] + T[i][1], { cursor: '#EDE7DB', waits: false, stay: 0.02 }));
    const line = a('Line');
    return () => {
      draw(t0 + 0.05);
      a('Brand/Name').wipe(p(t0 + 0.5, 0.5, inout));
      const k = keys(0, [say(8, 'Ask') - 0.05, 0.215, 0.3], [say(8, 'adjust') - 0.05, 0.585, 0.4], [say(8, 'build') - 0.05, 1, 0.4]);
      line.clip(`M${line.X - 10},${line.Y - 20}h${560 * k + 10}v${line.h + 40}h${-560 * k - 10}z`);
      const down = 210 * (1 - p(say(8, 'Install it') - 0.75, 0.8, inout));
      a('Brand').pose({ y: down });
      line.pose({ y: down });
      enter(a('Commands'), say(8, 'Install it') - 0.5, { y: 70 });
      enter(a('Url'), say(8, 'ask for your') - 0.1);
      types.forEach((f) => f());
      a.pose({ o: 1 });
      box.style.opacity = 1;
    };
  });

  await Promise.all([...imgs].map((i) => i.decode().catch(() => { throw new Error(`no picture ${i.src}`); })));
  // Captions in the picture, for the cut that is played without sound.
  const caption = cues.length ? el('<div class="caption"></div>', stage) : null;
  if (caption) await document.fonts.load('600 40px Caption');
  window.seek = async (t) => {
    now = t;
    if (caption) {
      const c = cues.find((c) => t >= c.from && t < c.to);
      caption.style.display = c ? '' : 'none';
      if (c && caption.dataset.text !== c.text) { caption.dataset.text = c.text; caption.innerHTML = c.text.split('\n').map((l) => `<span>${l}</span>`).join('<br>'); }
    }
    for (const s of shots) {
      const on = t >= s.from && t < s.to;
      s.box.style.display = on ? '' : 'none';
      if (on) s.draw();
    }
    await Promise.all([...imgs].filter((i) => !i.complete).map((i) => i.decode()));
  };
  return length;
}

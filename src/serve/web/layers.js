// Hit-testing kaku layer maps (`kaku --layers`). Loaded by the preview
// webview, and required by the unit tests.
(function (exports) {
  /**
   * The layer drawn at canvas point (cx, cy): the topmost one (layers are
   * in paint order) whose box, grown by `slop` canvas units so thin lines
   * can be hit, contains it. Only layers with a source line count, unless
   * `any` (a .penpot file's layers have none).
   */
  function layerAt(map, cx, cy, slop, any) {
    slop = slop || 0;
    for (let i = map.layers.length - 1; i >= 0; i--) {
      const l = map.layers[i];
      if (
        (any || l.line !== null) &&
        cx >= l.x - slop &&
        cx <= l.x + l.width + slop &&
        cy >= l.y - slop &&
        cy <= l.y + l.height + slop
      ) {
        return l;
      }
    }
    return undefined;
  }

  /**
   * The layers that came from source line `line` (`repeat=` makes several).
   * Not those from an imported file: their line is the `import` line.
   */
  function layersOnLine(map, line) {
    return map.layers.filter((l) => l.line === line && !l.imported);
  }

  /** The layers written at `place` (`ds.kaku:12`) in an imported file. */
  function layersFrom(map, place) {
    return map.layers.filter((l) => l.imported === place);
  }

  /**
   * A layer's path as the hover tag shows it: its last three names,
   * `Hero / Copy / Headline`, with `… / ` in front when there are more.
   */
  function shortPath(path, keep) {
    keep = keep || 3;
    const parts = path.split('/');
    const tail = parts.slice(-keep).join(' / ');
    return parts.length > keep ? `… / ${tail}` : tail;
  }

  /** A layer's own name: the last part of its path. */
  function layerName(path) {
    return path.split('/').pop() || path;
  }

  /**
   * What "Copy reference" copies: one line that tells an agent which layer
   * is meant, by path, kind, file and line, and id.
   */
  function reference(l, file) {
    const where = l.line !== null && l.line !== undefined ? `${file}:${l.line}` : file;
    return `${l.path} (${l.kind}) in ${where}, id ${l.id}`;
  }

  /** An id shortened for the menu: `6f3a…c2e1`. */
  function shortId(id) {
    const hex = id.replace(/-/g, '');
    return hex.length > 8 ? `${hex.slice(0, 4)}…${hex.slice(-4)}` : id;
  }

  /**
   * The layers that get a pin: those with a `note`, `on` or `when` line of
   * their own. A copy's lines that its component has (`inherited`) are
   * shown with the component, not on every copy.
   */
  function pinned(map) {
    return map.layers.filter((l) => (l.notes || []).some((n) => !n.inherited));
  }

  /**
   * The lines that lead from a layer on a screen to another board:
   * `{from, note, to}`, with `to` the board's layer when it is in the map
   * (on this page or board), else undefined. One per layer, line and
   * board. Lines in a component's main lead nowhere until a screen has a
   * copy, so they have none.
   */
  function links(map) {
    const byId = new Map(map.layers.map((l) => [l.id, l]));
    const seen = new Set();
    const out = [];
    for (const l of map.layers) {
      for (const n of l.notes || []) {
        if (!n.targetId || !l.screenId || n.targetId === l.screenId) {
          continue;
        }
        const key = `${l.id}|${n.line}|${n.targetId}`;
        if (seen.has(key)) {
          continue;
        }
        seen.add(key);
        out.push({ from: l, note: n, to: byId.get(n.targetId) });
      }
    }
    return out;
  }

  /** The words for a trigger: `after 2s`, `key Escape`, `hover`. */
  function triggerWords(t) {
    if (t.startsWith('after=')) {
      return `after ${t.slice(6)}`;
    }
    if (t.startsWith('key=')) {
      return `key ${t.slice(4)}`;
    }
    return t;
  }

  /**
   * The links gathered into arcs, one for each screen and board the lines
   * lead between, whatever starts them, and one for each `when` condition:
   * `{from, to, kind, label, layers, notes, shared}`, with `from` the
   * screen, `to` the board's layer (undefined when it is on another page)
   * and `layers` the layers the lines are on. The lines a component gives
   * many screens (sharedLines) make arcs of their own, `shared`. The label:
   * a when line's condition, or the triggers when one is not a click
   * (`key Enter · click`), and how many layers share the arc (`×4`).
   */
  function arcs(map) {
    const byId = new Map(map.layers.map((l) => [l.id, l]));
    const out = [];
    const found = new Map();
    const all = links(map);
    const shared = sharedLines(all);
    for (const link of all) {
      const n = link.note;
      const kind = n.kind === 'when' ? 'when' : (n.action || '').startsWith('open') ? 'open' : 'go';
      const how = n.kind === 'when' ? n.condition : n.trigger;
      // A click and a key that both go to the cart are one arc.
      const way = kind === 'when' ? `when|${how}` : 'on';
      const from = byId.get(link.from.screenId);
      if (!from) {
        continue;
      }
      const isShared = !!link.to && shared.has(link.note);
      const key = `${from.id}|${n.targetId}|${way}|${isShared}`;
      let arc = found.get(key);
      if (!arc) {
        arc = { from, to: link.to, target: n.target, kind, how, hows: [], shared: isShared, layers: [], notes: [] };
        found.set(key, arc);
        out.push(arc);
      }
      if (kind !== arc.kind) {
        arc.kind = 'go';
      }
      if (!arc.hows.includes(how)) {
        arc.hows.push(how);
      }
      if (!arc.layers.includes(link.from)) {
        arc.layers.push(link.from);
      }
      arc.notes.push(n);
    }
    for (const arc of out) {
      const parts = [];
      const words = arc.hows.filter(Boolean);
      if (arc.kind === 'when') {
        parts.push(`when ${arc.how}`);
      } else if (words.some((h) => h !== 'click')) {
        parts.push(...words.map(triggerWords));
      }
      if (arc.layers.length > Math.max(1, parts.length)) {
        parts.push(`×${arc.layers.length}`);
      }
      arc.label = parts.join(' · ');
    }
    return out;
  }

  /** From how many screens a component's line to one board makes it a tag instead of arcs. */
  const SHARED_FROM = 3;

  /**
   * The notes of `links` that a component gives many screens: its line
   * leads to one board from `SHARED_FROM` screens or more (a header's link
   * to the cart, which every screen has). Their arcs are `shared`, and the
   * preview shows them as a tag on the board's header instead of an arc
   * from every screen.
   */
  function sharedLines(list) {
    const key = (n) => `${n.file || ''}:${n.line}|${n.targetId}`;
    const from = new Map();
    for (const { from: l, note: n } of list) {
      if (n.inherited) {
        if (!from.has(key(n))) {
          from.set(key(n), new Set());
        }
        from.get(key(n)).add(l.screenId);
      }
    }
    return new Set(list.map((x) => x.note).filter((n) => n.inherited && from.get(key(n)).size >= SHARED_FROM));
  }

  /** Where arcs meet the sides of a screen, apart from one another. */
  const PORT_FROM_TOP = 28;
  const PORT_STEP = 10;
  /** The room an arc keeps above the screens it passes over (their headers) and below them. */
  const CLEAR_ABOVE = 46;
  const CLEAR_BELOW = 24;
  /** Between rows and in the margin: how far apart the lanes are, and the corners' radius. */
  const LANE_STEP = 8;
  const CORNER = 8;

  /**
   * The screens in rows, top to bottom: screens whose heights overlap
   * share one. `{ids, top, bottom}`, the ids left to right.
   */
  function rowsOf(boxes) {
    const sorted = [...boxes.entries()].sort((a, b) => a[1].y - b[1].y || a[1].x - b[1].x);
    const rows = [];
    for (const [id, b] of sorted) {
      const last = rows[rows.length - 1];
      if (last && b.y < last.bottom) {
        last.ids.push(id);
        last.bottom = Math.max(last.bottom, b.y + b.h);
      } else {
        rows.push({ ids: [id], top: b.y, bottom: b.y + b.h });
      }
    }
    for (const row of rows) {
      row.ids.sort((a, b) => boxes.get(a).x - boxes.get(b).x);
    }
    return rows;
  }

  /**
   * A path through `pts` (each turn a right angle), its corners rounded.
   */
  function roundedPath(pts, r) {
    const fmt = (p) => `${r(p.x)},${r(p.y)}`;
    // Without repeated points, or points in the middle of a straight run.
    const kept = [];
    for (const p of pts) {
      const last = kept[kept.length - 1];
      if (last && Math.abs(last.x - p.x) < 0.05 && Math.abs(last.y - p.y) < 0.05) {
        continue;
      }
      const before = kept[kept.length - 2];
      if (last && before && ((before.x === last.x && last.x === p.x) || (before.y === last.y && last.y === p.y))) {
        kept[kept.length - 1] = p;
        continue;
      }
      kept.push(p);
    }
    let d = `M${fmt(kept[0])}`;
    for (let i = 1; i < kept.length - 1; i++) {
      const [a, p, b] = [kept[i - 1], kept[i], kept[i + 1]];
      const la = Math.hypot(p.x - a.x, p.y - a.y);
      const lb = Math.hypot(b.x - p.x, b.y - p.y);
      const c = Math.min(CORNER, la / 2, lb / 2);
      const p0 = { x: p.x - ((p.x - a.x) / la) * c, y: p.y - ((p.y - a.y) / la) * c };
      const p1 = { x: p.x + ((b.x - p.x) / lb) * c, y: p.y + ((b.y - p.y) / lb) * c };
      d += ` L${fmt(p0)} Q${fmt(p)} ${fmt(p1)}`;
    }
    d += ` L${fmt(kept[kept.length - 1])}`;
    return { d, pts: kept };
  }

  /**
   * The paths of `list` (`{from, to}` screen ids, in order). Between
   * neighbours in a row, a straight line crosses the gap, side to side.
   * Further along the row, it rises in the gap after its screen to a lane
   * over the row, above the screens' names, and comes down in the gap
   * before the board into its left side. Back along the row, it leaves the bottom,
   * runs in a lane under the row and comes up into the board's bottom. To
   * another row, it goes down into the gap under its row (up a row, out of
   * its left side into the gap above it), along the gap, along the left
   * margin to the board's row when that is further, and into the board's
   * left side. No line crosses a screen. The lanes of one gap are nested,
   * the longer outside the shorter, so they don't cross. `boxes`: every
   * screen's `{x, y, w, h}` by id, in the units of the paths; `lane`, how
   * far apart the lanes are (closer for a bundle of arcs). Returns `{d,
   * mid, start, end}` for each arc, with `mid` where its label goes.
   */
  function routeArcs(list, boxes, lane = LANE_STEP) {
    const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
    const r = (v) => Math.round(v * 10) / 10;
    const rows = rowsOf(boxes);
    const rowOf = new Map();
    rows.forEach((row, i) => row.ids.forEach((id) => rowOf.set(id, i)));
    // What lies between two x positions in a screen's row, besides the two screens.
    const between = (i, x0, x1) =>
      [...boxes.entries()].filter(
        ([id, b]) =>
          id !== list[i].from &&
          id !== list[i].to &&
          rowOf.get(id) === rowOf.get(list[i].from) &&
          b.x + b.w > x0 &&
          b.x < x1,
      );
    const dirs = list.map(({ from, to }, i) => {
      const s = boxes.get(from);
      const t = boxes.get(to);
      const rs = rowOf.get(from);
      const rt = rowOf.get(to);
      if (rs !== rt) {
        return rt > rs ? 'rowDown' : 'rowUp';
      }
      // To the screen next to it: a straight line across the gap.
      if (t.x >= s.x + s.w) {
        return between(i, s.x + s.w, t.x).length ? 'over' : 'on';
      }
      if (t.x + t.w <= s.x) {
        return between(i, t.x + t.w, s.x).length ? 'back' : 'beside';
      }
      return t.y >= s.y + s.h / 2 ? 'down' : 'up';
    });
    const near = (i) => dirs[i] === 'on' || dirs[i] === 'beside';
    // The ports on each side of each screen; a straight line to the
    // screen next to it at the same height on both.
    const sideOut = { on: 'R', over: 'R', beside: 'L', back: 'bottom|out', rowDown: 'below', rowUp: 'left|out', down: 'down', up: 'up' };
    const sideIn = { on: 'L', over: 'L', beside: 'R', back: 'bottom|in', rowDown: 'L', rowUp: 'L', down: 'down|in', up: 'up|in' };
    const sides = new Map();
    const reach = (i) => {
      const s = boxes.get(list[i].from);
      const t = boxes.get(list[i].to);
      return Math.abs(t.x - s.x) + Math.abs(t.y - s.y);
    };
    const add = (key, i) => {
      if (!sides.has(key)) {
        sides.set(key, []);
      }
      sides.get(key).push(i);
    };
    list.forEach(({ from, to }, i) => {
      add(`${from}|${sideOut[dirs[i]]}`, i);
      add(`${to}|${sideIn[dirs[i]]}`, i);
    });
    for (const [key, v] of sides) {
      if (key.endsWith('|bottom|out') || key.endsWith('|bottom|in')) {
        // Back under the row: the shorter arcs inside, nearer the corner they turn at.
        v.sort((a, b) => reach(a) - reach(b) || a - b);
      } else if (key.endsWith('|L') || key.endsWith('|R')) {
        // Those that come down from over the row first, the farthest
        // highest; then the straight lines, onward above back, below the
        // first so that they don't cross their way down; then those that
        // come up from below.
        const rank = (i) => (dirs[i] === 'on' ? 1 : dirs[i] === 'beside' ? 2 : dirs[i] === 'rowUp' ? 3 : 0);
        v.sort((a, b) => rank(a) - rank(b) || (near(a) ? a - b : reach(b) - reach(a)) || a - b);
      } else {
        v.sort((a, b) => reach(b) - reach(a) || a - b);
      }
    }
    const slot = (key, i) => sides.get(key).indexOf(i);
    const port = (i) => {
      const { from, to } = list[i];
      const s = boxes.get(from);
      const t = boxes.get(to);
      const so = slot(`${from}|${sideOut[dirs[i]]}`, i);
      const ti = slot(`${to}|${sideIn[dirs[i]]}`, i);
      const side = (b, k) => clamp(b.y + PORT_FROM_TOP + k * PORT_STEP, b.y + 4, b.y + b.h - 4);
      switch (dirs[i]) {
        case 'on':
        case 'beside': {
          // Level: as high on both, within both.
          const top = Math.max(s.y, t.y);
          const foot = Math.min(s.y + s.h, t.y + t.h);
          const y = clamp(top + PORT_FROM_TOP + Math.max(so, ti) * PORT_STEP, top + 4, Math.max(top + 4, foot - 4));
          return dirs[i] === 'on'
            ? { a: { x: s.x + s.w, y }, b: { x: t.x, y } }
            : { a: { x: s.x, y }, b: { x: t.x + t.w, y } };
        }
        case 'over':
          return { a: { x: s.x + s.w, y: side(s, so) }, b: { x: t.x, y: side(t, ti) } };
        case 'back':
          return {
            a: { x: clamp(s.x + 16 + so * PORT_STEP, s.x + 4, s.x + s.w - 4), y: s.y + s.h },
            b: { x: clamp(t.x + t.w - 16 - ti * PORT_STEP, t.x + 4, t.x + t.w - 4), y: t.y + t.h },
          };
        case 'rowDown':
          return { a: { x: clamp(s.x + s.w / 2 + so * PORT_STEP, s.x + 4, s.x + s.w - 4), y: s.y + s.h }, b: { x: t.x, y: side(t, ti) } };
        case 'rowUp':
          return { a: { x: s.x, y: clamp(s.y + s.h - 20 - so * PORT_STEP, s.y + 4, s.y + s.h - 4) }, b: { x: t.x, y: side(t, ti) } };
        default: {
          const down = dirs[i] === 'down';
          return {
            a: { x: clamp(s.x + s.w / 2 + so * PORT_STEP, s.x + 4, s.x + s.w - 4), y: down ? s.y + s.h : s.y },
            b: { x: clamp(t.x + t.w / 2 - ti * PORT_STEP, t.x + 4, t.x + t.w - 4), y: down ? t.y : t.y + t.h },
          };
        }
      }
    };
    const ports = list.map((_, i) => port(i));
    const corners = planLanes(list, dirs, ports, boxes, rows, rowOf, clamp, lane);

    return list.map((_, i) => {
      const { a, b } = ports[i];
      const dir = dirs[i];
      if (corners.has(i)) {
        const { d, pts } = roundedPath(corners.get(i), r);
        // The label on the lane over (or under) the row, or the longest run
        // along a gap.
        let mid = { x: (pts[0].x + pts[1].x) / 2, y: (pts[0].y + pts[1].y) / 2 };
        let best = -Infinity;
        for (let k = 1; k < pts.length; k++) {
          const run = dir === 'over' ? -pts[k].y : dir === 'back' ? pts[k].y : Math.abs(pts[k].x - pts[k - 1].x);
          if (pts[k].y === pts[k - 1].y && run > best) {
            best = run;
            mid = { x: (pts[k].x + pts[k - 1].x) / 2, y: pts[k].y };
          }
        }
        return { d, mid, start: pts[0], end: pts[pts.length - 1] };
      }
      if (dir === 'on' || dir === 'beside') {
        // To the screen next to it: straight across the gap.
        return {
          d: `M${r(a.x)},${r(a.y)} L${r(b.x)},${r(b.y)}`,
          mid: { x: (a.x + b.x) / 2, y: a.y },
          start: a,
          end: b,
        };
      }
      const down = dir === 'down';
      const c = Math.max(24, Math.abs(b.y - a.y) / 2) * (down ? 1 : -1);
      return {
        d: `M${r(a.x)},${r(a.y)} C${r(a.x)},${r(a.y + c)} ${r(b.x)},${r(b.y - c)} ${r(b.x)},${r(b.y)}`,
        mid: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 },
        start: a,
        end: b,
      };
    });
  }

  /**
   * The corner points of the arcs that run in lanes (`over`, `back`,
   * `rowDown`, `rowUp`), by index into `list`. Gap `g` is the one above row
   * `g` (gap 0 above the first row, the last one under the last row). In
   * a gap, the lanes of arcs that come down into it from the row above lie
   * high, the shorter nearer the row, and those that go down into the row
   * below lie low, above that row's names, the shorter nearer them; in the
   * gap between two screens, the lanes go up and down beside them.
   */
  function planLanes(list, dirs, ports, boxes, rows, rowOf, clamp, lane) {
    const plans = new Map();
    const minX = Math.min(...[...boxes.values()].map((b) => b.x));
    const inRow = (id) =>
      rows[rowOf.get(id)].ids.map((o) => boxes.get(o)).filter((o) => o !== boxes.get(id));
    // The free x just left (or right) of a screen, in its row: the side of
    // the screen next to it, or none when there is none (the margin).
    const leftOf = (id) => {
      const b = boxes.get(id);
      const before = inRow(id).filter((o) => o.x + o.w <= b.x + 0.5);
      return before.length ? Math.max(...before.map((o) => o.x + o.w)) : undefined;
    };
    const rightOf = (id) => {
      const b = boxes.get(id);
      const after = inRow(id).filter((o) => o.x >= b.x + b.w - 0.5);
      return after.length ? Math.min(...after.map((o) => o.x)) : b.x + b.w + 2 * CLEAR_BELOW;
    };
    const margins = [];
    const gaps = new Map();
    const columns = new Map();
    const use = (map, key, entry) => {
      if (!map.has(key)) {
        map.set(key, []);
      }
      map.get(key).push(entry);
    };
    list.forEach(({ from, to }, i) => {
      const dir = dirs[i];
      const { a, b } = ports[i];
      const rs = rowOf.get(from);
      const rt = rowOf.get(to);
      if (dir === 'over') {
        plans.set(i, { dir, a, b });
        use(columns, `R|${from}`, { i, y: a.y, rise: true });
        use(gaps, rs, { i, n: 1, end: 'below', span: b.x - a.x });
        use(columns, `L|${to}`, { i, y: b.y });
        return;
      }
      if (dir === 'back') {
        plans.set(i, { dir, a, b });
        use(gaps, rs + 1, { i, n: 1, end: 'above', span: a.x - b.x });
        return;
      }
      if (dir !== 'rowDown' && dir !== 'rowUp') {
        return;
      }
      const down = dir === 'rowDown';
      const plan = {
        dir,
        a,
        b,
        g1: down ? rs + 1 : rs,
        g2: down ? rt : rt + 1,
        // Up a row, out through the gap left of the screen, or the margin.
        out: down ? undefined : leftOf(from) === undefined ? 'margin' : from,
        in: leftOf(to) === undefined ? 'margin' : to,
      };
      plan.direct = plan.g1 === plan.g2 && plan.out !== 'margin';
      plan.margin = !plan.direct || plan.in === 'margin';
      const sx = boxes.get(from).x;
      const tx = boxes.get(to).x;
      if (plan.out !== 'margin') {
        const x = down ? a.x : sx;
        const to1 = plan.direct ? tx : minX;
        use(gaps, plan.g1, { i, n: 1, end: down ? 'above' : 'below', span: Math.abs(x - to1) });
      }
      if (!plan.direct && plan.in !== 'margin') {
        use(gaps, plan.g2, { i, n: 2, end: down ? 'below' : 'above', span: tx - minX });
      }
      if (plan.out && plan.out !== 'margin') {
        use(columns, `L|${plan.out}`, { i, y: a.y, rise: true });
      }
      if (plan.in !== 'margin') {
        use(columns, `L|${plan.in}`, { i, y: b.y, rise: !down });
      }
      if (plan.margin) {
        margins.push(i);
      }
      plans.set(i, plan);
    });

    // The lanes along each gap.
    const laneY = new Map();
    for (const [g, entries] of gaps) {
      const high = entries.filter((e) => e.end === 'above').sort((p, q) => p.span - q.span || p.i - q.i);
      const low = entries.filter((e) => e.end === 'below').sort((p, q) => q.span - p.span || p.i - q.i);
      const top = g > 0 ? rows[g - 1].bottom : -Infinity;
      let bottom = g < rows.length ? rows[g].top - CLEAR_ABOVE : Infinity;
      let step = lane;
      let pad = 14;
      if (top !== -Infinity && bottom !== Infinity) {
        // Too little room above the names (zoomed far out): over them
        // rather than lanes on top of one another, or over the screens.
        const n = high.length + low.length;
        const least = 6 + (n - 1) * 3;
        if (bottom - top < least) {
          bottom = Math.max(top + 4, Math.min(rows[g].top - 3, top + least));
        }
        const room = bottom - top;
        pad = clamp(room / 6, 2, 14);
        step = n > 1 ? clamp((room - 2 * pad) / (n - 1), 1, lane) : 0;
      }
      high.forEach((e, k) => laneY.set(`${e.i}|${e.n}`, top + pad + k * step));
      low.forEach((e, k) => laneY.set(`${e.i}|${e.n}`, bottom - pad - (low.length - 1 - k) * step));
    }
    // The lanes beside a screen, in the gap next to it: the first nearest
    // the screen. Into its left side from above, the highest port nearest;
    // then those that leave it or come up from below, the lowest nearest.
    const laneX = new Map();
    for (const [key, entries] of columns) {
      const [side, id] = key.split('|');
      const b = boxes.get(id);
      const right = side === 'R';
      const room = right ? rightOf(id) - (b.x + b.w) : b.x - leftOf(id);
      if (right) {
        entries.sort((p, q) => p.y - q.y || p.i - q.i);
      } else {
        entries.sort((p, q) => (p.rise ? 1 : 0) - (q.rise ? 1 : 0) || (p.rise ? q.y - p.y : p.y - q.y) || p.i - q.i);
      }
      const pad = clamp(room / 5, 2, 12);
      const step = entries.length > 1 ? clamp((room / 2 - pad) / (entries.length - 1), 1.5, lane) : 0;
      entries.forEach((e, k) => laneX.set(`${e.i}|${key}`, right ? b.x + b.w + pad + k * step : b.x - pad - k * step));
    }
    // Lanes in the margin: the longer runs outside the shorter ones.
    const span = (i) => {
      const p = plans.get(i);
      return Math.abs(p.b.y - p.a.y);
    };
    margins.sort((p, q) => span(p) - span(q) || p - q);
    margins.forEach((i, k) => {
      plans.get(i).mx = minX - 16 - k * lane;
    });

    const out = new Map();
    for (const [i, p] of plans) {
      const { from, to } = list[i];
      if (p.dir === 'over') {
        const y = laneY.get(`${i}|1`);
        const xr = laneX.get(`${i}|R|${from}`);
        const xl = laneX.get(`${i}|L|${to}`);
        out.set(i, [p.a, { x: xr, y: p.a.y }, { x: xr, y }, { x: xl, y }, { x: xl, y: p.b.y }, p.b]);
        continue;
      }
      if (p.dir === 'back') {
        const y = laneY.get(`${i}|1`);
        out.set(i, [p.a, { x: p.a.x, y }, { x: p.b.x, y }, p.b]);
        continue;
      }
      const pts = [p.a];
      const y1 = laneY.get(`${i}|1`);
      let x;
      if (p.out === undefined) {
        // Down: out of the bottom into the gap.
        pts.push({ x: p.a.x, y: y1 });
        x = p.a.x;
      } else if (p.out === 'margin') {
        pts.push({ x: p.mx, y: p.a.y });
        x = p.mx;
      } else {
        const cx = laneX.get(`${i}|L|${p.out}`);
        pts.push({ x: cx, y: p.a.y }, { x: cx, y: y1 });
        x = cx;
      }
      const ex = p.in === 'margin' ? p.mx : laneX.get(`${i}|L|${p.in}`);
      if (p.direct) {
        pts.push({ x: ex, y: y1 });
      } else {
        if (x !== p.mx) {
          pts.push({ x: p.mx, y: y1 });
        }
        if (p.in !== 'margin') {
          const y2 = laneY.get(`${i}|2`);
          pts.push({ x: p.mx, y: y2 }, { x: ex, y: y2 });
        }
      }
      pts.push({ x: ex, y: p.b.y }, p.b);
      out.set(i, pts);
    }
    return out;
  }

  /** What a line says, in a few words: `click → Home`, `when offline`. */
  function noteSummary(n) {
    const head = n.kind === 'on' ? n.trigger : n.kind === 'when' ? `when ${n.condition}` : '';
    if (n.kind === 'note') {
      return n.text || '';
    }
    const action = n.target ? `${n.action.split(' ')[0]} → ${n.target}` : n.action || '';
    const parts = [head, action].filter(Boolean).join(' · ');
    return n.text ? `${parts}: ${n.text}` : parts;
  }

  // ---- Play ----------------------------------------------------------------
  // Play shows one screen (a top-level board) at a time and follows the
  // on lines: clicks, hovers, keys and timers. Its state is
  // `{screen, overlays, history}`, by the boards' ids.

  /** The top-level boards, the screens Play moves between. */
  function screensOf(map) {
    return map.layers.filter((l) => l.kind === 'board' && !l.path.includes('/'));
  }

  /** The flows (`start=`): `{name, screen}`, in drawing order. */
  function flowsOf(map) {
    return screensOf(map)
      .filter((s) => s.start)
      .map((s) => ({ name: s.start, screen: s }));
  }

  /** The screen layer `l` is on (itself, for a screen). */
  function screenOf(map, l) {
    const top = l.path.split('/')[0];
    const cx = l.x + l.width / 2;
    const cy = l.y + l.height / 2;
    return screensOf(map).find(
      (s) => s.path === top && cx >= s.x && cx <= s.x + s.width && cy >= s.y && cy <= s.y + s.height,
    );
  }

  /**
   * The layers of screen `screenId` with `on` lines that do something,
   * topmost first: `{layer, lines}`.
   */
  function hotspots(map, screenId) {
    const out = [];
    for (let i = map.layers.length - 1; i >= 0; i--) {
      const l = map.layers[i];
      if (l.screenId !== screenId) {
        continue;
      }
      const lines = (l.notes || []).filter((n) => n.kind === 'on' && n.action !== 'none');
      if (lines.length) {
        out.push({ layer: l, lines });
      }
    }
    return out;
  }

  /**
   * The topmost hotspot at canvas point (x, y) with a line for one of
   * `triggers`, the first trigger preferred: `{layer, line}`.
   */
  function hotspotAt(spots, x, y, triggers) {
    for (const s of spots) {
      const l = s.layer;
      if (x < l.x || x > l.x + l.width || y < l.y || y > l.y + l.height) {
        continue;
      }
      for (const t of triggers) {
        const line = s.lines.find((n) => n.trigger === t);
        if (line) {
          return { layer: l, line };
        }
      }
    }
    return undefined;
  }

  /** Milliseconds of an `after=` trigger (`2s`, `1.5s`, `500ms`), or undefined. */
  function afterMs(trigger) {
    const m = /^after=(\d+(?:\.\d+)?)(ms|s)$/.exec(trigger || '');
    return m ? Number(m[1]) * (m[2] === 's' ? 1000 : 1) : undefined;
  }

  /** Other names people give keys, as a keydown's `key` has them (lower case). */
  const KEY_NAMES = {
    esc: 'escape',
    return: 'enter',
    space: ' ',
    spacebar: ' ',
    left: 'arrowleft',
    right: 'arrowright',
    up: 'arrowup',
    down: 'arrowdown',
    del: 'delete',
  };

  /** Whether a `key=` trigger is the key a keydown's `key` names. */
  function keyMatches(trigger, key) {
    const m = /^key=(.+)$/.exec(trigger || '');
    if (!m) {
      return false;
    }
    const norm = (k) => {
      const low = k.toLowerCase();
      return KEY_NAMES[low] ?? low;
    };
    return norm(m[1]) === norm(key);
  }

  /**
   * Play's state after line `n` runs. `go` replaces the screen and closes
   * what is open over it; `open` lays a board over it; `close` takes the
   * top one away; `back` closes the top one, else returns to the previous
   * screen. Anything else (`url`, `set`, a line with no action) leaves the
   * state as it is, the same object.
   */
  function playStep(s, n) {
    const verb = (n.action || '').split(' ')[0];
    if (verb === 'go' && n.targetId) {
      if (n.targetId === s.screen && s.overlays.length === 0) {
        return s;
      }
      return { screen: n.targetId, overlays: [], history: [...s.history, s.screen] };
    }
    if (verb === 'open' && n.targetId) {
      return { ...s, overlays: [...s.overlays, n.targetId] };
    }
    if (verb === 'close' && s.overlays.length) {
      return { ...s, overlays: s.overlays.slice(0, -1) };
    }
    if (verb === 'back') {
      if (s.overlays.length) {
        return { ...s, overlays: s.overlays.slice(0, -1) };
      }
      if (s.history.length) {
        return { screen: s.history[s.history.length - 1], overlays: [], history: s.history.slice(0, -1) };
      }
    }
    return s;
  }

  /**
   * Where a board of size (w, h) opened over screen `base` goes, in canvas
   * units from the screen's corner: over it when it is the same size; at
   * its bottom when it is as wide (a sheet); centred otherwise.
   */
  function overlayAt(base, w, h) {
    const same = (a, b) => Math.abs(a - b) < 1;
    if (same(w, base.width) && same(h, base.height)) {
      return { x: 0, y: 0 };
    }
    if (same(w, base.width)) {
      return { x: 0, y: base.height - h };
    }
    return { x: (base.width - w) / 2, y: (base.height - h) / 2 };
  }

  exports.layerAt = layerAt;
  exports.pinned = pinned;
  exports.links = links;
  exports.arcs = arcs;
  exports.routeArcs = routeArcs;
  exports.triggerWords = triggerWords;
  exports.noteSummary = noteSummary;
  exports.screensOf = screensOf;
  exports.flowsOf = flowsOf;
  exports.screenOf = screenOf;
  exports.hotspots = hotspots;
  exports.hotspotAt = hotspotAt;
  exports.afterMs = afterMs;
  exports.keyMatches = keyMatches;
  exports.playStep = playStep;
  exports.overlayAt = overlayAt;
  exports.layerName = layerName;
  exports.reference = reference;
  exports.shortId = shortId;
  exports.shortPath = shortPath;
  exports.layersOnLine = layersOnLine;
  exports.layersFrom = layersFrom;
})(typeof module !== 'undefined' ? module.exports : (globalThis.kakuLayers = {}));

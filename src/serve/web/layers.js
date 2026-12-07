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

  /** The layers that came from source line `line` (`repeat=` makes several). */
  function layersOnLine(map, line) {
    return map.layers.filter((l) => l.line === line);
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
   * The links gathered into arcs, one for each screen, board, kind (`go`,
   * `open` or `when`) and trigger or condition: `{from, to, kind, label,
   * layers, notes, shared}`, with `from` the screen, `to` the board's layer
   * (undefined when it is on another page) and `layers` the layers the
   * lines are on. The lines a component gives many screens (sharedLines)
   * make arcs of their own, `shared`. The label: a when line's condition,
   * a trigger other than a click, and how many layers share the arc (`×4`).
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
      const from = byId.get(link.from.screenId);
      if (!from) {
        continue;
      }
      const isShared = !!link.to && shared.has(link.note);
      const key = `${from.id}|${n.targetId}|${kind}|${how}|${isShared}`;
      let arc = found.get(key);
      if (!arc) {
        arc = { from, to: link.to, target: n.target, kind, how, shared: isShared, layers: [], notes: [] };
        found.set(key, arc);
        out.push(arc);
      }
      if (!arc.layers.includes(link.from)) {
        arc.layers.push(link.from);
      }
      arc.notes.push(n);
    }
    for (const arc of out) {
      const parts = [];
      if (arc.kind === 'when') {
        parts.push(`when ${arc.how}`);
      } else if (arc.how && arc.how !== 'click') {
        parts.push(triggerWords(arc.how));
      }
      if (arc.layers.length > 1) {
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
   * The paths of `list` (`{from, to}` screen ids, in order). In a row,
   * onward arcs leave the right side of their screen and enter the left
   * side of the board they lead to, over the screens in between; arcs back
   * leave the bottom and dip below the screens in between into the board's
   * bottom. To another row, an arc goes down into the gap under its row
   * (up a row, out of its left side into the gap above it), along the gap,
   * along the left margin to the board's row when that is further, and
   * into the board's left side: no line crosses a screen. Arcs that share
   * a side sit apart, the longer ones outside the shorter ones, and those
   * in a gap or the margin in lanes. `boxes`: every screen's `{x, y, w, h}`
   * by id, in the units of the paths; `lane`, how far apart the lanes are
   * (closer for a bundle of arcs). Returns `{d, mid, start, end}` for each
   * arc, with `mid` the top (or bottom) of the arc, for its label.
   */
  function routeArcs(list, boxes, lane = LANE_STEP) {
    const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
    const r = (v) => Math.round(v * 10) / 10;
    const rows = rowsOf(boxes);
    const rowOf = new Map();
    rows.forEach((row, i) => row.ids.forEach((id) => rowOf.set(id, i)));
    const dirs = list.map(({ from, to }) => {
      const s = boxes.get(from);
      const t = boxes.get(to);
      const rs = rowOf.get(from);
      const rt = rowOf.get(to);
      if (rs !== rt) {
        return rt > rs ? 'rowDown' : 'rowUp';
      }
      if (t.x >= s.x + s.w) {
        return 'on';
      }
      if (t.x + t.w <= s.x) {
        return 'back';
      }
      return t.y >= s.y + s.h / 2 ? 'down' : 'up';
    });
    // The arcs on each side of each screen, the farthest first. An arc
    // from another row comes into the left side, as an onward one does.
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
      const d = dirs[i];
      add(`${from}|${d}|out`, i);
      add(`${to}|${d === 'rowDown' || d === 'rowUp' ? 'on' : d}|in`, i);
    });
    for (const v of sides.values()) {
      v.sort((a, b) => reach(b) - reach(a) || a - b);
    }
    const slot = (key, i) => sides.get(key).indexOf(i);
    // What lies between two x positions in a screen's row, besides the two screens.
    const between = (i, x0, x1) =>
      [...boxes.entries()]
        .filter(
          ([id, b]) =>
            id !== list[i].from &&
            id !== list[i].to &&
            rowOf.get(id) === rowOf.get(list[i].from) &&
            b.x + b.w > x0 &&
            b.x < x1,
        )
        .map(([, b]) => b);

    const crossing = planRows(list, dirs, boxes, rows, rowOf, (key, i) => slot(key, i), clamp, lane);

    return list.map(({ from, to }, i) => {
      const s = boxes.get(from);
      const t = boxes.get(to);
      const dir = dirs[i];
      if (dir === 'rowDown' || dir === 'rowUp') {
        const { d, pts } = roundedPath(crossing.get(i), r);
        // The label on the longest run along a gap.
        let mid = { x: (pts[0].x + pts[1].x) / 2, y: (pts[0].y + pts[1].y) / 2 };
        let best = -1;
        for (let k = 1; k < pts.length; k++) {
          const run = Math.abs(pts[k].x - pts[k - 1].x);
          if (pts[k].y === pts[k - 1].y && run > best) {
            best = run;
            mid = { x: (pts[k].x + pts[k - 1].x) / 2, y: pts[k].y };
          }
        }
        return { d, mid, start: pts[0], end: pts[pts.length - 1] };
      }
      const so = slot(`${from}|${dir}|out`, i);
      const ti = slot(`${to}|${dir}|in`, i);
      if (dir === 'on') {
        const a = { x: s.x + s.w, y: clamp(s.y + PORT_FROM_TOP + so * PORT_STEP, s.y + 4, s.y + s.h - 4) };
        const b = { x: t.x, y: clamp(t.y + PORT_FROM_TOP + ti * PORT_STEP, t.y + 4, t.y + t.h - 4) };
        const over = between(i, a.x, b.x).filter((o) => o.y + o.h > Math.min(a.y, b.y));
        const base = (a.y + b.y) / 2;
        let h;
        if (over.length || list[i].tall) {
          // Over the headers, but under the row above.
          const row = rowOf.get(from);
          const roof = row > 0 ? rows[row - 1].bottom + 6 : -Infinity;
          const ceiling = Math.max(roof, Math.min(...over.map((o) => o.y), s.y, t.y) - CLEAR_ABOVE - so * PORT_STEP);
          h = Math.max(36, (base - ceiling) / 0.75);
        } else {
          h = 30 + so * PORT_STEP;
        }
        // Out of the side and into the other one level, so that the head
        // points into the board: up to the top, across, and down.
        const gap = b.x - a.x;
        const top = base - 0.75 * h;
        const m = (a.x + b.x) / 2;
        const k = Math.min(gap / 2, Math.max(16, h * 0.6));
        return {
          d:
            `M${r(a.x)},${r(a.y)} C${r(a.x + k)},${r(a.y)} ${r(a.x + k)},${r(top)} ${r(m)},${r(top)}` +
            ` C${r(b.x - k)},${r(top)} ${r(b.x - k)},${r(b.y)} ${r(b.x)},${r(b.y)}`,
          mid: { x: m, y: top },
          start: a,
          end: b,
        };
      }
      if (dir === 'back') {
        const a = { x: clamp(s.x + 16 + so * PORT_STEP, s.x + 4, s.x + s.w - 4), y: s.y + s.h };
        const b = { x: clamp(t.x + t.w - 16 - ti * PORT_STEP, t.x + 4, t.x + t.w - 4), y: t.y + t.h };
        const under = between(i, b.x, a.x).filter((o) => o.y < Math.max(a.y, b.y) + CLEAR_BELOW);
        const foot = Math.max(a.y, b.y, ...under.map((o) => o.y + o.h));
        // Above the headers of the row below.
        const row = rowOf.get(from);
        const floor = row < rows.length - 1 ? rows[row + 1].top - CLEAR_ABOVE - 4 : Infinity;
        const h = Math.min(36 + so * PORT_STEP + Math.min(80, (a.x - b.x) * 0.06), Math.max(12, (floor - foot) / 0.75));
        let d = `M${r(a.x)},${r(a.y)}`;
        if (foot > a.y) {
          d += ` L${r(a.x)},${r(foot)}`;
        }
        d += ` C${r(a.x)},${r(foot + h)} ${r(b.x)},${r(foot + h)} ${r(b.x)},${r(foot)}`;
        if (foot > b.y) {
          d += ` L${r(b.x)},${r(b.y)}`;
        }
        return { d, mid: { x: (a.x + b.x) / 2, y: foot + 0.75 * h }, start: a, end: b };
      }
      const down = dir === 'down';
      const a = { x: clamp(s.x + s.w / 2 + so * PORT_STEP, s.x + 4, s.x + s.w - 4), y: down ? s.y + s.h : s.y };
      const b = { x: clamp(t.x + t.w / 2 - ti * PORT_STEP, t.x + 4, t.x + t.w - 4), y: down ? t.y : t.y + t.h };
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
   * The corner points of the arcs between rows (`rowDown`, `rowUp`), by
   * index into `list`. Gap `g` is the one above row `g` (gap 0 above the
   * first row, the last one under the last row); each arc runs along one
   * gap, or two with the margin between them, in a lane of its own.
   */
  function planRows(list, dirs, boxes, rows, rowOf, slot, clamp, lane) {
    const plans = new Map();
    const minX = Math.min(...[...boxes.values()].map((b) => b.x));
    // The free x just left of a screen, in its row: the right side of the
    // screen before it, or none when it is the first (the margin).
    const leftOf = (id) => {
      const b = boxes.get(id);
      const before = rows[rowOf.get(id)].ids
        .map((o) => boxes.get(o))
        .filter((o) => o !== b && o.x + o.w <= b.x + 0.5);
      return before.length ? Math.max(...before.map((o) => o.x + o.w)) : undefined;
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
      if (dir !== 'rowDown' && dir !== 'rowUp') {
        return;
      }
      const s = boxes.get(from);
      const t = boxes.get(to);
      const down = dir === 'rowDown';
      const rs = rowOf.get(from);
      const rt = rowOf.get(to);
      const so = slot(`${from}|${dir}|out`, i);
      const ti = slot(`${to}|on|in`, i);
      const plan = {
        a: down
          ? { x: clamp(s.x + s.w / 2 + so * PORT_STEP, s.x + 4, s.x + s.w - 4), y: s.y + s.h }
          : { x: s.x, y: clamp(s.y + s.h - 20 - so * PORT_STEP, s.y + 4, s.y + s.h - 4) },
        b: { x: t.x, y: clamp(t.y + PORT_FROM_TOP + ti * PORT_STEP, t.y + 4, t.y + t.h - 4) },
        g1: down ? rs + 1 : rs,
        g2: down ? rt : rt + 1,
        // Up a row, out through the gap left of the screen, or the margin.
        out: down ? undefined : leftOf(from) === undefined ? 'margin' : from,
        in: leftOf(to) === undefined ? 'margin' : to,
      };
      plan.direct = plan.g1 === plan.g2 && plan.out !== 'margin';
      plan.margin = !plan.direct || plan.in === 'margin';
      if (plan.out !== 'margin') {
        use(gaps, plan.g1, { i, end: down ? 'above' : 'below', far: down ? plan.a.x : s.x });
      }
      if (!plan.direct && plan.in !== 'margin') {
        use(gaps, plan.g2, { i, end: down ? 'below' : 'above', far: t.x, second: true });
      }
      if (plan.out && plan.out !== 'margin') {
        use(columns, plan.out, i);
      }
      if (plan.in !== 'margin') {
        use(columns, plan.in, i);
      }
      if (plan.margin) {
        margins.push(i);
      }
      plans.set(i, plan);
    });

    // Lanes along each gap: those whose ends come from above first, the
    // one reaching furthest right lowest; then those whose ends go below,
    // the one reaching furthest right highest. So no two cross in a gap.
    const laneY = new Map();
    for (const [g, entries] of gaps) {
      entries.sort((p, q) => {
        if (p.end !== q.end) {
          return p.end === 'above' ? -1 : 1;
        }
        return p.end === 'above' ? p.far - q.far : q.far - p.far;
      });
      const top = g > 0 ? rows[g - 1].bottom : -Infinity;
      const bottom = g < rows.length ? rows[g].top - CLEAR_ABOVE : Infinity;
      const n = entries.length;
      let first;
      let step = lane;
      if (top === -Infinity) {
        first = bottom - 12 - (n - 1) * lane;
      } else if (bottom === Infinity) {
        first = top + 20;
      } else {
        const room = Math.max(bottom - top, 8);
        const pad = clamp(room / 4, 3, 16);
        step = n > 1 ? clamp((room - 2 * pad) / (n - 1), 2, lane) : 0;
        first = top + pad;
      }
      entries.forEach((e, k) => laneY.set(`${e.i}|${e.second ? 2 : 1}`, first + k * step));
    }
    // Lanes in the gap left of a screen: the first nearest the screen.
    const laneX = new Map();
    for (const [id, entries] of columns) {
      const x = boxes.get(id).x;
      const room = x - leftOf(id);
      const pad = clamp(room / 4, 3, 14);
      const step = entries.length > 1 ? clamp((room - 2 * pad) / (entries.length - 1), 2, lane) : 0;
      entries.forEach((i, k) => laneX.set(`${i}|${id}`, x - pad - k * step));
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
        const cx = laneX.get(`${i}|${p.out}`);
        pts.push({ x: cx, y: p.a.y }, { x: cx, y: y1 });
        x = cx;
      }
      const ex = p.in === 'margin' ? p.mx : laneX.get(`${i}|${p.in}`);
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
})(typeof module !== 'undefined' ? module.exports : (globalThis.kakuLayers = {}));

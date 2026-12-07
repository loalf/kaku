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
   * layers, notes}`, with `from` the screen, `to` the board's layer (undefined
   * when it is on another page) and `layers` the layers the lines are on.
   * The label: a when line's condition, a trigger other than a click, and
   * how many layers share the arc (`×4`).
   */
  function arcs(map) {
    const byId = new Map(map.layers.map((l) => [l.id, l]));
    const out = [];
    const found = new Map();
    for (const link of links(map)) {
      const n = link.note;
      const kind = n.kind === 'when' ? 'when' : (n.action || '').startsWith('open') ? 'open' : 'go';
      const how = n.kind === 'when' ? n.condition : n.trigger;
      const from = byId.get(link.from.screenId);
      if (!from) {
        continue;
      }
      const key = `${from.id}|${n.targetId}|${kind}|${how}`;
      let arc = found.get(key);
      if (!arc) {
        arc = { from, to: link.to, target: n.target, kind, how, layers: [], notes: [] };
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

  /** Where arcs meet the sides of a screen, apart from one another. */
  const PORT_FROM_TOP = 28;
  const PORT_STEP = 10;
  /** The room an arc keeps above the screens it passes over (their headers) and below them. */
  const CLEAR_ABOVE = 46;
  const CLEAR_BELOW = 24;

  /**
   * The paths of `list` (`{from, to}` screen ids, in order): onward arcs
   * leave the right side of their screen and enter the left side of the
   * board they lead to, over the screens in between; arcs back leave the
   * bottom and dip below the screens in between into the board's bottom;
   * a board above or below is reached straight up or down. Arcs that share
   * a side sit apart, the longer ones outside the shorter ones, so they
   * don't cross. `boxes`: every screen's `{x, y, w, h}` by id, in the
   * units of the paths. Returns `{d, mid, start, end}` for each arc, with
   * `mid` the top (or bottom) of the arc, for its label.
   */
  function routeArcs(list, boxes) {
    const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
    const r = (v) => Math.round(v * 10) / 10;
    const dirs = list.map(({ from, to }) => {
      const s = boxes.get(from);
      const t = boxes.get(to);
      if (t.x >= s.x + s.w) {
        return 'on';
      }
      if (t.x + t.w <= s.x) {
        return 'back';
      }
      return t.y >= s.y + s.h / 2 ? 'down' : 'up';
    });
    // The arcs on each side of each screen, the farthest first.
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
      add(`${to}|${d}|in`, i);
    });
    for (const v of sides.values()) {
      v.sort((a, b) => reach(b) - reach(a) || a - b);
    }
    const slot = (key, i) => sides.get(key).indexOf(i);
    // What lies between two x positions, besides the two screens.
    const between = (i, x0, x1) =>
      [...boxes.entries()]
        .filter(([id, b]) => id !== list[i].from && id !== list[i].to && b.x + b.w > x0 && b.x < x1)
        .map(([, b]) => b);

    return list.map(({ from, to }, i) => {
      const s = boxes.get(from);
      const t = boxes.get(to);
      const dir = dirs[i];
      const so = slot(`${from}|${dir}|out`, i);
      const ti = slot(`${to}|${dir}|in`, i);
      if (dir === 'on') {
        const a = { x: s.x + s.w, y: clamp(s.y + PORT_FROM_TOP + so * PORT_STEP, s.y + 4, s.y + s.h - 4) };
        const b = { x: t.x, y: clamp(t.y + PORT_FROM_TOP + ti * PORT_STEP, t.y + 4, t.y + t.h - 4) };
        const over = between(i, a.x, b.x).filter((o) => o.y + o.h > Math.min(a.y, b.y));
        const base = (a.y + b.y) / 2;
        let h;
        if (over.length || list[i].tall) {
          const ceiling = Math.min(...over.map((o) => o.y), s.y, t.y) - CLEAR_ABOVE - so * PORT_STEP;
          h = Math.max(36, (base - ceiling) / 0.75);
        } else {
          h = 30 + so * PORT_STEP;
        }
        // Across a narrow gap, a tall arc bows out past its ends, round
        // rather than a spike.
        const gap = b.x - a.x;
        const c = h > 60 && gap < 80 ? -Math.min(28, h / 4) : Math.min(24, gap / 4);
        return {
          d: `M${r(a.x)},${r(a.y)} C${r(a.x + c)},${r(a.y - h)} ${r(b.x - c)},${r(b.y - h)} ${r(b.x)},${r(b.y)}`,
          mid: { x: (a.x + b.x) / 2, y: base - 0.75 * h },
          start: a,
          end: b,
        };
      }
      if (dir === 'back') {
        const a = { x: clamp(s.x + 16 + so * PORT_STEP, s.x + 4, s.x + s.w - 4), y: s.y + s.h };
        const b = { x: clamp(t.x + t.w - 16 - ti * PORT_STEP, t.x + 4, t.x + t.w - 4), y: t.y + t.h };
        const under = between(i, b.x, a.x).filter((o) => o.y < Math.max(a.y, b.y) + CLEAR_BELOW);
        const foot = Math.max(a.y, b.y, ...under.map((o) => o.y + o.h));
        const h = 36 + so * PORT_STEP + Math.min(80, (a.x - b.x) * 0.06);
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

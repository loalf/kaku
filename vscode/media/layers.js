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

  /**
   * An arrow from box `s` to box `t` (`{x, y, w, h}`): out of the side of
   * `s` that faces `t` and into the facing side of `t`, as an SVG cubic.
   * With `lift`, a sideways arrow arches that far up, over what lies
   * between. Returns the path, its middle (for a label) and its end point.
   */
  function arrow(s, t, lift) {
    lift = lift || 0;
    const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
    let a;
    let b;
    let horizontal = true;
    if (t.x >= s.x + s.w) {
      const y = s.y + s.h / 2;
      a = { x: s.x + s.w, y };
      b = { x: t.x, y: clamp(y, t.y + Math.min(16, t.h / 2), t.y + t.h - Math.min(16, t.h / 2)) };
    } else if (t.x + t.w <= s.x) {
      const y = s.y + s.h / 2;
      a = { x: s.x, y };
      b = { x: t.x + t.w, y: clamp(y, t.y + Math.min(16, t.h / 2), t.y + t.h - Math.min(16, t.h / 2)) };
    } else {
      horizontal = false;
      const down = t.y >= s.y + s.h / 2;
      a = { x: s.x + s.w / 2, y: down ? s.y + s.h : s.y };
      b = { x: clamp(a.x, t.x + 8, t.x + t.w - 8), y: down ? t.y : t.y + t.h };
    }
    const reach = horizontal ? Math.max(24, Math.abs(b.x - a.x) / 2) : Math.max(24, Math.abs(b.y - a.y) / 2);
    const dir = horizontal ? Math.sign(b.x - a.x) || 1 : Math.sign(b.y - a.y) || 1;
    const c1 = horizontal ? { x: a.x + dir * reach, y: a.y - lift } : { x: a.x, y: a.y + dir * reach };
    const c2 = horizontal ? { x: b.x - dir * reach, y: b.y - lift } : { x: b.x, y: b.y - dir * reach };
    const at = (k) => (1 - k) ** 3 * a.x + 3 * (1 - k) ** 2 * k * c1.x + 3 * (1 - k) * k ** 2 * c2.x + k ** 3 * b.x;
    const atY = (k) => (1 - k) ** 3 * a.y + 3 * (1 - k) ** 2 * k * c1.y + 3 * (1 - k) * k ** 2 * c2.y + k ** 3 * b.y;
    const r = (v) => Math.round(v * 10) / 10;
    return {
      d: `M${r(a.x)},${r(a.y)} C${r(c1.x)},${r(c1.y)} ${r(c2.x)},${r(c2.y)} ${r(b.x)},${r(b.y)}`,
      mid: { x: at(0.5), y: atY(0.5) },
      end: b,
    };
  }

  /**
   * Whether the straight line from `a` to `b` crosses any of `boxes`
   * (`{x, y, w, h}`), besides those it starts and ends in.
   */
  function crosses(a, b, boxes) {
    const minX = Math.min(a.x, b.x);
    const maxX = Math.max(a.x, b.x);
    return boxes.some((r) => {
      const inside = (p) => p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h;
      if (inside(a) || inside(b) || r.x + r.w <= minX || r.x >= maxX) {
        return false;
      }
      // The line's height where it passes the box's middle.
      const mx = Math.max(minX, Math.min(maxX, r.x + r.w / 2));
      const k = maxX === minX ? 0 : (mx - a.x) / (b.x - a.x);
      const y = a.y + (b.y - a.y) * k;
      return y >= r.y && y <= r.y + r.h;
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
  exports.arrow = arrow;
  exports.crosses = crosses;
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

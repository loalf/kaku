// The preview webview: the PNG kaku rendered on a canvas that pans and
// zooms, and the controls around it (design/preview-redesign.kaku).
(function () {
  const vscode = acquireVsCodeApi();
  /** @type {{uri?: string, target?: string, theme?: string, zoom?: 'fit' | number, pan?: {x: number, y: number}, checker?: boolean, notes?: boolean, flows?: boolean}} */
  let state = vscode.getState() || {};
  const V = kakuViewport;
  const L = kakuLayers;
  /** 'fit' follows the stage's size; a number is a zoom the user chose. */
  let zoom = state.zoom ?? 'fit';
  /** CSS pixels per canvas unit, and where the drawing's corner is in the stage. */
  let view = { factor: typeof zoom === 'number' ? zoom : 1, x: state.pan?.x ?? 0, y: state.pan?.y ?? 0 };
  /** Image pixels per canvas unit. */
  let scale = 1;
  /** Room left around the drawing when it is fitted, in CSS pixels. */
  const FIT_MARGIN = 16;
  /** The largest the minimap's picture gets, in CSS pixels. */
  const MINI_W = 124;
  const MINI_H = 76;
  /** The smallest stage that has room for a minimap beside the zoom bar. */
  const MINI_STAGE_W = 360;
  const MINI_STAGE_H = 220;
  /** Canvas units the pointer may miss a layer by, in CSS pixels. */
  const SLOP_PX = 3;
  /** Size tags drawn at most, for a line that makes many layers. */
  const MAX_SIZE_TAGS = 24;
  const HINT = 'Space + drag to pan';
  /** The layer under the pointer, kept in place while zooming. */
  let hovered;
  /** Space is held: dragging pans instead of pointing at layers. */
  let spaceDown = false;
  /** The drag that is panning the canvas, or moving the minimap's box. */
  let drag;
  /** A drag just ended: the click that follows it isn't a click on a layer. */
  let justPanned = false;
  /** Where each layer is (`kaku --layers`), when kaku sent it. */
  let map;
  /** The editor's cursor line, whose layers are outlined. */
  let cursorLine;
  /**
   * Or, after a click on a layer from an imported file, where it is
   * written there (`ds.kaku:12`): every copy of it is outlined.
   */
  let cursorImported;
  /** The pin whose card is open, by its layer's id; `page` for the page's notes. */
  let openPin;
  /** Play: `{screen, overlays, history}` by board id while playing, else undefined. */
  let play;
  /** The layers that use the token pointed at in the Tokens drawer. */
  let tokenLayers = [];
  /** The page and board lists, and the drawing's themes. */
  let targets = [];
  let themes = [];
  let activeTheme;
  /** How long the last render took, and when the last good one came. */
  let renderMs;
  let renderedAt;
  let staleTimer;
  /**
   * What the host can do beyond rendering: show a line of the source, show
   * an exported file in the file manager, and build a .penpot file (not
   * from a .penpot file), and export at all (not on the website, where
   * nothing renders).
   */
  let caps = { goToLine: false, revealFile: false, penpot: false, detail: false, exports: true, editTokens: false };
  /** The menus open: the right-click menu, then its submenu. */
  let menus = [];
  let toastTimer;

  const ICONS = {
    board: '<rect x="2.5" y="2.5" width="11" height="11" rx="2"/><path d="M2.5 6.5h11"/>',
    chevron: '<path d="M4.5 6.5 8 10l3.5-3.5"/>',
    checker:
      '<rect x="2.5" y="2.5" width="11" height="11" rx="1.5"/><path d="M2.5 2.5h5.5v5.5H2.5zM8 8h5.5v5.5H8z" fill="currentColor" stroke="none"/>',
    code: '<path d="M5.5 4.5 2 8l3.5 3.5M10.5 4.5 14 8l-3.5 3.5"/>',
    minus: '<path d="M3.5 8h9"/>',
    plus: '<path d="M3.5 8h9M8 3.5v9"/>',
    check: '<path d="M3 8.5 6.5 12 13 4.5" stroke-width="1.5"/>',
    warn: '<path d="M8 2.5 14 13H2z"/><path d="M8 6.5v2.7"/><circle cx="8" cy="11.2" r=".8" fill="currentColor" stroke="none"/>',
    info: '<circle cx="8" cy="8" r="6"/><path d="M8 7.2v3.8"/><circle cx="8" cy="5" r=".8" fill="currentColor" stroke="none"/>',
    error:
      '<circle cx="8" cy="8" r="6"/><path d="M8 4.8v3.8"/><circle cx="8" cy="10.9" r=".8" fill="currentColor" stroke="none"/>',
    spinner: '<circle cx="8" cy="8" r="5.5" opacity=".25"/><path d="M8 2.5A5.5 5.5 0 0 1 13.5 8"/>',
    caret: '<path d="M6 4.5 10.5 8 6 11.5z" fill="currentColor" stroke="none"/>',
    note: '<path d="M2.5 3.5h11v7.5H7.2L4.5 13.5V11h-2z"/><path d="M5 6h6M5 8.5h4"/>',
    play: '<path d="M5 3.2v9.6L12.8 8z"/>',
    back: '<path d="M13 8H3.5M7.5 4 3.5 8l4 4"/>',
    restart: '<path d="M3 8a5 5 0 1 0 1.5-3.6"/><path d="M3 2.8v2.6h2.6"/>',
    tokens:
      '<rect x="2.5" y="2.5" width="5" height="11" rx="1.5"/><path d="M7.5 5.2 10 3.4a1.5 1.5 0 0 1 2.1.4l.5.7a1.5 1.5 0 0 1-.4 2.1L7.5 10M7.5 13.5h4.5a1.5 1.5 0 0 0 1.5-1.5v-1a1.5 1.5 0 0 0-1.5-1.5h-1"/><circle cx="5" cy="11" r=".8" fill="currentColor" stroke="none"/>',
    flow: '<rect x="1.5" y="3" width="4" height="4" rx="1"/><rect x="10.5" y="9" width="4" height="4" rx="1"/><path d="M5.5 5c3 0 2.5 6 5 6"/><path d="m9 9.6 1.6 1.4L9 12.4"/>',
  };

  /** An icon as SVG, drawn with the text colour. */
  function icon(name) {
    return `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[name]}</svg>`;
  }
  for (const el of document.querySelectorAll('[data-icon]')) {
    el.innerHTML = icon(el.dataset.icon);
  }

  const $ = (id) => document.getElementById(id);
  const body = document.body;
  const stage = $('stage');
  const frame = $('frame');
  const image = $('image');
  const hover = $('hover');
  const hoverTag = $('hover-tag');
  const marks = $('marks');
  const empty = $('empty');
  const status = $('status');
  const dims = $('dims');
  const pointer = $('pointer');
  const hint = $('hint');
  const zoomLevel = $('zoom-level');
  const targetSelect = $('target');
  const themeSelect = $('theme');
  const minimap = $('minimap');
  const miniCanvas = $('mini-canvas');
  const miniView = $('mini-view');

  function save(patch) {
    state = { ...state, ...patch };
    vscode.setState(state);
  }

  /**
   * Take the extension's target and theme. Its messages are JSON, which
   * drops a cleared (undefined) one, so a missing one means none.
   */
  function adopt(s) {
    save({ ...s, target: s.target ?? undefined, theme: s.theme ?? undefined });
  }

  // ---- The view ----------------------------------------------------------

  /** The drawing's size in canvas units: the map's, which is exact, or the image's. */
  function size() {
    if (map && map.width > 0 && map.height > 0) {
      return { w: map.width, h: map.height };
    }
    return { w: image.naturalWidth / scale, h: image.naturalHeight / scale };
  }

  /**
   * How far what Notes and Flows draw around the drawing (the screens'
   * headers, arcs, tags) reaches past it, in pixels: a fitted view leaves
   * room for it.
   */
  let overhang = { top: 0, right: 0, bottom: 0, left: 0 };
  let refitting = false;

  /** Lay the drawing out for the zoom: refit it when the zoom is 'fit'. */
  function layout() {
    if (!image.naturalWidth) {
      return;
    }
    const { w, h } = size();
    if (zoom === 'fit') {
      // Fitted, the drawing stays clear of the Tokens drawer.
      view = V.fit(w, h, stage.clientWidth - drawerWidth(), stage.clientHeight, FIT_MARGIN, overhang);
    } else {
      view = { ...view, factor: zoom };
    }
    apply();
  }

  /** The width the Tokens drawer covers on the right of the stage: none when it covers it all. */
  function drawerWidth() {
    const d = $('tokens-drawer');
    return d && !d.hidden && d.offsetWidth < stage.clientWidth ? d.offsetWidth : 0;
  }

  /** The zoom the frame's contents were last laid out for. */
  let laidOut;

  /**
   * Show the drawing as `view` says, kept partly on screen. Panning only
   * moves the frame; what is in it is laid out again when the zoom changes.
   */
  function apply() {
    const { w, h } = size();
    view = V.clampPan(view, w, h, stage.clientWidth, stage.clientHeight);
    frame.style.transform = `translate(${Math.round(view.x)}px, ${Math.round(view.y)}px)`;
    $('zoom-fit').classList.toggle('active', zoom === 'fit');
    $('zoom-1').classList.toggle('active', zoom === 1);
    const scaled = laidOut !== view.factor;
    if (scaled) {
      laidOut = view.factor;
      image.style.width = `${Math.max(1, w * view.factor)}px`;
      image.style.height = `${Math.max(1, h * view.factor)}px`;
      if (vectorEl) {
        vectorEl.style.width = image.style.width;
        vectorEl.style.height = image.style.height;
      }
      zoomLevel.textContent = `${Math.round(view.factor * 100)}%`;
      drawMarks();
    }
    if (hovered) {
      showHover(hovered);
    }
    if (openPin) {
      placeNoteCard();
    }
    drawMinimap();
    if (scaled) {
      placePatches();
    } else {
      // The frame moved: whether patches cover the stage may have changed.
      const area = visibleArea();
      image.style.visibility = area && patches.length && covered(patches, area) ? 'hidden' : '';
    }
    schedulePatch();
  }

  /** Where the view is, for a reload; at most every so often, as it moves. */
  let saveTimer;
  function saveView() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => save({ zoom, pan: { x: view.x, y: view.y } }), 200);
  }

  /** Zoom to `z`, keeping stage point (px, py), the centre by default, still. */
  function zoomTo(z, px = stage.clientWidth / 2, py = stage.clientHeight / 2) {
    if (!image.naturalWidth) {
      return;
    }
    view = V.zoomAt(view, z, px, py);
    zoom = view.factor;
    apply();
    saveView();
  }

  function fitToStage() {
    zoom = 'fit';
    layout();
    saveView();
  }

  /** Move the canvas to `next`. A fitted view stops following the stage. */
  function moveTo(next) {
    if (!image.naturalWidth) {
      return;
    }
    zoom = view.factor;
    view = next;
    apply();
    saveView();
  }

  function panBy(dx, dy) {
    moveTo({ ...view, x: view.x + dx, y: view.y + dy });
  }

  // ---- A closer look -------------------------------------------------------
  // A big drawing is shrunk to fit the maximum image size, and zoomed in it
  // would be blurry. The host renders the part on the stage, and some room
  // around it, at the zoom's own resolution: a patch laid over the picture.
  // Patches are opaque and stay while the view moves, so what was sharp
  // stays sharp; a newer one lies over older ones, and drops those it hides
  // entirely. The picture beneath is hidden once patches cover the stage.
  // A new render of the drawing drops them all.

  /** Room around the stage in a patch, as a share of the stage, on each side. */
  const PATCH_ROOM = 0.25;
  /** Most pixels in a patch, and on its longest side (the host's maximum size). */
  const PATCH_PIXELS = 12e6;
  const PATCH_SIDE = 4000;
  /** Most pixels kept in all patches together; the oldest go first. */
  const KEPT_PIXELS = 40e6;
  /** How long the view must rest before a patch is asked for. */
  const PATCH_WAIT_MS = 120;
  /** The patches shown, oldest (lowest) first: area in canvas units, the density asked for, the image. */
  let patches = [];
  /** The request in flight (`id`), and the render it must belong to (`gen`). */
  let patchAsk = { id: 0, gen: 0 };
  let patchTimer;
  /** How long a new picture is held for its closer look, at most (see `hold`). */
  const HOLD_MS = 2000;
  /** The picture held: its message, the look asked for (`id`), its density, and the timer that gives up on it. */
  let held;
  let heldIds = 0;

  /** Whether the picture is an SVG, which the webview draws sharp at any zoom. */
  let vector = false;
  /** The SVG picture, drawn in the page over the (then invisible) image. */
  let vectorEl;

  /** An SVG sent as base64, as an element of this page; none if it doesn't parse. */
  function parseSvg(data) {
    const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
    const doc = new DOMParser().parseFromString(new TextDecoder().decode(bytes), 'image/svg+xml');
    const svg = doc.documentElement;
    if (svg.nodeName !== 'svg' || doc.querySelector('parsererror')) {
      return undefined;
    }
    // Sized by the page: its own size becomes the area it shows.
    if (!svg.hasAttribute('viewBox')) {
      svg.setAttribute('viewBox', `0 0 ${svg.getAttribute('width')} ${svg.getAttribute('height')}`);
    }
    svg.removeAttribute('width');
    svg.removeAttribute('height');
    // One group with all of it, for play's screens to show parts of.
    const all = doc.createElementNS(svg.namespaceURI, 'g');
    all.id = 'preview-drawing';
    while (svg.firstChild) {
      all.append(svg.firstChild);
    }
    svg.append(all);
    svg.setAttribute('class', 'vector');
    svg.setAttribute('aria-hidden', 'true');
    return document.importNode(svg, true);
  }

  /** Show `svg` over the image, in place of the last one; none puts the image back. */
  function setVector(svg) {
    vectorEl?.remove();
    vectorEl = svg;
    frame.classList.toggle('vector', !!svg);
    if (svg) {
      svg.style.width = image.style.width;
      svg.style.height = image.style.height;
      frame.insertBefore(svg, marks);
    }
  }

  /** Device pixels the picture has per canvas unit: as many as wanted for an SVG. */
  function pictureDensity() {
    return vector ? Infinity : image.naturalWidth / size().w;
  }

  /** Device pixels per canvas unit that the zoom shows. */
  function neededDensity() {
    return view.factor * (window.devicePixelRatio || 1);
  }

  /** The part of the drawing on the stage, in canvas units. */
  function visibleArea() {
    if (!map) {
      return undefined;
    }
    const { w, h } = size();
    const f = view.factor;
    const x0 = Math.max(0, -view.x / f);
    const y0 = Math.max(0, -view.y / f);
    const x1 = Math.min(w, (stage.clientWidth - view.x) / f);
    const y1 = Math.min(h, (stage.clientHeight - view.y) / f);
    return x1 > x0 && y1 > y0 ? { x: map.x + x0, y: map.y + y0, w: x1 - x0, h: y1 - y0 } : undefined;
  }

  /** The area two rectangles share, or 0. */
  function overlap(a, b) {
    const w = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x);
    const h = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y);
    return w > 0 && h > 0 ? w * h : 0;
  }

  /** Whether the rectangles in `list` together cover all of `area`. */
  function covered(list, area) {
    const parts = list.filter((p) => overlap(p, area) > 0);
    if (parts.length === 0) {
      return false;
    }
    // Cut the area along every edge of the parts: each cell is in a part, or not.
    const cuts = (lo, hi, edges) => [...new Set([lo, hi, ...edges.filter((v) => v > lo && v < hi)])].sort((a, b) => a - b);
    const xs = cuts(area.x, area.x + area.w, parts.flatMap((p) => [p.x, p.x + p.w]));
    const ys = cuts(area.y, area.y + area.h, parts.flatMap((p) => [p.y, p.y + p.h]));
    const e = 1e-6;
    for (let i = 0; i + 1 < xs.length; i++) {
      for (let j = 0; j + 1 < ys.length; j++) {
        const cx = (xs[i] + xs[i + 1]) / 2;
        const cy = (ys[j] + ys[j + 1]) / 2;
        const inside = parts.some((p) => cx >= p.x - e && cx <= p.x + p.w + e && cy >= p.y - e && cy <= p.y + p.h + e);
        if (!inside) {
          return false;
        }
      }
    }
    return true;
  }

  function contains(a, b) {
    const e = 1e-6;
    return a.x <= b.x + e && a.y <= b.y + e && a.x + a.w >= b.x + b.w - e && a.y + a.h >= b.y + b.h - e;
  }

  /** Put each patch where it belongs; hide the picture when they cover the stage. */
  function placePatches() {
    const k = view.factor;
    for (const p of patches) {
      place(p.el, { x: (p.x - map.x) * k, y: (p.y - map.y) * k, w: p.w * k, h: p.h * k });
    }
    const area = visibleArea();
    image.style.visibility = area && patches.length && covered(patches, area) ? 'hidden' : '';
  }

  function dropPatches() {
    for (const p of patches) {
      p.el.remove();
    }
    patches = [];
    image.style.visibility = '';
    clearTimeout(patchTimer);
    patchAsk = { id: patchAsk.id, gen: patchAsk.gen + 1 };
  }

  /**
   * Ask for a patch when the zoom outgrows the picture and the patches
   * don't already cover the stage sharply enough: once the view rests, or
   * at once.
   */
  function schedulePatch(now = false) {
    clearTimeout(patchTimer);
    // A held picture's look is on its way, and asking for another would cancel it.
    if (!caps.detail || !map || !image.naturalWidth || play || held) {
      return;
    }
    const area = visibleArea();
    const need = neededDensity();
    if (!area || pictureDensity() >= need * 0.98) {
      if (patches.length) {
        dropPatches();
      }
      return;
    }
    const sharp = patches.filter((p) => p.wanted >= need * 0.9);
    if (covered(sharp, area)) {
      return;
    }
    patchTimer = setTimeout(askPatch, now ? 0 : PATCH_WAIT_MS);
  }

  function askPatch() {
    const look = lookFor();
    if (look) {
      patchAsk = { id: patchAsk.id + 1, gen: patchAsk.gen, wanted: look.wanted };
      postLook(look, patchAsk.id, patchAsk.gen);
    }
  }

  function postLook(look, id, gen) {
    const r = look.area;
    vscode.postMessage({ type: 'detail', id, gen, x: r.x, y: r.y, w: r.w, h: r.h, scale: look.scale });
  }

  /**
   * The closer look the view wants: the area on the stage and room around
   * it, the density it is wanted at, and the scale it can have. None when
   * the picture is sharp enough.
   */
  function lookFor() {
    const area = visibleArea();
    if (!area) {
      return undefined;
    }
    const { w, h } = size();
    const wanted = neededDensity();
    // As much room as the budget allows at the density wanted, down to none.
    const fit = (room) => {
      const x0 = Math.max(map.x, area.x - area.w * room);
      const y0 = Math.max(map.y, area.y - area.h * room);
      const x1 = Math.min(map.x + w, area.x + area.w * (1 + room));
      const y1 = Math.min(map.y + h, area.y + area.h * (1 + room));
      return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
    };
    const fits = (r) => r.w * r.h * wanted * wanted <= PATCH_PIXELS && Math.max(r.w, r.h) * wanted <= PATCH_SIDE;
    let r = fit(PATCH_ROOM);
    for (let room = PATCH_ROOM; room > 0 && !fits(r); room -= PATCH_ROOM / 5) {
      r = fit(Math.max(0, room - PATCH_ROOM / 5));
    }
    const scale = Math.min(wanted, Math.sqrt(PATCH_PIXELS / (r.w * r.h)), PATCH_SIDE / Math.max(r.w, r.h));
    if (scale <= pictureDensity() * 1.05) {
      return undefined;
    }
    return { area: r, wanted, scale };
  }

  /** A patch from the host: lay it over the picture if it is still the one asked for. */
  function takePatch(m) {
    if (m.id !== patchAsk.id || m.gen !== patchAsk.gen || !m.area) {
      return;
    }
    const wanted = patchAsk.wanted;
    const gen = patchAsk.gen;
    const el = document.createElement('img');
    el.className = 'patch';
    el.alt = '';
    el.onload = () => {
      if (gen !== patchAsk.gen) {
        return;
      }
      const p = { x: m.area.x, y: m.area.y, w: m.area.width, h: m.area.height, wanted, el };
      // It lies over the others and hides those inside it; the oldest go
      // when there are too many pixels.
      const kept = patches.filter((q) => !contains(p, q));
      for (const q of patches) {
        if (!kept.includes(q)) {
          q.el.remove();
        }
      }
      kept.push(p);
      let pixels = kept.reduce((sum, q) => sum + q.el.naturalWidth * q.el.naturalHeight, 0);
      while (kept.length > 1 && pixels > KEPT_PIXELS) {
        const old = kept.shift();
        pixels -= old.el.naturalWidth * old.el.naturalHeight;
        old.el.remove();
      }
      patches = kept;
      frame.insertBefore(el, marks);
      placePatches();
      schedulePatch();
    };
    el.src = `data:image/png;base64,${m.data}`;
  }

  // ---- A new picture over closer looks --------------------------------------
  // Zoomed in further than a new picture is sharp (as when a token is tried),
  // showing it at once would blur the stage until its closer look came, and
  // then sharpen it, a little apart: the drawing would seem to shake. The
  // picture is held instead, its closer look asked for, and the two shown
  // together. Only when the drawing keeps its size, so that the look the
  // view asks for now fits the new picture; and for a while at most.

  /** Whether to hold picture message `m` until its closer look comes. */
  function holds(m) {
    const next = m.layers;
    if (m.format === 'svg' || !caps.detail || play || !map || !next || !patches.length) {
      return false;
    }
    if (next.x !== map.x || next.y !== map.y || next.width !== map.width || next.height !== map.height) {
      return false;
    }
    return (next.scale || m.scale || 1) < neededDensity() * 0.98;
  }

  /** Hold `m` and ask for its closer look; false when the view wants none. */
  function hold(m) {
    const look = lookFor();
    if (!look) {
      return false;
    }
    clearTimeout(patchTimer);
    const h = { id: ++heldIds, m, wanted: look.wanted };
    h.timer = setTimeout(() => {
      if (held === h) {
        release();
      }
    }, HOLD_MS);
    held = h;
    postLook(look, h.id, -2);
    return true;
  }

  /** The held picture's closer look: once decoded, show the two together. */
  function takeHeld(d) {
    const h = held;
    if (!h || d.id !== h.id || !d.area) {
      return;
    }
    const el = document.createElement('img');
    el.className = 'patch';
    el.alt = '';
    el.onload = () => {
      if (held === h) {
        release({ x: d.area.x, y: d.area.y, w: d.area.width, h: d.area.height, wanted: h.wanted, el });
      }
    };
    el.src = `data:image/png;base64,${d.data}`;
  }

  /** Show the held picture, with `patch` over it when its look came. */
  function release(patch) {
    const h = held;
    held = undefined;
    clearTimeout(h.timer);
    showImage(h.m, patch);
  }

  /** Show picture message `m`; a held one's `patch` replaces the patches as it appears. */
  function showImage(m, patch) {
    const vectorNext = m.format === 'svg';
    const svg = vectorNext ? parseSvg(m.data) : undefined;
    // The map knows the scale the image really has (a large drawing is
    // shrunk to the maximum size); the setting is the fallback.
    map = m.layers;
    scale = (map && map.scale) || m.scale || 1;
    renderMs = m.ms;
    showHover(undefined);
    if (!patch) {
      dropPatches();
    }
    sharp = new Map();
    playAsk = { id: playAsk.id + 1 };
    image.onload = () => {
      setVector(svg);
      if (patch) {
        // Until now the old patches covered the stage: the new picture is
        // never seen without its own.
        dropPatches();
        patches = [patch];
        frame.insertBefore(patch.el, marks);
      }
      frame.hidden = false;
      empty.hidden = true;
      $('zoombar').hidden = false;
      renderedAt = Date.now();
      paintMinimap();
      // The drawing may have another size: lay everything out again.
      laidOut = undefined;
      layout();
      schedulePatch(true);
      drawDims();
      drawer.mapChanged();
      setStatus('check', `Rendered in ${renderMs} ms`);
      if (play) {
        drawPlay();
      }
    };
    vector = vectorNext;
    image.src = `data:image/${vector ? 'svg+xml' : 'png'};base64,${m.data}`;
  }

  // ---- Layers --------------------------------------------------------------

  /** CSS pixels per canvas unit, as the image is shown now. */
  function cssPerUnit() {
    return (image.clientWidth / image.naturalWidth) * scale;
  }

  /** Layer `l`'s box in the frame's CSS pixels. */
  function boxOf(l) {
    const k = cssPerUnit();
    return {
      x: (l.x - map.x) * k,
      y: (l.y - map.y) * k,
      w: Math.max(l.width * k, 1),
      h: Math.max(l.height * k, 1),
    };
  }

  function place(el, b) {
    el.style.left = `${b.x}px`;
    el.style.top = `${b.y}px`;
    el.style.width = `${b.w}px`;
    el.style.height = `${b.h}px`;
  }

  /** Outline the layers of the editor's cursor line, with their sizes. */
  function drawMarks() {
    drawNotes();
    marks.replaceChildren();
    if (!map || !image.naturalWidth) {
      return;
    }
    // The layers that use the token pointed at in the Tokens drawer.
    for (const l of tokenLayers) {
      const outline = document.createElement('div');
      outline.className = 'outline token-use';
      place(outline, boxOf(l));
      marks.append(outline);
    }
    if (cursorLine === undefined && cursorImported === undefined) {
      return;
    }
    const layers = cursorImported ? L.layersFrom(map, cursorImported) : L.layersOnLine(map, cursorLine);
    layers.forEach((l, i) => {
      const b = boxOf(l);
      const outline = document.createElement('div');
      outline.className = 'outline selected';
      place(outline, b);
      marks.append(outline);
      if (i < MAX_SIZE_TAGS) {
        const tag = document.createElement('div');
        tag.className = 'tag size-tag';
        tag.textContent = `${round(l.width)} × ${round(l.height)}`;
        tag.style.left = `${b.x + b.w / 2}px`;
        tag.style.top = `${b.y + b.h + 4}px`;
        marks.append(tag);
      }
    });
  }

  /** Outline layer `l` and the others from where it is written. */
  function pick(l) {
    cursorImported = l.imported;
    cursorLine = l.imported ? undefined : (l.line ?? undefined);
  }

  /** Canvas sizes as people type them: whole numbers, or one decimal. */
  function round(n) {
    return Math.round(n * 10) / 10;
  }

  /** The canvas point under a mouse event, when kaku sent a layer map. */
  function canvasPoint(e) {
    if (!map || !image.naturalWidth) {
      return undefined;
    }
    const r = image.getBoundingClientRect();
    const k = cssPerUnit();
    return { x: map.x + (e.clientX - r.left) / k, y: map.y + (e.clientY - r.top) / k, k };
  }

  /** The layer under a mouse event, if any. */
  function layerUnder(e) {
    const p = canvasPoint(e);
    return p && L.layerAt(map, p.x, p.y, SLOP_PX / p.k);
  }

  /** Outline the layer under the pointer and tag it with its path and line. */
  function showHover(l) {
    hovered = l;
    if (!l) {
      hover.hidden = true;
      hoverTag.hidden = true;
      frame.classList.remove('pointing');
      hint.textContent = HINT;
      return;
    }
    const b = boxOf(l);
    place(hover, b);
    hover.hidden = false;
    $('tag-path').textContent = L.shortPath(l.path);
    hoverTag.hidden = false;
    hoverTag.style.left = `${b.x}px`;
    // Above the layer, or inside its top when that is off the stage.
    const above = view.y + b.y - 22;
    hoverTag.style.top = `${above >= 0 ? b.y - 22 : b.y + 2}px`;
    hoverTag.title = l.path;
    frame.classList.add('pointing');
    hint.textContent = 'Click: select · right-click: actions';
  }

  // ---- Notes and flows ----------------------------------------------------

  const notesLayer = $('notes-layer');
  const SVG = 'http://www.w3.org/2000/svg';

  /** Whether the drawing has notes, and lines that lead to boards. */
  function noteKinds() {
    const layers = (map && map.layers) || [];
    const notes = (map && map.pageNotes && map.pageNotes.length > 0) || layers.some((l) => l.notes);
    const flows = layers.some((l) => l.start || (l.notes || []).some((n) => n.targetId));
    const play = layers.some((l) => l.screenId && (l.notes || []).some((n) => n.kind === 'on' && n.action));
    return { notes, flows, play };
  }

  /** The Notes and Flows buttons: shown when the drawing has some. */
  function drawNoteButtons() {
    const has = noteKinds();
    $('notes').hidden = !has.notes;
    $('flows').hidden = !has.flows;
    $('play').hidden = !has.play && !play;
    $('notes-divider').hidden = !has.notes && !has.flows && $('play').hidden;
    $('notes').setAttribute('aria-pressed', String(!!state.notes));
    $('flows').setAttribute('aria-pressed', String(!!state.flows));
    $('play').setAttribute('aria-pressed', String(!!play));
  }

  /** How close two pins' corners can be before they sit on one another; two dots'. */
  const PIN_ROOM = 20;
  const DOT_ROOM = 9;

  /** A small label on the canvas, at frame point (x, y). */
  function noteTag(cls, text, x, y, title) {
    const tag = document.createElement('div');
    tag.className = `tag ${cls}`;
    tag.textContent = text;
    tag.style.left = `${x}px`;
    tag.style.top = `${y}px`;
    if (title) {
      tag.title = title;
    }
    notesLayer.append(tag);
    return tag;
  }

  /**
   * With Notes or Flows on: a header above each screen (its name, the flow
   * that starts there, the pin of its own lines), pins on the layers with
   * lines of their own, and arcs between the screens.
   */
  function drawNotes() {
    notesLayer.replaceChildren();
    drawNoteButtons();
    if (!map || !image.naturalWidth) {
      closeNoteCard();
      return;
    }
    // The headers first: the arcs' labels keep clear of them.
    const flowArcs = state.flows ? L.arcs(map) : [];
    if (state.notes || state.flows) {
      drawHeaders(flowArcs);
    }
    if (state.flows) {
      drawFlows(flowArcs);
    }
    if (state.notes) {
      if (map.pageNotes && map.pageNotes.length) {
        // Left of the drawing's corner, clear of every screen.
        notesLayer.append(pinButton('page', map.pageNotes, 'The page', { x: -26, y: 18 }));
      }
      // A pin by the top right corner of each layer with lines of its own.
      const spots = [];
      for (const l of L.pinned(map)) {
        // A layer whose own lines all lead to a board, and say no more,
        // needs no pin while the arcs show where they lead.
        const own = l.notes.filter((n) => !n.inherited);
        if (isScreen(l) || (state.flows && own.every((n) => n.targetId && n.kind === 'on' && !n.text))) {
          continue;
        }
        const b = boxOf(l);
        spots.push({ l, x: b.x + b.w - 6, y: b.y + 6, corner: `${Math.round(l.x + l.width)},${Math.round(l.y)}` });
      }
      // Pins on the same corner (a board and a scrim as big as it) sit on
      // one another at any zoom: they move along to the left. A pin that
      // would sit on another layer's is a dot where its layer is (moved
      // aside, it would seem to be another layer's), till zooming in
      // gives it room; dots close together move aside a little.
      const near = (a, b, d) => Math.abs(a.x - b.x) < d && Math.abs(a.y - b.y) < d;
      const seen = new Map();
      for (const s of spots) {
        const n = seen.get(s.corner) || 0;
        seen.set(s.corner, n + 1);
        s.whole = { x: s.x - n * (PIN_ROOM + 2), y: s.y };
      }
      const crowded = new Set(
        spots.filter((s) => spots.some((o) => o.corner !== s.corner && near(o.whole, s.whole, PIN_ROOM))).map((s) => s.corner),
      );
      const dots = [];
      for (const s of spots) {
        const dot = crowded.has(s.corner);
        const at = dot ? { x: s.x, y: s.y } : s.whole;
        while (dot && dots.some((p) => near(p, at, DOT_ROOM))) {
          at.x -= DOT_ROOM + 1;
        }
        if (dot) {
          dots.push(at);
        }
        notesLayer.append(pinButton(s.l.id, s.l.notes, s.l.path, at, dot));
      }
    }
    // The pins were drawn again: the open one opens again.
    if (openPin && spotOf(openPin)) {
      openNoteCard(openPin);
    } else {
      closeNoteCard();
    }
    refit();
  }

  /**
   * Measure how far the notes layer reaches past the drawing, and fit a
   * fitted view again when that changed: the flow chips over the top row,
   * arcs below the bottom one and tags beside a board stay in sight.
   */
  function refit() {
    const { w, h } = size();
    const fw = w * view.factor;
    const fh = h * view.factor;
    const o = { top: 0, right: 0, bottom: 0, left: 0 };
    const reach = (x0, y0, x1, y1) => {
      o.left = Math.max(o.left, Math.ceil(-x0));
      o.top = Math.max(o.top, Math.ceil(-y0));
      o.right = Math.max(o.right, Math.ceil(x1 - fw));
      o.bottom = Math.max(o.bottom, Math.ceil(y1 - fh));
    };
    for (const el of notesLayer.children) {
      if (el instanceof SVGSVGElement) {
        const b = el.getBBox();
        if (b.width || b.height) {
          reach(b.x, b.y, b.x + b.width, b.y + b.height);
        }
      } else if (el instanceof HTMLElement) {
        reach(el.offsetLeft, el.offsetTop, el.offsetLeft + el.offsetWidth, el.offsetTop + el.offsetHeight);
      }
    }
    const moved = Object.keys(o).some((k) => Math.abs(o[k] - overhang[k]) > 1);
    overhang = o;
    if (moved && zoom === 'fit' && !refitting) {
      refitting = true;
      layout();
      refitting = false;
    }
  }

  function isScreen(l) {
    return l.kind === 'board' && !l.path.includes('/');
  }

  /**
   * Above each screen: its name, the flow that starts there, the pin of
   * its own lines and, with Flows on, a tag for the links a component
   * gives many screens to it (`from 9 screens`), drawn as arcs only while
   * the tag or a screen they touch is pointed at.
   */
  function drawHeaders(flowArcs) {
    const own = new Set(L.pinned(map).map((l) => l.id));
    const into = new Map();
    for (const a of flowArcs) {
      if (a.shared) {
        if (!into.has(a.to.id)) {
          into.set(a.to.id, new Set());
        }
        into.get(a.to.id).add(a.from);
      }
    }
    for (const s of L.screensOf(map)) {
      const b = boxOf(s);
      const head = document.createElement('div');
      head.className = 'screen-head';
      head.style.left = `${b.x}px`;
      head.style.top = `${b.y - 22}px`;
      head.style.width = `${b.w}px`;
      const name = document.createElement('span');
      name.className = 'screen-name';
      name.textContent = L.layerName(s.path);
      name.title = s.path;
      head.append(name);
      const from = into.get(s.id);
      if (from) {
        const tag = document.createElement('span');
        tag.className = 'screen-from';
        tag.dataset.screen = s.id;
        tag.innerHTML = '<svg viewBox="0 0 12 8" aria-hidden="true"><path d="M7,1 L2,4 L7,7 M2,4 H11"/></svg>';
        const words = document.createElement('span');
        // Over a narrow screen, the count alone, so that its name shows too.
        words.textContent = b.w >= 190 ? `from ${from.size} screens` : String(from.size);
        tag.append(words);
        const names = [...from].map((l) => L.layerName(l.path));
        tag.title = `Linked to from ${names.join(', ')}, by a component they share. Point here to see the links.`;
        head.append(tag);
      }
      notesLayer.append(head);
      // The pin at the header's right end, on its own so that it grows
      // from there, over the gap after the screen.
      if (state.notes && own.has(s.id)) {
        head.classList.add('has-pin');
        notesLayer.append(pinButton(s.id, s.notes, s.path, { x: b.x + b.w - 18, y: b.y - 4 }));
      }
      if (s.start) {
        const chip = document.createElement('div');
        chip.className = 'flow-start';
        chip.style.left = `${b.x}px`;
        chip.style.top = `${b.y - 46}px`;
        chip.style.maxWidth = `${Math.max(b.w, 60)}px`;
        chip.innerHTML = '<svg viewBox="0 0 8 8" aria-hidden="true"><path d="M1.5,1 L7,4 L1.5,7 z"/></svg>';
        const label = document.createElement('span');
        label.textContent = s.start;
        chip.append(label);
        chip.title = `Play the flow "${s.start}" from here`;
        chip.addEventListener('click', (e) => {
          e.stopPropagation();
          startPlay(s);
        });
        notesLayer.append(chip);
      }
    }
  }

  const PIN_ICON =
    '<svg class="pin-icon" viewBox="0 0 18 18" aria-hidden="true"><path d="M5 6.2h8M5 9.2h8M5 12.2h5"/></svg>';
  const CLOSE_ICON = '<svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5.5 5.5l7 7M12.5 5.5l-7 7"/></svg>';

  /**
   * A pin for `id`'s lines: a comment marker whose pointed corner is at
   * frame point `at`. Pointed at, it grows into one row with the first
   * line's words; clicked, into a card with every line (openNoteCard). Both
   * grow from the pin, whose icon stays where it is: to the right, or to
   * the left where the stage has no room. With `dot`, a dot centred on
   * `at`, which grows into the pin over it when pointed at.
   */
  function pinButton(id, notes, title, at, dot) {
    const spot = document.createElement('div');
    spot.className = dot ? 'pin-spot dot' : 'pin-spot';
    spot.dataset.pin = id;
    spot.style.left = `${at.x - (dot ? 5 : 0)}px`;
    spot.style.top = `${at.y - (dot ? 5 : 18)}px`;
    const pin = document.createElement('button');
    pin.className = 'note-pin';
    pin.innerHTML = PIN_ICON;
    const first = (notes || []).find((n) => !n.inherited) || (notes || [])[0];
    const words = document.createElement('span');
    words.className = 'pin-words';
    words.textContent = first ? summary(first) : '';
    pin.append(words);
    pin.setAttribute('aria-label', `${title}: ${words.textContent}`);
    pin.setAttribute('aria-expanded', 'false');
    const peek = () => {
      if (openPin !== id) {
        growAway(spot, pin.offsetWidth);
      }
    };
    pin.addEventListener('mouseenter', peek);
    pin.addEventListener('focus', peek);
    pin.addEventListener('click', (e) => {
      e.stopPropagation();
      if (openPin === id) {
        closeNoteCard();
      } else {
        openNoteCard(id);
      }
    });
    spot.append(pin);
    return spot;
  }

  function spotOf(id) {
    return notesLayer.querySelector(`.pin-spot[data-pin="${CSS.escape(id)}"]`);
  }

  /** Grow `spot`'s pin to the left when `width` from it would leave the stage. */
  function growAway(spot, width) {
    const st = stage.getBoundingClientRect();
    const r = spot.getBoundingClientRect();
    const left = r.left + width > st.right - 8 && r.right - width >= st.left + 8;
    spot.classList.toggle('flip', left);
  }

  /** The most of a label an arc shows: its title has the whole line. */
  const LABEL_CHARS = 24;

  /** The screen whose arcs are brought forward: the one under the pointer. */
  let flowFocus;

  /**
   * One arc for each way from a screen to a board: onward above the row,
   * back below it, to another row along the gaps and the margin. The
   * screen under the pointer brings its arcs forward, with the layers they
   * start from outlined, and the rest step back. The links a component
   * gives many screens (`shared`) are drawn only then: their board's
   * header has a tag for them instead.
   */
  function drawFlows(all) {
    const { w, h } = size();
    const k = view.factor;
    const svg = document.createElementNS(SVG, 'svg');
    svg.setAttribute('class', 'flows');
    svg.setAttribute('width', String(Math.ceil(w * k)));
    svg.setAttribute('height', String(Math.ceil(h * k)));
    const defs = document.createElementNS(SVG, 'defs');
    // A solid head, its tip on the board's edge, the same size at any zoom
    // and line width.
    defs.innerHTML =
      '<marker id="flow-head" viewBox="0 0 10 8" refX="9.5" refY="4" markerUnits="userSpaceOnUse" markerWidth="9" markerHeight="7.2" orient="auto"><path d="M0,0 L10,4 L0,8 z"/></marker>';
    svg.append(defs);
    // Under the headers, chips and pins.
    notesLayer.prepend(svg);
    const boxes = new Map(L.screensOf(map).map((s) => [s.id, boxOf(s)]));
    const reached = all.filter((a) => a.to && a.to.id !== a.from.id && boxes.has(a.to.id) && boxes.has(a.from.id));
    // The shared links are routed on their own, so that the lanes and
    // ports of the others don't make room for arcs mostly hidden.
    const drawn = [...reached.filter((a) => !a.shared), ...reached.filter((a) => a.shared)];
    const route = (list, lane) =>
      L.routeArcs(
        list.map((a) => ({ from: a.from.id, to: a.to.id })),
        boxes,
        lane,
      );
    // The shared ones in a bundle for each board they lead to, shown one
    // board's at a time by its tag.
    const routes = route(drawn.filter((a) => !a.shared));
    const bundles = new Map();
    drawn.forEach((a, i) => {
      if (a.shared) {
        bundles.set(a.to.id, [...(bundles.get(a.to.id) || []), i]);
      }
    });
    for (const ids of bundles.values()) {
      route(ids.map((i) => drawn[i]), 3).forEach((r, k) => (routes[ids[k]] = r));
    }
    // What labels keep clear of: the screens' names, tags, chips and pins,
    // and the labels placed already.
    const labels = [];
    for (const el of notesLayer.querySelectorAll('.screen-name, .screen-from, .flow-start, .pin-spot')) {
      const head = el.parentElement && el.parentElement.classList.contains('screen-head') ? el.parentElement : undefined;
      const x = el.offsetLeft + (head ? head.offsetLeft : 0);
      const y = el.offsetTop + (head ? head.offsetTop : 0);
      labels.push({ x: x - 2, y: y - 2, w: el.offsetWidth + 4, h: el.offsetHeight + 4 });
    }
    // Labels over every arc (in the page, so their text can be measured).
    const labelLayer = document.createElementNS(SVG, 'g');
    labelLayer.setAttribute('class', 'flow-labels');
    svg.append(labelLayer);
    drawn.forEach((arc, i) => {
      const route = routes[i];
      const g = document.createElementNS(SVG, 'g');
      g.setAttribute('class', `flow-arc ${arc.kind}${arc.shared ? ' shared' : ''}`);
      g.dataset.from = arc.from.id;
      g.dataset.to = arc.to.id;
      // The layers it starts from, outlined when their screen is pointed at.
      for (const l of arc.layers) {
        if (l.id === arc.from.id) {
          continue;
        }
        const b = boxOf(l);
        const lead = document.createElementNS(SVG, 'rect');
        lead.setAttribute('class', 'flow-lead');
        lead.setAttribute('x', String(b.x - 2));
        lead.setAttribute('y', String(b.y - 2));
        lead.setAttribute('width', String(b.w + 4));
        lead.setAttribute('height', String(b.h + 4));
        lead.setAttribute('rx', '4');
        g.append(lead);
      }
      const path = document.createElementNS(SVG, 'path');
      path.setAttribute('d', route.d);
      path.setAttribute('class', 'flow-line');
      path.setAttribute('marker-end', 'url(#flow-head)');
      g.append(path);
      const port = document.createElementNS(SVG, 'circle');
      port.setAttribute('class', 'flow-port');
      port.setAttribute('cx', String(route.start.x));
      port.setAttribute('cy', String(route.start.y));
      port.setAttribute('r', '2.5');
      g.append(port);
      const tip = document.createElementNS(SVG, 'title');
      tip.textContent = arc.notes.map((n) => n.source).join('\n');
      g.append(tip);
      svg.insertBefore(g, labelLayer);
      if (arc.label) {
        const label = document.createElementNS(SVG, 'g');
        label.setAttribute('class', `flow-label${arc.shared ? ' shared' : ''}`);
        label.dataset.from = arc.from.id;
        label.dataset.to = arc.to.id;
        const whole = document.createElementNS(SVG, 'title');
        whole.textContent = arc.notes.map((n) => n.source).join('\n');
        label.append(whole);
        const text = document.createElementNS(SVG, 'text');
        text.textContent = arc.label.length > LABEL_CHARS ? `${arc.label.slice(0, LABEL_CHARS - 1).trimEnd()}…` : arc.label;
        const pill = document.createElementNS(SVG, 'rect');
        label.append(pill, text);
        labelLayer.append(label);
        const tw = text.getComputedTextLength();
        // Clear of the headers and the labels placed already: out from the
        // arc's side first, then the other way.
        const at = { x: route.mid.x - tw / 2 - 6, y: route.mid.y - 8 };
        const box = { ...at, w: tw + 12, h: 16 };
        const away = route.mid.y < route.start.y ? -18 : 18;
        const hit = () => labels.some((o) => box.x < o.x + o.w && o.x < box.x + box.w && box.y < o.y + o.h && o.y < box.y + box.h);
        for (let n = 1; n <= 12 && hit(); n++) {
          box.y = at.y + away * Math.ceil(n / 2) * (n % 2 ? 1 : -1);
        }
        if (hit()) {
          box.y = at.y;
        }
        // The shared links' labels show with their arcs: they don't move the others.
        if (!arc.shared) {
          labels.push(box);
        }
        text.setAttribute('x', String(box.x + box.w / 2));
        text.setAttribute('y', String(box.y + 8));
        pill.setAttribute('x', String(box.x));
        pill.setAttribute('y', String(box.y));
        pill.setAttribute('width', String(box.w));
        pill.setAttribute('height', '16');
        pill.setAttribute('rx', '8');
      }
    });
    // Lines to boards on other pages: a tag by their screen.
    const away = all.filter((a) => !a.to && boxes.has(a.from.id));
    const stacked = new Map();
    for (const arc of away) {
      const b = boxes.get(arc.from.id);
      const n = stacked.get(arc.from.id) || 0;
      stacked.set(arc.from.id, n + 1);
      const words = arc.label ? `${arc.label} → ${arc.target}` : `→ ${arc.target}`;
      noteTag('flow-tag away', words, b.x + b.w + 6, b.y + 18 + n * 24, arc.notes.map((x) => x.source).join('\n'));
    }
    const [focus, shared] = (flowFocus || '').split('|');
    flowFocus = undefined;
    focusFlows(focus || undefined, !!shared);
  }

  /**
   * Bring the arcs of screen `id` forward (none: all as they are); with
   * `shared`, only the shared links into it, for its header's tag.
   */
  function focusFlows(id, shared) {
    const key = id && shared ? `${id}|shared` : id;
    if (key === flowFocus) {
      return;
    }
    flowFocus = key;
    const svg = notesLayer.querySelector('svg.flows');
    if (!svg) {
      return;
    }
    const near = (g) => (shared ? g.dataset.to === id && g.classList.contains('shared') : g.dataset.from === id || g.dataset.to === id);
    const touched = id ? [...svg.querySelectorAll('.flow-arc')].filter(near) : [];
    svg.classList.toggle('focusing', touched.length > 0);
    const labelLayer = svg.querySelector('.flow-labels');
    for (const g of svg.querySelectorAll('.flow-arc')) {
      g.classList.toggle('focus', touched.includes(g));
      g.classList.toggle('out', touched.includes(g) && g.dataset.from === id);
      // In front of the others, under the labels.
      if (touched.includes(g)) {
        svg.insertBefore(g, labelLayer);
      }
    }
    for (const label of svg.querySelectorAll('.flow-label')) {
      const lit = !!id && near(label);
      label.classList.toggle('dim', touched.length > 0 && !lit);
      label.classList.toggle('lit', lit);
    }
  }

  /** The lines a pin stands for. */
  function pinNotes(id) {
    if (id === 'page') {
      return { title: 'The page', notes: map.pageNotes || [] };
    }
    const l = map.layers.find((x) => x.id === id);
    return l ? { title: l.path, notes: l.notes || [] } : undefined;
  }

  /**
   * The pin grown into a card: a header with its icon where the pin was,
   * the layer's name and a close button, and a row for each line (a click
   * on one shows it in the code). Clicking the pin again, the close
   * button, Escape or a click elsewhere closes it.
   */
  function openNoteCard(id) {
    const what = pinNotes(id);
    const spot = spotOf(id);
    if (!what || !spot) {
      return;
    }
    closeNoteCard();
    openPin = id;
    const card = document.createElement('div');
    card.className = 'pin-card overlay';
    card.setAttribute('role', 'dialog');
    card.setAttribute('aria-label', what.title);
    const head = document.createElement('div');
    head.className = 'pin-card-head';
    const title = document.createElement('span');
    title.className = 'pin-card-title';
    title.textContent = L.shortPath(what.title);
    title.title = what.title;
    const close = document.createElement('button');
    close.className = 'pin-close';
    close.innerHTML = CLOSE_ICON;
    close.title = 'Close (Esc)';
    close.setAttribute('aria-label', 'Close');
    close.addEventListener('click', () => {
      closeNoteCard();
      spot.querySelector('.note-pin')?.focus({ preventScroll: true });
    });
    head.append(title, close);
    const rows = document.createElement('div');
    rows.className = 'pin-card-rows';
    for (const n of what.notes) {
      const row = document.createElement(caps.goToLine && !n.file ? 'button' : 'div');
      row.className = `note-row ${n.kind}${n.inherited ? ' inherited' : ''}`;
      const kind = document.createElement('span');
      kind.className = 'note-kind';
      kind.textContent = n.kind === 'on' ? n.trigger : n.kind === 'when' ? 'when' : 'note';
      const text = document.createElement('span');
      text.className = 'note-text';
      text.textContent = n.kind === 'on' ? summary(n).replace(`${n.trigger} · `, '') : n.kind === 'when' ? summary(n).replace(/^when /, '') : summary(n);
      row.append(kind, text);
      // A line from an imported file says which file (line numbers are in
      // the right-click menu only).
      if (n.file) {
        const where = document.createElement('span');
        where.className = 'note-file';
        where.textContent = n.file;
        row.append(where);
      }
      row.title = n.inherited ? `${n.source}\n(from the component)` : n.source;
      if (row.tagName === 'BUTTON') {
        row.addEventListener('click', () => vscode.postMessage({ type: 'reveal', line: n.line, focus: true }));
      }
      rows.append(row);
    }
    card.append(head, rows);
    // A click in the card is not a click on the layer under it.
    card.addEventListener('click', (e) => e.stopPropagation());
    spot.classList.add('open');
    spot.querySelector('.note-pin')?.setAttribute('aria-expanded', 'true');
    spot.append(card);
    placeNoteCard();
  }

  /** The card grows to the left of its pin when there is no room on the right. */
  function placeNoteCard() {
    const spot = openPin && spotOf(openPin);
    const card = spot && spot.querySelector('.pin-card');
    if (card) {
      growAway(spot, card.offsetWidth - 6);
    }
  }

  function closeNoteCard() {
    openPin = undefined;
    for (const spot of notesLayer.querySelectorAll('.pin-spot.open')) {
      spot.classList.remove('open');
      spot.querySelector('.pin-card')?.remove();
      spot.querySelector('.note-pin')?.setAttribute('aria-expanded', 'false');
    }
  }

  // ---- Play ------------------------------------------------------------------
  // One screen at a time, fitted to the stage, and what is open over it,
  // as the on lines say: clicks, hovers, keys and after= timers. A screen
  // is cut from the picture at once, then rendered sharp. A board on
  // another page switches the preview to that page.

  const player = $('player');
  const playView = $('play-view');
  const playTip = $('play-tip');
  const playSaid = $('play-said');
  /** The spots drawn over the screens: the one under the pointer, and flashes. */
  const playSpots = document.createElement('div');
  /** The screen Play started on, for Start over. */
  let playStart;
  /** The flow Play started, by name, if it started one. */
  let playFlow;
  /** The menu of flows the ▷ button opened, and whether it was open when the last press began. */
  let playMenu;
  let playMenuWasOpen = false;
  /** The screens shown, the base first: `{layer, x, y, k, el, canvas, img}` in stage pixels. */
  let shots = [];
  /** The timers of the top screen's `after=` lines. */
  let playTimers = [];
  /** The layer whose hover line ran last, while the pointer is on it. */
  let hoverEntered;
  /** A board a hover line opened: closed when the pointer leaves both. */
  let hoverOpen;
  /** Sharp renders of screens by id, for this render of the drawing only. */
  let sharp = new Map();
  /** The sharp render asked for last. */
  let playAsk = { id: 0 };
  /** The page Play switched to, waiting for its render. */
  let playWaiting;
  let saidTimer;
  /** Room around the screen, above it for the bar and below it for what a line said, in CSS pixels. */
  const PLAY_MARGIN = 24;
  const PLAY_TOP = 60;
  const PLAY_BOTTOM = 56;

  function layerById(id) {
    return map ? map.layers.find((l) => l.id === id) : undefined;
  }

  /**
   * What a line says, in a few words, naming the board it leads to by its
   * name when it is on the page shown: `click · go → Cart`, though the line
   * says "Desktop/Cart" to tell it from another page's Cart.
   */
  function summary(n) {
    const to = n.targetId && layerById(n.targetId);
    return L.noteSummary(to ? { ...n, target: L.layerName(to.path) } : n);
  }

  /** The screen in the middle of a zoomed-in view, if there is one. */
  function screenInView() {
    if (zoom === 'fit' || !image.naturalWidth) {
      return undefined;
    }
    const k = cssPerUnit();
    const x = map.x + (stage.clientWidth / 2 - view.x) / k;
    const y = map.y + (stage.clientHeight / 2 - view.y) / k;
    return L.screensOf(map).find((s) => x >= s.x && x <= s.x + s.width && y >= s.y && y <= s.y + s.height);
  }

  /**
   * Where to start when there is no choice to make: the screen in view, else
   * the page's flow, else the first screen whose lines act, else the first.
   */
  function startScreen() {
    const screens = L.screensOf(map);
    return (
      screenInView() ||
      screens.find((s) => s.start) ||
      screens.find((s) => L.hotspots(map, s.id).length) ||
      screens[0]
    );
  }

  /**
   * The ▷ button: with several flows on the page (or a flow and a screen in
   * view that doesn't start one), a menu to pick where to start; otherwise
   * Play starts straight away.
   */
  function choosePlay() {
    if (!map || !image.naturalWidth) {
      return;
    }
    const flows = L.flowsOf(map);
    const mid = screenInView();
    const items = flows.map((f) => ({
      label: f.name,
      detail: L.shortPath(f.screen.path),
      run: () => startPlay(f.screen, f.name),
    }));
    if (mid && !mid.start) {
      items.push('separator', { label: 'From the screen in view', detail: L.shortPath(mid.path), run: () => startPlay(mid) });
    }
    if (flows.length < 2 && !(flows.length === 1 && mid && !mid.start)) {
      startPlay();
      return;
    }
    closeMenus();
    const r = $('play').getBoundingClientRect();
    playMenu = openMenu(items, r.left, r.bottom + 4, { title: 'Play', sub: 'Where to start' }, undefined, r);
    playMenu.querySelector('.menu-item')?.focus();
  }

  function startPlay(screen, flow) {
    if (!map || !image.naturalWidth) {
      return;
    }
    screen = screen || startScreen();
    if (!screen) {
      showToast({ kind: 'error', text: 'Nothing to play: the page has no boards' });
      return;
    }
    playFlow = flow || screen.start;
    closeNoteCard();
    closeMenus();
    showHover(undefined);
    dropPatches();
    play = { screen: screen.id, overlays: [], history: [] };
    playStart = screen.id;
    player.hidden = false;
    drawNoteButtons();
    drawPlay();
  }

  function stopPlay() {
    if (!play) {
      return;
    }
    play = undefined;
    playWaiting = undefined;
    hoverOpen = undefined;
    hoverEntered = undefined;
    clearPlayTimers();
    shots = [];
    playView.replaceChildren();
    playSpots.replaceChildren();
    player.hidden = true;
    playTip.hidden = true;
    playSaid.hidden = true;
    drawNoteButtons();
    schedulePatch(true);
  }

  /** Run line `n` of layer `l`: say what it does, and move as it says. */
  function runLine(n, l) {
    say(n, l);
    const next = L.playStep(play, n);
    if (next !== play) {
      play = next;
      drawPlay();
    }
    return next;
  }

  /** Lay out the screens Play's state names, and what goes with them. */
  function drawPlay() {
    if (!play || !map) {
      return;
    }
    clearPlayTimers();
    playTip.hidden = true;
    playSpots.replaceChildren();
    playView.classList.remove('pointing');
    const base = layerById(play.screen);
    if (!base) {
      elsewhere(play.screen);
      return;
    }
    // A board opened from another page can't lie over this one: it
    // becomes the screen.
    const away = play.overlays.find((id) => !layerById(id));
    if (away) {
      play = { screen: away, overlays: [], history: [...play.history, play.screen] };
      elsewhere(away);
      return;
    }
    playWaiting = undefined;
    const W = stage.clientWidth;
    const H = stage.clientHeight;
    const k = Math.min((W - 2 * PLAY_MARGIN) / base.width, (H - PLAY_TOP - PLAY_BOTTOM) / base.height, 2);
    if (!(k > 0)) {
      return;
    }
    const bx = Math.round((W - base.width * k) / 2);
    const by = Math.round(PLAY_TOP + (H - PLAY_TOP - PLAY_BOTTOM - base.height * k) / 2);
    const want = [{ layer: base, x: bx, y: by }];
    for (const id of play.overlays) {
      const l = layerById(id);
      const at = L.overlayAt(base, l.width, l.height);
      want.push({ layer: l, x: bx + at.x * k, y: by + at.y * k });
    }
    // What stays keeps its element, so it doesn't fade in again: what is
    // open over a screen comes and goes on top of it.
    let same = 0;
    while (same < shots.length && same < want.length && shots[same].layer.id === want[same].layer.id) {
      same++;
    }
    for (const sh of shots.slice(same)) {
      sh.el.remove();
    }
    shots = want.map((w, i) => {
      const sh = i < same ? shots[i] : newShot(i === 0);
      return { ...sh, layer: w.layer, x: w.x, y: w.y, k };
    });
    for (const sh of shots) {
      paintShot(sh);
      if (!sh.el.isConnected) {
        playView.append(sh.el);
      }
    }
    playView.append(playSpots);
    drawPlayBar();
    armTimers();
    sharpen();
  }

  function newShot(base) {
    const el = document.createElement('div');
    el.className = base ? 'play-shot base' : 'play-shot';
    const canvas = document.createElement('canvas');
    const img = document.createElement('img');
    img.alt = '';
    img.hidden = true;
    // An SVG picture's part, drawn from the one in the page.
    const vec = document.createElementNS(SVG, 'svg');
    vec.setAttribute('aria-hidden', 'true');
    const use = document.createElementNS(SVG, 'use');
    use.setAttribute('href', '#preview-drawing');
    vec.append(use);
    el.append(canvas, img, vec);
    return { el, canvas, img, vec };
  }

  /**
   * Draw a screen cut from the picture, and its sharp render over it when
   * there is one. An SVG picture's screen is the part of the one in the
   * page, drawn by the page as it is (not through the image, in which
   * WebKit misplaces shadows), sharp at any size.
   */
  function paintShot(sh) {
    const l = sh.layer;
    const k = sh.k;
    place(sh.el, { x: sh.x, y: sh.y, w: l.width * k, h: l.height * k });
    sh.vec.style.display = vectorEl ? '' : 'none';
    sh.canvas.hidden = !!vectorEl;
    if (vectorEl) {
      sh.img.hidden = true;
      sh.vec.setAttribute('viewBox', `${l.x - map.x} ${l.y - map.y} ${l.width} ${l.height}`);
      sh.vec.style.width = `${l.width * k}px`;
      sh.vec.style.height = `${l.height * k}px`;
      return;
    }
    const dpr = window.devicePixelRatio || 1;
    const c = sh.canvas;
    c.width = Math.max(1, Math.round(l.width * k * dpr));
    c.height = Math.max(1, Math.round(l.height * k * dpr));
    c.style.width = `${l.width * k}px`;
    c.style.height = `${l.height * k}px`;
    const ctx = c.getContext('2d');
    if (ctx) {
      ctx.imageSmoothingQuality = 'high';
      ctx.drawImage(image, (l.x - map.x) * scale, (l.y - map.y) * scale, l.width * scale, l.height * scale, 0, 0, c.width, c.height);
    }
    const s = sharp.get(l.id);
    sh.img.hidden = !s;
    if (s) {
      if (sh.img.src !== s.src) {
        sh.img.src = s.src;
      }
      place(sh.img, { x: (s.area.x - l.x) * k, y: (s.area.y - l.y) * k, w: s.area.width * k, h: s.area.height * k });
    }
  }

  /** Ask for a sharp render of the screens the picture is too small for, the top one first. */
  function sharpen() {
    if (!caps.detail || !play || !shots.length) {
      return;
    }
    const need = shots[0].k * (window.devicePixelRatio || 1);
    const have = pictureDensity();
    for (const sh of [...shots].reverse()) {
      const l = sh.layer;
      const got = sharp.get(l.id);
      if (got && got.density >= Math.min(need, got.most) * 0.9) {
        continue;
      }
      const most = Math.min(PATCH_SIDE / Math.max(l.width, l.height), Math.sqrt(PATCH_PIXELS / (l.width * l.height)));
      const density = Math.min(need, most);
      if (density <= have * 1.05) {
        continue;
      }
      if (playAsk.screen === l.id && playAsk.density >= density * 0.9) {
        return;
      }
      playAsk = { id: playAsk.id + 1, screen: l.id, density, most };
      vscode.postMessage({ type: 'detail', id: playAsk.id, gen: -1, x: l.x, y: l.y, w: l.width, h: l.height, scale: density });
      return;
    }
  }

  function takeSharp(m) {
    if (m.id !== playAsk.id || !playAsk.screen || !m.area) {
      return;
    }
    const ask = playAsk;
    playAsk = { id: ask.id };
    sharp.set(ask.screen, { src: `data:image/png;base64,${m.data}`, area: m.area, density: ask.density, most: ask.most });
    for (const sh of shots) {
      if (sh.layer.id === ask.screen) {
        paintShot(sh);
      }
    }
    sharpen();
  }

  /** Switch the preview to the page board `id` is on, and play on when it comes. */
  function elsewhere(id) {
    const board = targets.find((t) => t.kind === 'board' && t.id === id);
    const page = board && targets.find((t) => t.kind === 'page' && t.name === board.page);
    if (!page || playWaiting === page.id) {
      stopPlay();
      showToast({ kind: 'error', text: `Play can't show ${board ? `"${board.name}"` : 'that board'}` });
      return;
    }
    playWaiting = page.id;
    sayText(`Opening the page ${page.name}…`);
    zoom = 'fit';
    save({ zoom, target: page.id });
    targetSelect.value = page.id;
    drawCrumb();
    vscode.postMessage({ type: 'target', id: page.id });
  }

  function drawPlayBar() {
    const top = shots[shots.length - 1];
    // The screen, and what is open over it.
    const names = shots.map((sh) => sh.layer.path).join(' › ');
    $('play-screen').textContent = playFlow ? `${playFlow}: ${names}` : names;
    $('play-screen').title = playFlow ? `The flow ${playFlow}: ${names}` : names;
    $('play-back').disabled = !(play.overlays.length || play.history.length);
    const whens = $('play-whens');
    whens.replaceChildren();
    if (!top) {
      return;
    }
    // What no click leads to: the when lines, to try by hand.
    for (const l of map.layers) {
      if (l.screenId !== top.layer.id) {
        continue;
      }
      for (const n of l.notes || []) {
        if (n.kind === 'when' && n.action) {
          const b = document.createElement('button');
          b.className = 'play-when';
          b.textContent = `when ${n.condition}`;
          b.title = n.source;
          b.addEventListener('click', () => runLine(n, l));
          whens.append(b);
        }
      }
    }
  }

  function clearPlayTimers() {
    for (const t of playTimers) {
      clearTimeout(t);
    }
    playTimers = [];
  }

  /** Start the top screen's after= lines. */
  function armTimers() {
    const top = shots[shots.length - 1];
    for (const s of L.hotspots(map, top.layer.id)) {
      for (const n of s.lines) {
        const ms = L.afterMs(n.trigger);
        if (ms !== undefined) {
          playTimers.push(setTimeout(() => play && runLine(n, s.layer), ms));
        }
      }
    }
  }

  /** Say what a line did, with its text, at the bottom for a while. */
  function say(n, l) {
    const verb = (n.action || '').split(' ')[0];
    const what = document.createElement('span');
    what.className = 'said-what';
    what.textContent = `${L.layerName(l.path)} · ${summary({ ...n, text: undefined })}`;
    const parts = [what];
    const more = [
      n.text,
      verb === 'url' && 'not followed in the preview',
      verb === 'set' && 'Play shows the screen as drawn',
    ].filter(Boolean);
    if (more.length) {
      const t = document.createElement('span');
      t.className = 'said-text';
      t.textContent = ` — ${more.join('; ')}`;
      parts.push(t);
    }
    showSaid(parts);
  }

  function sayText(text) {
    const t = document.createElement('span');
    t.className = 'said-text';
    t.textContent = text;
    showSaid([t]);
  }

  function showSaid(parts) {
    playSaid.replaceChildren(...parts);
    playSaid.hidden = false;
    clearTimeout(saidTimer);
    saidTimer = setTimeout(() => (playSaid.hidden = true), 4000);
  }

  /** The canvas point under a pointer event on shot `sh`, or undefined off it. */
  function shotPoint(sh, e) {
    const r = playView.getBoundingClientRect();
    const px = e.clientX - r.left;
    const py = e.clientY - r.top;
    const l = sh.layer;
    if (px < sh.x || py < sh.y || px > sh.x + l.width * sh.k || py > sh.y + l.height * sh.k) {
      return undefined;
    }
    return { x: l.x + (px - sh.x) / sh.k, y: l.y + (py - sh.y) / sh.k };
  }

  /** Layer `l` of shot `sh`'s screen, in stage pixels. */
  function spotBox(sh, l) {
    return { x: sh.x + (l.x - sh.layer.x) * sh.k, y: sh.y + (l.y - sh.layer.y) * sh.k, w: l.width * sh.k, h: l.height * sh.k };
  }

  function addSpot(sh, l, cls) {
    const el = document.createElement('div');
    el.className = cls;
    place(el, spotBox(sh, l));
    playSpots.append(el);
    return el;
  }

  /** A click on nothing: show where the clicks are. */
  function flashSpots(sh) {
    for (const s of L.hotspots(map, sh.layer.id)) {
      if (s.lines.some((n) => n.trigger === 'click' || n.trigger === 'press')) {
        const el = addSpot(sh, s.layer, 'play-spot flash');
        setTimeout(() => el.remove(), 800);
      }
    }
  }

  playView.addEventListener('mousemove', (e) => {
    const top = shots[shots.length - 1];
    if (!play || !top) {
      return;
    }
    // A board a hover line opened stays while the pointer is on it or on
    // the layer that opened it.
    if (hoverOpen && hoverOpen.depth === play.overlays.length) {
      const opener = shots[hoverOpen.shot];
      const onOpener = opener && opener.layer.id === hoverOpen.screen && pointIn(shotPoint(opener, e), hoverOpen.layer);
      if (!onOpener && !shotPoint(top, e)) {
        hoverOpen = undefined;
        play = { ...play, overlays: play.overlays.slice(0, -1) };
        drawPlay();
        return;
      }
    } else {
      hoverOpen = undefined;
    }
    const p = shotPoint(top, e);
    const spots = p ? L.hotspots(map, top.layer.id) : [];
    const hovered = p && L.hotspotAt(spots, p.x, p.y, ['hover']);
    if (!hovered) {
      hoverEntered = undefined;
    } else if (hovered.layer.id !== hoverEntered) {
      hoverEntered = hovered.layer.id;
      const depth = play.overlays.length;
      const opens = (hovered.line.action || '').startsWith('open ');
      const shot = shots.length - 1;
      runLine(hovered.line, hovered.layer);
      if (opens && play && play.overlays.length === depth + 1) {
        hoverOpen = { depth: depth + 1, shot, screen: top.layer.id, layer: hovered.layer };
      }
      return;
    }
    const hit = p && L.hotspotAt(spots, p.x, p.y, ['click', 'press', 'hover']);
    playView.classList.toggle('pointing', !!hit && hit.line.trigger !== 'hover');
    playSpots.querySelector('.play-spot.hovered')?.remove();
    if (!hit) {
      playTip.hidden = true;
      return;
    }
    const b = spotBox(top, hit.layer);
    addSpot(top, hit.layer, 'play-spot hovered');
    playTip.textContent = summary({ ...hit.line, text: undefined });
    playTip.style.left = `${b.x}px`;
    playTip.style.top = `${b.y >= 24 ? b.y - 22 : b.y + b.h + 2}px`;
    playTip.hidden = false;
  });

  function pointIn(p, l) {
    return !!p && p.x >= l.x && p.x <= l.x + l.width && p.y >= l.y && p.y <= l.y + l.height;
  }

  playView.addEventListener('mouseleave', () => {
    playTip.hidden = true;
    playSpots.querySelector('.play-spot.hovered')?.remove();
  });

  playView.addEventListener('click', (e) => {
    const top = shots[shots.length - 1];
    if (!play || !top) {
      return;
    }
    const p = shotPoint(top, e);
    if (!p) {
      // Off what is open over the screen, but on the screen: it closes,
      // as a menu would.
      if (shots.length > 1 && shotPoint(shots[0], e)) {
        hoverOpen = undefined;
        play = { ...play, overlays: play.overlays.slice(0, -1) };
        drawPlay();
      }
      return;
    }
    const hit = L.hotspotAt(L.hotspots(map, top.layer.id), p.x, p.y, ['click', 'press']);
    if (hit) {
      runLine(hit.line, hit.layer);
    } else {
      flashSpots(top);
    }
  });

  /** Keys while playing: the top screen's key= lines, else Escape stops. */
  function playKey(e) {
    if (typing(e)) {
      return;
    }
    const top = shots[shots.length - 1];
    if (top) {
      for (const s of L.hotspots(map, top.layer.id)) {
        const n = s.lines.find((x) => L.keyMatches(x.trigger, e.key));
        if (n) {
          e.preventDefault();
          runLine(n, s.layer);
          return;
        }
      }
    }
    if (e.key === 'Escape') {
      e.preventDefault();
      stopPlay();
    }
  }

  // A press on ▷ while its menu is open only closes the menu (the window's
  // press listener closes it before the click).
  window.addEventListener(
    'pointerdown',
    () => (playMenuWasOpen = !!playMenu && menus.includes(playMenu)),
    true,
  );
  $('play').addEventListener('click', () => {
    if (playMenuWasOpen) {
      playMenuWasOpen = false;
      return;
    }
    if (play) {
      stopPlay();
    } else {
      choosePlay();
    }
  });
  $('play-stop').addEventListener('click', stopPlay);
  $('play-back').addEventListener('click', () => {
    if (play) {
      hoverOpen = undefined;
      play = L.playStep(play, { action: 'back' });
      drawPlay();
    }
  });
  $('play-restart').addEventListener('click', () => {
    if (play) {
      hoverOpen = undefined;
      play = { screen: playStart, overlays: [], history: [] };
      drawPlay();
    }
  });

  // ---- Minimap -----------------------------------------------------------

  /** Draw the drawing in small into the minimap, once per image. */
  function paintMinimap() {
    const { w, h } = size();
    const m = V.minimap(view, w, h, 1, 1, MINI_W, MINI_H);
    const dpr = window.devicePixelRatio || 1;
    miniCanvas.width = Math.max(1, Math.round(m.width * dpr));
    miniCanvas.height = Math.max(1, Math.round(m.height * dpr));
    miniCanvas.style.width = `${m.width}px`;
    miniCanvas.style.height = `${m.height}px`;
    const ctx = miniCanvas.getContext('2d');
    if (ctx) {
      ctx.imageSmoothingQuality = 'high';
      ctx.drawImage(image, 0, 0, miniCanvas.width, miniCanvas.height);
    }
  }

  /** Show the minimap when the drawing doesn't all fit, with the view on it. */
  function drawMinimap() {
    const { w, h } = size();
    const sw = stage.clientWidth;
    const sh = stage.clientHeight;
    const room = sw >= MINI_STAGE_W && sh >= MINI_STAGE_H;
    minimap.hidden = !image.naturalWidth || !room || V.fits(view, w, h, sw, sh);
    if (minimap.hidden) {
      return;
    }
    const box = V.minimap(view, w, h, sw, sh, MINI_W, MINI_H).box;
    // The picture sits inside 8 px of padding and a 1 px border.
    miniView.style.left = `${8 + box.x}px`;
    miniView.style.top = `${8 + box.y}px`;
    miniView.style.width = `${Math.max(box.w, 4)}px`;
    miniView.style.height = `${Math.max(box.h, 4)}px`;
  }

  /** Centre the view on the minimap point under a pointer event. */
  function centreFromMinimap(e) {
    const { w, h } = size();
    const m = V.minimap(view, w, h, 1, 1, MINI_W, MINI_H);
    const r = miniCanvas.getBoundingClientRect();
    const cx = Math.min(w, Math.max(0, (e.clientX - r.left) / m.scale));
    const cy = Math.min(h, Math.max(0, (e.clientY - r.top) / m.scale));
    moveTo(V.centreOn(view, cx, cy, stage.clientWidth, stage.clientHeight));
  }

  minimap.addEventListener('pointerdown', (e) => {
    if (e.button !== 0) {
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    drag = { minimap: true, moved: true };
    minimap.setPointerCapture(e.pointerId);
    centreFromMinimap(e);
  });
  minimap.addEventListener('pointermove', (e) => {
    if (drag?.minimap) {
      centreFromMinimap(e);
    }
  });
  minimap.addEventListener('pointerup', () => endDrag());
  minimap.addEventListener('pointercancel', () => endDrag());

  // ---- Toolbar -------------------------------------------------------------

  /** The breadcrumb: the page, and the board when one is chosen. */
  function drawCrumb() {
    const t = targets.find((x) => x.id === state.target);
    const firstPage = targets.find((x) => x.kind === 'page');
    const page = t ? (t.kind === 'page' ? t.name : t.page) : firstPage?.name;
    const board = t && t.kind === 'board' ? t.name : undefined;
    const crumbPage = $('crumb-page');
    crumbPage.textContent = page ?? 'First page';
    crumbPage.classList.toggle('alone', !board);
    $('crumb-slash').hidden = !board;
    $('crumb-board').hidden = !board;
    $('crumb-board').textContent = board ?? '';
  }

  /** The theme the drawing is shown in. */
  function currentTheme() {
    return state.theme || activeTheme;
  }

  /**
   * Two or three themes of one group (`Mode/Light`, `Mode/Dark`) are
   * segments; one theme needs no control; others get a menu.
   */
  function drawThemes() {
    const segments = $('segments');
    const groups = new Set(themes.map((t) => (t.includes('/') ? t.slice(0, t.lastIndexOf('/')) : '')));
    const asSegments = themes.length >= 2 && themes.length <= 3 && groups.size === 1;
    segments.hidden = !asSegments;
    $('theme-picker').hidden = asSegments || themes.length < 2;
    segments.replaceChildren();
    if (asSegments) {
      for (const t of themes) {
        const b = document.createElement('button');
        b.type = 'button';
        b.setAttribute('role', 'radio');
        b.setAttribute('aria-checked', String(t === currentTheme()));
        b.textContent = t.slice(t.lastIndexOf('/') + 1);
        b.title = `Show the drawing in ${t}`;
        b.addEventListener('click', () => {
          if (t !== currentTheme()) {
            save({ theme: t });
            drawThemes();
            vscode.postMessage({ type: 'theme', name: t });
          }
        });
        segments.append(b);
      }
    } else {
      // The first item is the drawing's own choice; with one group, its theme isn't listed again.
      const oneGroup = groups.size === 1;
      fill(
        themeSelect,
        themes.filter((t) => !(oneGroup && t === activeTheme)).map((t) => ({ label: t, value: t })),
        state.theme === activeTheme && oneGroup ? '' : state.theme,
        oneGroup && activeTheme ? `${activeTheme} (active)` : 'Active themes',
      );
      $('theme-label').textContent = state.theme || (oneGroup ? activeTheme : undefined) || 'Active themes';
    }
  }

  function fill(select, items, selected, first) {
    select.replaceChildren();
    select.append(new Option(first, ''));
    for (const item of items) {
      select.append(new Option(item.label, item.value));
    }
    select.value = selected || '';
  }

  function plural(n, one) {
    return `${n} ${one}${n === 1 ? '' : 's'}`;
  }

  /** The problems badge: the worst kind there is, and how many. */
  function drawProblems(m) {
    const badge = $('problems');
    badge.hidden = !m.enabled;
    if (!m.enabled) {
      return;
    }
    const [kind, text] =
      m.errors > 0
        ? ['error', plural(m.errors, 'error')]
        : m.warnings > 0
          ? ['warn', plural(m.warnings, 'warning')]
          : m.hints > 0
            ? ['info', plural(m.hints, 'hint')]
            : ['check', 'No problems'];
    const iconEl = $('problems-icon');
    iconEl.innerHTML = icon(kind);
    iconEl.className = `ico ${{ error: 'danger', warn: 'warn', info: 'info', check: 'ok' }[kind]}`;
    $('problems-text').textContent = text;
    badge.classList.toggle('errors', m.errors > 0);
    const all = [plural(m.errors, 'error'), plural(m.warnings, 'warning'), plural(m.hints, 'hint')].join(', ');
    badge.title = `${all}. Click to show the Problems panel`;
  }

  // ---- Status --------------------------------------------------------------

  function setStatus(kind, text) {
    $('state-icon').innerHTML = icon(kind);
    status.textContent = text;
  }

  function drawDims() {
    const { w, h } = size();
    dims.textContent = image.naturalWidth ? `· ${Math.round(w)} × ${Math.round(h)}` : '';
  }

  /** How long ago the last good render came, for the stale pill. */
  function ago() {
    const s = Math.max(0, Math.round((Date.now() - renderedAt) / 1000));
    return s < 60 ? `${s} s ago` : `${Math.round(s / 60)} min ago`;
  }

  function showStale(on) {
    clearInterval(staleTimer);
    $('stale').hidden = !on;
    if (on) {
      const tick = () => ($('stale-text').textContent = `Last good render, ${ago()}`);
      tick();
      staleTimer = setInterval(tick, 1000);
    }
  }

  /** The canvas position under the pointer, in the drawing's units. */
  function showPointer(e) {
    const p = canvasPoint(e);
    const { w, h } = size();
    const inside = p && p.x >= map.x && p.y >= map.y && p.x <= map.x + w && p.y <= map.y + h;
    pointer.textContent = inside ? `x ${Math.round(p.x)}  y ${Math.round(p.y)}` : '';
  }

  // ---- Messages from the extension ----------------------------------------

  window.addEventListener('message', (event) => {
    const m = event.data;
    switch (m.type) {
      case 'init':
        caps = { ...caps, ...m.capabilities };
        adopt(m.state);
        drawCrumb();
        drawThemes();
        break;
      case 'state':
        adopt(m.state);
        drawCrumb();
        drawThemes();
        break;
      case 'busy':
        body.classList.add('busy');
        if (!body.classList.contains('failed')) {
          setStatus('spinner', 'Rendering…');
        }
        break;
      case 'image': {
        // A newer picture replaces one held.
        if (held) {
          clearTimeout(held.timer);
          held = undefined;
        }
        if (!(holds(m) && hold(m))) {
          showImage(m);
        }
        $('error').hidden = true;
        showStale(false);
        body.classList.remove('busy', 'failed');
        break;
      }
      case 'error': {
        // The last picture that rendered is still the one to show.
        if (held) {
          release();
        }
        const place = m.place;
        $('error-where').textContent = place
          ? `${place.file}${place.count > 1 ? ` · ${place.count - 1} more` : ''}`
          : 'Could not render';
        $('error-text').textContent = place ? place.message : m.text;
        $('error-text').title = m.text;
        const go = $('error-go');
        go.hidden = !place;
        go.textContent = 'Show in the code';
        go.onclick = place
          ? () => vscode.postMessage({ type: 'reveal', line: place.line, source: place.source, focus: true })
          : null;
        $('error').hidden = false;
        empty.textContent = 'Nothing rendered yet.';
        body.classList.remove('busy');
        body.classList.add('failed');
        const shown = !!image.naturalWidth && !frame.hidden;
        setStatus('error', shown ? 'Compile error, showing the last good render' : 'Compile error');
        showStale(shown);
        break;
      }
      case 'detail':
        if (m.gen === -1) {
          takeSharp(m);
        } else if (m.gen === -2) {
          takeHeld(m);
        } else {
          takePatch(m);
        }
        break;
      case 'highlight':
        cursorLine = m.line;
        cursorImported = undefined;
        drawMarks();
        break;
      case 'problems':
        drawProblems(m);
        break;
      case 'toast':
        showToast(m);
        break;
      case 'tokens':
        drawer.take(m);
        break;
      case 'tokenSet':
        drawer.written(m);
        break;
      case 'fontList':
        drawer.fonts(m);
        break;
      case 'fontFace':
        void drawer.fontFace(m);
        break;
      case 'lists':
        adopt(m.state);
        if (m.targets) {
          targets = m.targets;
          fill(
            targetSelect,
            targets.map((t) => ({ label: t.kind === 'page' ? `Page: ${t.name}` : ` ${t.name}`, value: t.id })),
            state.target,
            'First page',
          );
        }
        themes = m.themes;
        activeTheme = m.active;
        drawCrumb();
        drawThemes();
        break;
    }
  });

  // ---- Controls ------------------------------------------------------------

  /**
   * The pickers open the preview's own menu, under them, rather than the
   * browser's list: a browser can place that anywhere (on the website, far
   * from the picker), and the menu looks like the rest. The select stays,
   * for its value, its change event and the keys that step through it.
   */
  function pickerMenu(select) {
    const r = select.parentElement.getBoundingClientRect();
    const items = [...select.options].map((o) => ({
      label: o.text.trim(),
      // A page's boards under it (the option's own indent is lost: browsers trim it).
      indent: select === targetSelect && targets.some((t) => t.kind === 'board' && t.id === o.value),
      checked: o.value === select.value,
      run: () => {
        if (select.value !== o.value) {
          select.value = o.value;
          select.dispatchEvent(new Event('change'));
        }
      },
    }));
    closeMenus();
    pickerOpen = select;
    const menu = openMenu(items, r.left, r.bottom + 4, undefined, undefined, r);
    (menu.querySelector('[aria-checked="true"]') || menu.querySelector('.menu-item'))?.focus();
  }
  for (const select of [targetSelect, themeSelect]) {
    select.addEventListener('mousedown', (e) => {
      e.preventDefault();
      // The press closed this picker's menu already (outside the menus): leave it closed.
      if (pickerOpen === select && performance.now() - menusClosedAt < 400) {
        return;
      }
      pickerMenu(select);
    });
    select.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' || e.key === ' ' || (e.altKey && e.key === 'ArrowDown')) {
        e.preventDefault();
        pickerMenu(select);
      }
    });
  }

  targetSelect.addEventListener('change', () => {
    stopPlay();
    // Another page or board: show it whole when it arrives.
    zoom = 'fit';
    save({ zoom, target: targetSelect.value || undefined });
    drawCrumb();
    vscode.postMessage({ type: 'target', id: targetSelect.value });
    // Done choosing: let go of the focus, so the picker isn't left ringed
    // and keys go to the canvas again.
    targetSelect.blur();
  });
  themeSelect.addEventListener('change', () => {
    save({ theme: themeSelect.value || undefined });
    drawThemes();
    vscode.postMessage({ type: 'theme', name: themeSelect.value });
    themeSelect.blur();
  });
  $('problems').addEventListener('click', () => vscode.postMessage({ type: 'showProblems' }));
  $('zoom-in').addEventListener('click', () => zoomTo(view.factor * 1.25));
  $('zoom-out').addEventListener('click', () => zoomTo(view.factor / 1.25));
  $('zoom-fit').addEventListener('click', fitToStage);
  $('zoom-1').addEventListener('click', () => zoomTo(1));
  $('source').addEventListener('click', () => vscode.postMessage({ type: 'openSource' }));
  $('notes').addEventListener('click', () => {
    save({ notes: !state.notes });
    if (!state.notes) {
      closeNoteCard();
    }
    drawNotes();
  });
  $('flows').addEventListener('click', () => {
    save({ flows: !state.flows });
    drawNotes();
  });
  function drawChecker() {
    body.classList.toggle('checker', !!state.checker);
    $('background').setAttribute('aria-pressed', String(!!state.checker));
  }
  $('background').addEventListener('click', () => {
    save({ checker: !state.checker });
    drawChecker();
  });
  drawChecker();
  drawCrumb();
  setStatus('spinner', 'Rendering…');

  frame.addEventListener('mousemove', (e) => {
    // The layer a menu is open for stays outlined.
    if (menus.length === 0) {
      // A pin or a flow chip is not the layer under it.
      const onNote = /** @type {Element} */ (e.target).closest('.pin-spot, .flow-start, .screen-from');
      if (onNote) {
        showHover(undefined);
        // The tag of the shared links draws them.
        if (onNote instanceof HTMLElement && onNote.classList.contains('screen-from')) {
          focusFlows(onNote.dataset.screen, true);
        }
        return;
      }
      const l = spaceDown || drag ? undefined : layerUnder(e);
      showHover(l);
      focusFlows(state.flows && l && map ? L.screenOf(map, l)?.id : undefined);
    }
  });
  frame.addEventListener('mouseleave', () => {
    if (menus.length === 0) {
      showHover(undefined);
      focusFlows(undefined);
    }
  });
  // A click on a layer outlines every layer of its line, with their sizes
  // (each copy of a component, say), and selects the line in the code if
  // it is open, without opening it (Go to line does); a right-click opens
  // its menu.
  frame.addEventListener('click', (e) => {
    closeNoteCard();
    const l = !spaceDown && !justPanned && layerUnder(e);
    if (l) {
      pick(l);
      drawMarks();
      // An imported layer's line is the `import` line: nothing to select.
      if (l.line !== null && !l.imported) {
        vscode.postMessage({ type: 'select', line: l.line });
      }
    }
    // The Tokens drawer lists the tokens of the layer clicked.
    drawer?.layerChosen(l || undefined);
  });
  stage.addEventListener('mousemove', showPointer);
  stage.addEventListener('mouseleave', () => (pointer.textContent = ''));

  /** Stage coordinates of a mouse event. */
  function stagePoint(e) {
    const r = stage.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  }

  // Pinch, or Ctrl/Cmd + wheel, zooms around the pointer; scrolling (two
  // fingers on a trackpad, or the wheel, with Shift for sideways) pans.
  stage.addEventListener(
    'wheel',
    (e) => {
      e.preventDefault();
      if (play) {
        return;
      }
      if (e.ctrlKey || e.metaKey) {
        const p = stagePoint(e);
        zoomTo(view.factor * V.wheelZoom(e.deltaY), p.x, p.y);
      } else {
        const { dx, dy } = V.wheelDelta(e, stage.clientHeight);
        panBy(-dx, -dy);
      }
      if (!spaceDown && !drag) {
        // What is under the pointer now.
        showHover(layerUnder(e));
        showPointer(e);
      }
    },
    { passive: false },
  );

  // Dragging pans: with Space held, with the middle button, or from the
  // empty canvas around the drawing. A plain click on the drawing still
  // shows the layer's source; the floating controls are buttons.
  stage.addEventListener('pointerdown', (e) => {
    const t = /** @type {Element} */ (e.target);
    if (t.closest('.overlay') || t.closest('.player')) {
      return;
    }
    const background = !frame.contains(t);
    if (e.button === 1 || (e.button === 0 && (spaceDown || background))) {
      e.preventDefault();
      drag = { x: e.clientX, y: e.clientY, moved: false };
      stage.setPointerCapture(e.pointerId);
      body.classList.add('panning');
      showHover(undefined);
    }
  });
  stage.addEventListener('pointermove', (e) => {
    if (!drag || drag.minimap) {
      return;
    }
    const dx = e.clientX - drag.x;
    const dy = e.clientY - drag.y;
    if (dx || dy) {
      drag = { x: e.clientX, y: e.clientY, moved: true };
      panBy(dx, dy);
    }
  });
  function endDrag() {
    if (!drag) {
      return;
    }
    if (drag.moved) {
      justPanned = true;
      setTimeout(() => (justPanned = false), 0);
    }
    drag = undefined;
    body.classList.remove('panning');
  }
  stage.addEventListener('pointerup', endDrag);
  stage.addEventListener('pointercancel', endDrag);
  // The middle button mustn't paste or open anything.
  stage.addEventListener('auxclick', (e) => e.preventDefault());

  /** Keys typed into a control are the control's. */
  function typing(e) {
    const t = e.target;
    return t instanceof HTMLSelectElement || t instanceof HTMLInputElement || (t instanceof HTMLElement && t.isContentEditable);
  }
  /** Whether the pointer is over the stage, where Space grabs the canvas. */
  let overStage = false;
  stage.addEventListener('pointerenter', () => (overStage = true));
  stage.addEventListener('pointerleave', () => (overStage = false));
  window.addEventListener('keydown', (e) => {
    // Over the canvas, Space grabs it: even with a menu open, or with the
    // focus left on a picker in the toolbar, where it would open the picker.
    const grab = e.code === 'Space' && overStage && !(e.target instanceof HTMLInputElement) && !drawerEl.contains(/** @type {Node} */ (e.target));
    if (grab && menus.length > 0 && !menus.some((m) => m.matches(':hover'))) {
      closeMenus();
    }
    if (menus.length > 0) {
      menuKey(e);
      return;
    }
    if (play) {
      playKey(e);
      return;
    }
    if (grab && e.target instanceof HTMLSelectElement) {
      e.target.blur();
    } else if (typing(e)) {
      return;
    }
    if (e.code === 'Space') {
      // Not scrolling, and not pressing the button that has focus.
      e.preventDefault();
      if (!spaceDown) {
        spaceDown = true;
        body.classList.add('space');
        showHover(undefined);
      }
    } else if (e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey && e.code === 'Digit1') {
      e.preventDefault();
      fitToStage();
    } else if (e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey && e.code === 'Digit0') {
      e.preventDefault();
      zoomTo(1);
    }
  });
  window.addEventListener('keyup', (e) => {
    if (e.code === 'Space') {
      e.preventDefault();
      spaceDown = false;
      body.classList.remove('space');
    }
  });
  window.addEventListener('blur', () => {
    closeMenus();
    spaceDown = false;
    body.classList.remove('space');
    endDrag();
  });

  // ---- The right-click menu ------------------------------------------------
  // (design/context-menu.kaku) Copy a layer's reference, name or id; export
  // the layer as an image, or the whole drawing for Penpot or Figma.

  const menuRoot = $('menus');
  /** When the menus last closed: a press on a picker that closed its own menu doesn't open it again. */
  let menusClosedAt = -Infinity;
  /** The picker whose menu is open, or was last. */
  let pickerOpen;
  /** The drawing's file name, as references give it. */
  function fileName() {
    const uri = state.uri || '';
    const last = uri.split(/[\\/]/).pop() || uri;
    try {
      return decodeURIComponent(last);
    } catch {
      return last;
    }
  }

  /** The file name an export of the whole drawing gets, without its extension. */
  function drawingStem() {
    return fileName().replace(/\.(kaku|penpot)$/i, '') || 'drawing';
  }

  /** The layer a right-click is on: one with a line first, as the outline shows. */
  function layerForMenu(e) {
    const p = canvasPoint(e);
    if (!p) {
      return undefined;
    }
    const slop = SLOP_PX / p.k;
    return L.layerAt(map, p.x, p.y, slop) || L.layerAt(map, p.x, p.y, slop, true);
  }

  /** The items of the menu for layer `l`, or for the drawing when none. */
  function menuItems(l) {
    const project = {
      label: 'Export project for',
      submenu: [
        caps.penpot && { label: 'Penpot', detail: '.penpot', run: () => exportAs('penpot') },
        { label: 'Figma', detail: '.figma.json', run: () => exportAs('figma') },
      ].filter(Boolean),
    };
    // The whole of what the preview shows: its page, or the board picked.
    const shown = targets.find((t) => t.id === state.target);
    const whole = {
      label: `Export ${shown?.kind === 'board' ? 'board' : 'page'} as`,
      submenu: [
        { label: 'PNG', detail: '.png', run: () => exportAs('png', undefined, shown?.name) },
        { label: 'JPEG', detail: '.jpg', run: () => exportAs('jpeg', undefined, shown?.name) },
        { label: 'SVG', detail: '.svg', run: () => exportAs('svg', undefined, shown?.name) },
      ],
    };
    if (!l) {
      return caps.exports ? [whole, project] : [];
    }
    const file = fileName();
    const short = L.shortPath(l.path);
    const name = L.layerName(l.path);
    const items = [
      {
        label: 'Copy reference',
        detail: l.line !== null ? `${file}:${l.line}` : file,
        run: () => copy(L.reference(l, file), `Copied a reference to ${short}`),
      },
      { label: 'Copy name', detail: l.path, keepEnd: true, run: () => copy(l.path, `Copied the name of ${short}`) },
      { label: 'Copy ID', detail: L.shortId(l.id), run: () => copy(l.id, `Copied the ID of ${short}`) },
    ];
    if (caps.exports) {
      items.push(
        'separator',
        {
          label: `Export ${name} as`,
          submenu: [
            { label: 'PNG', detail: '.png', run: () => exportAs('png', l) },
            { label: 'JPEG', detail: '.jpg', run: () => exportAs('jpeg', l) },
            { label: 'SVG', detail: '.svg', run: () => exportAs('svg', l) },
          ],
        },
        whole,
        'separator',
        project,
      );
    }
    const screen = noteKinds().play && L.screenOf(map, l);
    if (screen) {
      items.push('separator', { label: 'Play from here', detail: L.shortPath(screen.path), run: () => startPlay(screen) });
    }
    const from = l.imported && /^(.*):(\d+)$/.exec(l.imported);
    if (caps.goToLine && from) {
      // Where an imported layer is written, in its own file.
      items.push('separator', {
        label: 'Go to line',
        detail: `${from[1].split(/[\\/]/).pop()}:${from[2]}`,
        run: () => vscode.postMessage({ type: 'reveal', line: Number(from[2]), source: from[1], focus: true }),
      });
    } else if (caps.goToLine && l.line !== null) {
      items.push('separator', {
        label: 'Go to line',
        detail: String(l.line),
        run: () => vscode.postMessage({ type: 'reveal', line: l.line, focus: true }),
      });
    }
    return items;
  }

  function copy(text, done) {
    vscode.postMessage({ type: 'copy', text, done });
  }

  /**
   * Ask the host to export layer `l` (an image), the page or board shown
   * (an image, named `title` or for the file), or the drawing (a project).
   */
  function exportAs(format, l, title) {
    vscode.postMessage({ type: 'export', format, node: l?.id, name: l ? L.layerName(l.path) : title || drawingStem() });
  }

  /** Open the menu for layer `l` (or the drawing) at viewport point (x, y). */
  function openContextMenu(l, x, y) {
    closeMenus();
    const head = l
      ? { title: L.shortPath(l.path), sub: l.imported ? `${l.kind} · ${l.imported.split(/[\\/]/).pop()}` : l.line !== null ? `${l.kind} · line ${l.line}` : l.kind, tip: l.path }
      : { title: fileName(), sub: 'The whole drawing' };
    const items = menuItems(l);
    if (items.length) {
      openMenu(items, x, y, head);
    }
  }

  /** Build a menu of `items` with its top left at (x, y), kept in the window. */
  function openMenu(items, x, y, head, beside, under) {
    const el = document.createElement('div');
    el.className = 'menu';
    el.setAttribute('role', 'menu');
    if (head) {
      const h = document.createElement('div');
      h.className = 'menu-head';
      const title = document.createElement('div');
      title.className = 'menu-title';
      title.textContent = head.title;
      title.title = head.tip || head.title;
      const sub = document.createElement('div');
      sub.className = 'menu-sub';
      sub.textContent = head.sub;
      h.append(title, sub);
      el.append(h, separator());
    }
    const level = menus.length;
    for (const item of items) {
      if (item === 'separator') {
        el.append(separator());
        continue;
      }
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'menu-item';
      b.tabIndex = -1;
      b.setAttribute('role', 'menuitem');
      if (item.checked !== undefined) {
        // A choice, as a picker lists them: a tick on the one shown.
        const tick = document.createElement('span');
        tick.className = 'ico menu-tick';
        tick.innerHTML = item.checked ? icon('check') : '';
        b.append(tick);
        b.setAttribute('role', 'menuitemradio');
        b.setAttribute('aria-checked', String(item.checked));
      }
      if (item.indent) {
        b.classList.add('indent');
      }
      const label = document.createElement('span');
      label.className = 'menu-label';
      label.textContent = item.label;
      b.append(label);
      if (item.detail) {
        const detail = document.createElement('span');
        detail.className = item.keepEnd ? 'menu-detail keep-end' : 'menu-detail';
        // Marked left to right, so that the right-to-left box that cuts a
        // long path at its start leaves its slashes where they are.
        detail.textContent = item.keepEnd ? `\u200e${item.detail}\u200e` : item.detail;
        b.title = item.detail;
        b.append(detail);
      }
      if (item.submenu) {
        b.setAttribute('aria-haspopup', 'menu');
        b.setAttribute('aria-expanded', 'false');
        const caret = document.createElement('span');
        caret.className = 'ico menu-caret';
        caret.innerHTML = icon('caret');
        b.append(caret);
      }
      b.addEventListener('mouseenter', () => {
        b.focus();
        if (item.submenu) {
          openSubmenu(b, item, level);
        } else {
          closeMenus(level + 1);
        }
      });
      b.addEventListener('click', () => {
        if (item.submenu) {
          openSubmenu(b, item, level)?.querySelector('.menu-item')?.focus();
          return;
        }
        closeMenus();
        item.run();
      });
      el.append(b);
    }
    menuRoot.append(el);
    menus.push(el);
    // Keep it in the window: flip to the other side of the point (or of
    // the item it opened from) when it doesn't fit.
    const r = el.getBoundingClientRect();
    const W = window.innerWidth;
    const H = window.innerHeight;
    let left = x;
    if (left + r.width > W - 4) {
      // Under a button: right edges level. Beside an item: on its other side.
      left = under ? under.right - r.width : beside ? beside.left - r.width + 4 : x - r.width;
    }
    let top = y;
    if (under && top + r.height > H - 4 && H - 4 - y >= 120) {
      // A long list under a button (a page's boards): it scrolls, and
      // stays clear of the button.
      el.style.maxHeight = `${H - 4 - y}px`;
      el.style.overflowY = 'auto';
    } else if (top + r.height > H - 4) {
      top = beside ? H - 4 - r.height : y - r.height;
    }
    el.style.left = `${Math.max(4, left)}px`;
    el.style.top = `${Math.max(4, top)}px`;
    return el;
  }

  function separator() {
    const s = document.createElement('div');
    s.className = 'menu-sep';
    s.setAttribute('role', 'separator');
    return s;
  }

  /** Open `item`'s submenu beside its button `b`, in menu `level`. */
  function openSubmenu(b, item, level) {
    if (b.getAttribute('aria-expanded') === 'true' && menus[level + 1]) {
      return menus[level + 1];
    }
    closeMenus(level + 1);
    for (const other of menus[level].querySelectorAll('[aria-expanded="true"]')) {
      other.setAttribute('aria-expanded', 'false');
    }
    b.setAttribute('aria-expanded', 'true');
    const r = b.getBoundingClientRect();
    // 4 into the parent, and up by the menu's padding, so its first item
    // lines up with the one it opened from.
    return openMenu(item.submenu, r.right, r.top - 4, undefined, r);
  }

  /** Close the menus from `level` on (all by default). */
  function closeMenus(level = 0) {
    const closing = menus.splice(level);
    for (const el of closing) {
      el.remove();
    }
    if (level > 0 && menus[level - 1]) {
      for (const b of menus[level - 1].querySelectorAll('[aria-expanded="true"]')) {
        b.setAttribute('aria-expanded', 'false');
      }
    }
    if (level === 0 && closing.length > 0) {
      menusClosedAt = performance.now();
      showHover(undefined);
    }
  }

  /** Arrows move through the menu, Right and Left open and close submenus. */
  function menuKey(e) {
    const active = document.activeElement;
    const level = menus.findIndex((m) => m.contains(active));
    const menu = menus[level >= 0 ? level : menus.length - 1];
    const items = [...menu.querySelectorAll('.menu-item')];
    const at = items.indexOf(/** @type {HTMLElement} */ (active));
    const move = (d) => items[(at + d + items.length) % items.length]?.focus();
    switch (e.key) {
      case 'ArrowDown':
        at < 0 ? items[0]?.focus() : move(1);
        break;
      case 'ArrowUp':
        at < 0 ? items[items.length - 1]?.focus() : move(-1);
        break;
      case 'ArrowRight':
        if (active?.getAttribute('aria-haspopup')) {
          /** @type {HTMLElement} */ (active).click();
        }
        break;
      case 'ArrowLeft':
        if (level > 0) {
          const opener = menus[level - 1].querySelector('[aria-expanded="true"]');
          closeMenus(level);
          /** @type {HTMLElement | null} */ (opener)?.focus();
        }
        break;
      case 'Escape':
        if (level > 0) {
          const opener = menus[level - 1].querySelector('[aria-expanded="true"]');
          closeMenus(level);
          /** @type {HTMLElement | null} */ (opener)?.focus();
        } else {
          closeMenus();
        }
        break;
      case 'Enter':
      case ' ':
        if (at >= 0) {
          /** @type {HTMLElement} */ (active).click();
        }
        break;
      case 'Tab':
        closeMenus();
        break;
      default:
        return;
    }
    e.preventDefault();
  }

  stage.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    const t = /** @type {Element} */ (e.target);
    if (t.closest('.overlay') || !image.naturalWidth || frame.hidden) {
      return;
    }
    const l = frame.contains(t) && !spaceDown ? layerForMenu(e) : undefined;
    showHover(l);
    // The menu's head names the layer: its tag would only cover the drawing.
    hoverTag.hidden = true;
    openContextMenu(l, e.clientX, e.clientY);
  });
  // A press outside the menus closes them (and does nothing else).
  window.addEventListener(
    'pointerdown',
    (e) => {
      if (menus.length > 0 && !menus.some((m) => m.contains(/** @type {Node} */ (e.target)))) {
        closeMenus();
        if (e.button === 0) {
          justPanned = true;
          setTimeout(() => (justPanned = false), 0);
        }
      }
    },
    true,
  );
  window.addEventListener('resize', () => closeMenus());
  stage.addEventListener('wheel', () => closeMenus(), { passive: true });

  // ---- Toasts ----------------------------------------------------------------

  /**
   * What the host says came of a copy or an export: `kind` is ok, error or
   * busy (`none` takes the toast away); `path` is a file it saved, which
   * it can show.
   */
  function showToast(m) {
    clearTimeout(toastTimer);
    const toast = $('toast');
    if (m.kind === 'none') {
      toast.hidden = true;
      return;
    }
    const iconEl = $('toast-icon');
    iconEl.innerHTML = icon({ ok: 'check', error: 'error', busy: 'spinner' }[m.kind] || 'info');
    iconEl.className = `ico ${{ ok: 'ok', error: 'danger', busy: 'spinning' }[m.kind] || 'info'}`;
    $('toast-text').textContent = m.text;
    toast.classList.toggle('failed', m.kind === 'error');
    const action = $('toast-action');
    if (m.action) {
      // The page's own: Undo after a token was written.
      action.hidden = false;
      action.textContent = m.action.label;
      action.onclick = () => {
        $('toast').hidden = true;
        m.action.run();
      };
    } else {
      action.hidden = !(m.path && caps.revealFile);
      action.textContent = 'Reveal';
      action.onclick = m.path ? () => vscode.postMessage({ type: 'revealFile', path: m.path }) : null;
    }
    toast.hidden = false;
    if (m.kind !== 'busy') {
      toastTimer = setTimeout(() => (toast.hidden = true), m.hold ?? (m.kind === 'error' ? 8000 : 4000));
    }
  }
  // Kept while the pointer is on it, so its button can be reached.
  $('toast').addEventListener('mouseenter', () => clearTimeout(toastTimer));
  $('toast').addEventListener('mouseleave', () => {
    if (!$('toast').hidden && !$('toast-icon').classList.contains('spinning')) {
      toastTimer = setTimeout(() => ($('toast').hidden = true), 2000);
    }
  });

  // A click elsewhere on the stage closes a note's card (one on the
  // drawing does too, in the frame's own handler); panning doesn't.
  stage.addEventListener('click', (e) => {
    if (openPin && !justPanned && !(/** @type {Element} */ (e.target).closest('.pin-spot'))) {
      closeNoteCard();
    }
  });

  // Escape closes a note's card (an open menu takes it first).
  window.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && openPin && menus.length === 0) {
      closeNoteCard();
    }
  });

  // ---- Tokens ----------------------------------------------------------------

  const drawerEl = $('tokens-drawer');
  // The drawer is over the canvas, not part of it: its pointer, wheel and
  // menu events don't pan, zoom or point at layers.
  for (const type of ['pointerdown', 'pointermove', 'wheel', 'click', 'dblclick', 'contextmenu', 'mousemove']) {
    drawerEl.addEventListener(type, (e) => e.stopPropagation());
  }
  const drawer = kakuTokens.mount(drawerEl, {
    post: (m) => vscode.postMessage(m),
    caps: () => caps,
    map: () => map,
    state: () => state,
    save,
    point: (layers) => {
      tokenLayers = layers;
      drawMarks();
    },
    toast: showToast,
    /** The name of the page shown. */
    page: () => {
      const i = targets.findIndex((t) => t.id === state.target);
      for (let j = i; j >= 0; j--) {
        if (targets[j].kind === 'page') {
          return targets[j].name;
        }
      }
      return targets.find((t) => t.kind === 'page')?.name;
    },
    /** Show the page called `name`. */
    showPage: (name) => {
      const t = targets.find((x) => x.kind === 'page' && x.name === name);
      if (t) {
        targetSelect.value = t.id;
        targetSelect.dispatchEvent(new Event('change'));
      }
    },
    /** Bring layer `l` into view, outlined as its line is. */
    showLayer: (l) => {
      if (!map || !image.naturalWidth) {
        return;
      }
      let b = boxOf(l);
      const room = { w: stage.clientWidth - drawerWidth(), h: stage.clientHeight };
      // Too small to see at this zoom: closer, up to actual size.
      if (Math.max(b.w, b.h) < 24 && view.factor < 1) {
        zoomTo(Math.min(1, view.factor * (48 / Math.max(b.w, b.h, 1))), room.w / 2, room.h / 2);
        b = boxOf(l);
      }
      moveTo({ ...view, x: room.w / 2 - (b.x + b.w / 2), y: room.h / 2 - (b.y + b.h / 2) });
      pick(l);
      drawMarks();
    },
    /** Show the drawing in theme `path`. */
    showTheme: (path) => {
      save({ theme: path });
      drawThemes();
      vscode.postMessage({ type: 'theme', name: path });
    },
    opened: (open) => {
      body.classList.toggle('drawer-open', open);
      if (zoom === 'fit') {
        layout();
      }
      $('tokens').setAttribute('aria-pressed', String(open));
      vscode.postMessage({ type: 'tokensOpen', open });
    },
    available: (has) => {
      const button = $('tokens');
      const was = !button.hidden;
      button.hidden = !has;
      if (!has && drawer?.isOpen()) {
        drawer.close();
        // Still wanted when tokens come back.
        save({ tokens: true });
      } else if (has && !was && state.tokens && !drawer.isOpen()) {
        drawer.open();
      }
    },
  });
  $('tokens').addEventListener('click', () => drawer.toggle());
  window.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && menus.length === 0 && !openPin && !play && drawer.isOpen() && !e.defaultPrevented) {
      if (drawerEl.contains(/** @type {Node} */ (e.target)) || !typing(e)) {
        drawer.escape();
      }
    }
  });

  // A fitted drawing follows the stage's size; one the user zoomed or
  // panned stays where it is, kept partly on screen.
  new ResizeObserver(() => {
    if (play) {
      drawPlay();
    }
    if (zoom === 'fit') {
      layout();
    } else if (image.naturalWidth) {
      apply();
    }
  }).observe(stage);

  // What was shown before a reload, for a preview editor to pick up again.
  vscode.postMessage({ type: 'ready', saved: { target: state.target, theme: state.theme } });
})();

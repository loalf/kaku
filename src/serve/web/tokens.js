// The Tokens drawer (design/tokens-drawer.kaku): the drawing's design
// tokens by type, their values in the theme shown, where each is written,
// and an editor for each kind of value. While a value is dragged or typed
// the preview renders with it (the host's `tryTokens`), and when it is let
// go it is written (`setToken`): one line of the source changes.
//
// The first half is plain functions, required by the unit tests; the
// second builds the drawer, and only runs in the page (preview.js mounts it).
(function (exports) {
  // ---- What the drawer shows ------------------------------------------------

  /** Each type's section title, in the format's order (`kaku token` lists the types). */
  const LABELS = {
    color: 'Colour',
    typography: 'Typography',
    'font-family': 'Font family',
    'font-weight': 'Font weight',
    'font-size': 'Font size',
    'letter-spacing': 'Letter spacing',
    'border-radius': 'Radius',
    spacing: 'Spacing',
    sizing: 'Sizing',
    dimension: 'Dimension',
    'stroke-width': 'Stroke width',
    opacity: 'Opacity',
    rotation: 'Rotation',
    number: 'Number',
    'text-case': 'Text case',
    'text-decoration': 'Text decoration',
  };
  /** Sections first by colour and type, then the rest in the format's order. */
  const FIRST = ['color', 'typography', 'font-family'];

  /**
   * The tokens in sections by type: `[{type, label, tokens}]`, colour,
   * typography and font family first, then the format's order; tokens in
   * the order they are written.
   */
  function sections(list) {
    const order = [...FIRST, ...(list.types || Object.keys(LABELS)).filter((t) => !FIRST.includes(t))];
    const out = [];
    for (const type of order) {
      const tokens = list.tokens.filter((t) => t.type === type);
      if (tokens.length > 0) {
        out.push({ type, label: LABELS[type] || type, tokens });
      }
    }
    // A type this page doesn't know yet still shows.
    for (const t of list.tokens) {
      if (!order.includes(t.type) && !out.some((s) => s.type === t.type)) {
        out.push({ type: t.type, label: LABELS[t.type] || t.type, tokens: list.tokens.filter((u) => u.type === t.type) });
      }
    }
    return out;
  }

  /** Whether a token matches the filter: by name, or by value (so #E3 or 12 finds tokens too). */
  function matches(token, query) {
    const q = query.trim().toLowerCase();
    if (!q) {
      return true;
    }
    if (token.name.toLowerCase().includes(q)) {
      return true;
    }
    const texts = [summary(token), ...token.defs.map((d) => written(d.value))];
    return texts.some((t) => t.toLowerCase().includes(q));
  }

  /** A number as kaku writes it: no trailing zeros, at most 3 decimals. */
  function fmt(n) {
    if (typeof n !== 'number' || !Number.isFinite(n)) {
      return String(n);
    }
    return String(Math.round(n * 1000) / 1000);
  }

  /** A written value as text: typography's parts as `key=value`. */
  function written(v) {
    if (v && typeof v === 'object') {
      return Object.entries(v)
        .map(([k, x]) => `${k}=${x}`)
        .join(' ');
    }
    return v === undefined || v === null ? '' : String(v);
  }

  /** A typography value in one line: `Inter 15/1.3 · 500 · +0.8`. */
  function typoLine(t) {
    if (!t || typeof t !== 'object') {
      return '';
    }
    let line = `${t.font ?? '?'} ${t.size !== undefined ? fmt(t.size) : '?'}`;
    if (t.lh !== undefined) {
      line += `/${fmt(t.lh)}`;
    }
    const parts = [line];
    if (t.weight !== undefined) {
      parts.push(String(t.weight));
    }
    if (t.ls !== undefined && Number(t.ls) !== 0) {
      parts.push(Number(t.ls) > 0 ? `+${fmt(Number(t.ls))}` : `−${fmt(-Number(t.ls))}`);
    }
    if (t.case && t.case !== 'none') {
      parts.push(t.case);
    }
    if (t.decoration && t.decoration !== 'none') {
      parts.push(t.decoration);
    }
    return parts.join(' · ');
  }

  /** The written value when it is a reference, `{name}`, and the name in it. */
  function referenceIn(v) {
    const m = typeof v === 'string' ? /^\s*\{([^{}]+)\}\s*$/.exec(v) : null;
    return m ? m[1] : undefined;
  }

  /**
   * What a token's row shows on the right: a reference as written, so an
   * alias reads as one; otherwise its value in the theme shown.
   */
  function summary(token, value = token.value) {
    if (token.defs.length === 1 && referenceIn(token.defs[0].value)) {
      return token.defs[0].value.trim();
    }
    if (value === null || value === undefined) {
      return token.error ? 'error' : '';
    }
    if (token.class === 'typography') {
      return typoLine(value);
    }
    if (token.type === 'opacity' && typeof value === 'number') {
      return value <= 1 ? `${fmt(value * 100)}%` : `${fmt(value)}%`;
    }
    if (token.type === 'rotation' && typeof value === 'number') {
      return `${fmt(value)}°`;
    }
    return typeof value === 'number' ? fmt(value) : String(value);
  }

  /** The theme a split swatch compares with: the first not shown. */
  function otherTheme(list) {
    return (list.themes || []).find((t) => !(list.shown || []).includes(t));
  }

  /** A theme's short name: `Mode/Dark` → Dark. */
  function themeName(path) {
    return String(path).split('/').pop();
  }

  /** The line under the filter: which theme the values are in. */
  function themeNote(list) {
    const shown = (list.shown || []).map(themeName);
    if (shown.length === 0) {
      return undefined;
    }
    const other = otherTheme(list);
    return other
      ? `Values in ${shown.join(', ')}; a split swatch differs in ${themeName(other)}.`
      : `Values in ${shown.join(', ')}.`;
  }

  /**
   * The lines a token can be edited on: each definition, the one that
   * gives the value in the theme shown first, labelled by the themes it
   * applies in (else its set).
   */
  function fields(token, shown = []) {
    const out = token.defs.map((d) => {
      const themes = (d.themes || []).map(themeName);
      return { def: d, label: themes.length > 0 ? themes.join(', ') : d.set, shown: (d.themes || []).some((t) => shown.includes(t)) };
    });
    out.sort((a, b) => Number(b.shown) - Number(a.shown));
    return out;
  }

  /** An override or edit, as kaku takes it: `SET:NAME[/PART]=VALUE`. */
  function spec(set, name, part, value) {
    return `${set ? `${set}:` : ''}${name}${part ? `/${part}` : ''}=${value}`;
  }

  /**
   * The layers on the page that use `name`, or a token that refers to it
   * (an alias's layers count for the token it stands for).
   */
  function users(map, list, name) {
    if (!map || !map.layers) {
      return [];
    }
    const names = new Set([name]);
    // Tokens that refer to it, and those that refer to them.
    let grew = true;
    while (grew) {
      grew = false;
      for (const t of list.tokens) {
        if (!names.has(t.name) && (t.refs || []).some((r) => names.has(r))) {
          names.add(t.name);
          grew = true;
        }
      }
    }
    return map.layers.filter((l) => (l.tokens || []).some((t) => names.has(t)));
  }

  /** The tokens that refer to `name`. */
  function referrers(list, name) {
    return list.tokens.filter((t) => (t.refs || []).includes(name)).map((t) => t.name);
  }

  // ---- Colour ----------------------------------------------------------------

  /** `#RGB`, `#RGBA`, `#RRGGBB` or `#RRGGBBAA` as `{hex: '#RRGGBB', alpha}`, else undefined. */
  function parseHex(s) {
    const m = /^#?([0-9a-f]{3,8})$/i.exec(String(s).trim());
    if (!m || ![3, 4, 6, 8].includes(m[1].length)) {
      return undefined;
    }
    let h = m[1];
    if (h.length <= 4) {
      h = [...h].map((c) => c + c).join('');
    }
    const alpha = h.length === 8 ? parseInt(h.slice(6), 16) / 255 : 1;
    return { hex: `#${h.slice(0, 6).toUpperCase()}`, alpha };
  }

  /** `#RRGGBB` and an alpha as kaku writes them: `#RRGGBBAA` only when see-through. */
  function hexWithAlpha(hex, alpha) {
    if (alpha >= 1) {
      return hex.toUpperCase();
    }
    const a = Math.round(Math.max(0, alpha) * 255)
      .toString(16)
      .padStart(2, '0');
    return `${hex}${a}`.toUpperCase();
  }

  function rgb(hex) {
    const n = parseInt(hex.slice(1, 7), 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  }

  function toHex(r, g, b) {
    return `#${[r, g, b].map((c) => Math.round(Math.min(255, Math.max(0, c))).toString(16).padStart(2, '0')).join('')}`.toUpperCase();
  }

  /** `#RRGGBB` as hue (0–360), saturation and value (0–1). */
  function hexToHsv(hex) {
    const [r, g, b] = rgb(hex).map((c) => c / 255);
    const max = Math.max(r, g, b);
    const d = max - Math.min(r, g, b);
    let h = 0;
    if (d > 0) {
      if (max === r) {
        h = ((g - b) / d) % 6;
      } else if (max === g) {
        h = (b - r) / d + 2;
      } else {
        h = (r - g) / d + 4;
      }
    }
    return { h: (h * 60 + 360) % 360, s: max === 0 ? 0 : d / max, v: max };
  }

  function hsvToHex(h, s, v) {
    const f = (n) => {
      const k = (n + h / 60) % 6;
      return v - v * s * Math.max(0, Math.min(k, 4 - k, 1));
    };
    return toHex(f(5) * 255, f(3) * 255, f(1) * 255);
  }

  /** The contrast ratio of two colours, 1–21 (WCAG). */
  function contrast(a, b) {
    const lum = (hex) => {
      const [r, g, bl] = rgb(hex).map((c) => {
        const s = c / 255;
        return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r + 0.7152 * g + 0.0722 * bl;
    };
    const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
    return (x + 0.05) / (y + 0.05);
  }

  // ---- Numbers ---------------------------------------------------------------

  /**
   * What a typed number becomes: a number, or maths on the current value
   * (`+4`, `-2`, `*1.5`, `/2`). Undefined when it is neither (a reference
   * or an expression, which is written as typed).
   */
  function typedNumber(text, current) {
    const t = String(text).trim().replace(/−/g, '-');
    const op = /^([+*/x×]|-(?=\s))\s*(-?\d*\.?\d+)$/.exec(t);
    if (op && typeof current === 'number') {
      const n = Number(op[2]);
      switch (op[1]) {
        case '+':
          return current + n;
        case '-':
          return current - n;
        case '/':
          return n === 0 ? undefined : current / n;
        default:
          return current * n;
      }
    }
    if (/^[+]\s*\d/.test(t) && typeof current === 'number') {
      return current + Number(t.slice(1));
    }
    return /^-?\d*\.?\d+$/.test(t) ? Number(t) : undefined;
  }

  /** ↑↓'s step: 1, 10 with ⇧, 0.1 with ⌥. */
  function step(e) {
    return e.shiftKey ? 10 : e.altKey ? 0.1 : 1;
  }

  /** Spacing and sizes snap to the 4 px grid, unless ⌥ is held. */
  function snap(n, free, to = 4) {
    return free ? Math.round(n * 10) / 10 : Math.round(n / to) * to;
  }

  /**
   * A quick check of a value before the preview tries it, so a half-typed
   * one doesn't flash a compile error: undefined when it may be tried.
   * kaku checks it fully when it is written.
   */
  function quickCheck(cls, type, text) {
    const t = String(text).trim();
    if (t === '') {
      return 'Give a value.';
    }
    if (/\{[^}]*$/.test(t)) {
      return 'A reference ends with }.';
    }
    if (/\{/.test(t)) {
      return undefined;
    }
    switch (cls) {
      case 'color':
        return parseHex(t) && t.startsWith('#') ? undefined : 'Not a colour: give #RGB, #RRGGBB or #RRGGBBAA, or a token such as {color.line}.';
      case 'number':
        return /^[-+*/().\d\s]+$/.test(t) && /\d/.test(t) ? undefined : `Not a number.`;
      case 'font-weight':
        return /^([1-9]00|thin|extra-?light|light|regular|normal|medium|semi-?bold|bold|extra-?bold|black)$/i.test(t)
          ? undefined
          : 'A weight is 100 to 900, or a name such as bold.';
      case 'text-case':
        return ['none', 'uppercase', 'lowercase', 'capitalize'].includes(t) ? undefined : 'none, uppercase, lowercase or capitalize.';
      default:
        return undefined;
    }
  }

  // ---- Fonts --------------------------------------------------------------------

  /** The kinds a Google family is filtered by: Handwriting goes with Display. */
  const FONT_KINDS = [
    ['all', 'All'],
    ['sans', 'Sans'],
    ['serif', 'Serif'],
    ['display', 'Display'],
    ['mono', 'Mono'],
  ];

  function fontKind(category) {
    return (
      { 'Sans Serif': 'sans', Serif: 'serif', Display: 'display', Handwriting: 'display', Monospace: 'mono' }[category] || 'display'
    );
  }

  function sameFamily(a, b) {
    return String(a).toLowerCase() === String(b).toLowerCase();
  }

  /**
   * Where kaku takes `family` from, in its own order: a fonts folder,
   * Google Fonts (or kaku's cache of it), this computer; else 'missing'.
   * Undefined until the list has come.
   */
  function fontSource(fonts, family) {
    if (!fonts || !family) {
      return undefined;
    }
    if (fonts.folders.some((f) => f.families.some((x) => sameFamily(x.family, family)))) {
      return 'folder';
    }
    if ((fonts.google.families || []).some((x) => sameFamily(x.family, family)) || fonts.cached.some((x) => sameFamily(x, family))) {
      return 'google';
    }
    if (fonts.system.some((x) => sameFamily(x.family, family))) {
      return 'system';
    }
    return 'missing';
  }

  /**
   * The picker's groups, in kaku's order, each font in the first that has
   * it: those the drawing uses (`used`), the fonts folders, Google Fonts
   * (of `kind`), this computer. Rows match `query` in their name.
   * Each row: {family, weights, source, category?}.
   */
  function fontGroups(fonts, used, query, kind) {
    const q = String(query || '')
      .trim()
      .toLowerCase();
    const hit = (family) => !q || family.toLowerCase().includes(q);
    const seen = new Set();
    const take = (family) => {
      const k = family.toLowerCase();
      if (seen.has(k)) {
        return false;
      }
      seen.add(k);
      return true;
    };
    const google = fonts.google.families || fonts.cached.map((family) => ({ family, weights: [] }));
    const find = (family) =>
      fonts.folders.flatMap((f) => f.families).find((x) => sameFamily(x.family, family)) ||
      google.find((x) => sameFamily(x.family, family)) ||
      fonts.system.find((x) => sameFamily(x.family, family));
    const groups = [];
    const drawing = [];
    for (const family of used) {
      if (hit(family) && take(family)) {
        const found = find(family);
        drawing.push({ family: found?.family || family, weights: found?.weights || [], source: fontSource(fonts, family) });
      }
    }
    groups.push({ id: 'drawing', label: 'In this drawing', rows: drawing });
    for (const folder of fonts.folders) {
      const rows = folder.families.filter((x) => hit(x.family) && take(x.family)).map((x) => ({ ...x, source: 'folder' }));
      groups.push({ id: `folder:${folder.dir}`, label: `Fonts folder · ${folderName(folder.dir)}`, rows });
    }
    const googleRows = google
      .filter((x) => (kind === 'all' || !kind || !x.category || fontKind(x.category) === kind) && hit(x.family) && take(x.family))
      .map((x) => ({ ...x, source: 'google' }));
    const kindLabel = FONT_KINDS.find(([k]) => k === kind && k !== 'all')?.[1].toLowerCase();
    groups.push({
      id: 'google',
      label: fonts.google.families
        ? `Google Fonts · ${googleRows.length.toLocaleString('en')}${kindLabel ? ` ${kindLabel}` : ''}`
        : 'Google Fonts · downloaded',
      rows: googleRows,
    });
    const system = fonts.system.filter((x) => hit(x.family) && take(x.family)).map((x) => ({ ...x, source: 'system' }));
    groups.push({ id: 'system', label: 'On this computer only', rows: system });
    return groups.filter((g) => g.rows.length > 0 || g.id === 'google');
  }

  /** The last part of a folder's path, with a slash: `fonts/`. */
  function folderName(dir) {
    const parts = String(dir).split(/[\\/]/).filter(Boolean);
    return `${parts[parts.length - 1] || dir}/`;
  }

  /** How many fonts the search field searches, for its placeholder. */
  function fontCount(fonts) {
    const all = new Set();
    for (const f of fonts.folders) {
      for (const x of f.families) {
        all.add(x.family.toLowerCase());
      }
    }
    for (const x of fonts.google.families || fonts.cached.map((family) => ({ family }))) {
      all.add(x.family.toLowerCase());
    }
    for (const x of fonts.system) {
      all.add(x.family.toLowerCase());
    }
    return all.size;
  }

  exports.fontKind = fontKind;
  exports.fontSource = fontSource;
  exports.fontGroups = fontGroups;
  exports.fontCount = fontCount;
  exports.sections = sections;
  exports.matches = matches;
  exports.summary = summary;
  exports.typoLine = typoLine;
  exports.themeNote = themeNote;
  exports.otherTheme = otherTheme;
  exports.fields = fields;
  exports.spec = spec;
  exports.users = users;
  exports.referrers = referrers;
  exports.referenceIn = referenceIn;
  exports.parseHex = parseHex;
  exports.hexWithAlpha = hexWithAlpha;
  exports.hexToHsv = hexToHsv;
  exports.hsvToHex = hsvToHex;
  exports.contrast = contrast;
  exports.typedNumber = typedNumber;
  exports.snap = snap;
  exports.quickCheck = quickCheck;
  exports.fmt = fmt;
  exports.written = written;

  if (typeof document === 'undefined') {
    return;
  }

  // ---- The drawer --------------------------------------------------------------

  const ICONS = {
    search: '<circle cx="7" cy="7" r="4"/><path d="m10 10 3.5 3.5"/>',
    close: '<path d="m4 4 8 8M12 4l-8 8"/>',
    radius: '<path d="M3 13V8a5 5 0 0 1 5-5h5"/>',
    spacing: '<path d="M2.5 4v8M13.5 4v8"/><path d="M5 8h6" stroke-width="2.5"/>',
    sizing: '<path d="M2.5 8h11M4.5 6 2.5 8l2 2M11.5 6l2 2-2 2"/>',
    stroke: '<path d="M2.5 8h11" stroke-width="2"/>',
    rotation: '<path d="M13 8a5 5 0 1 1-1.5-3.6"/><path d="M13 2.8v2.6h-2.6"/>',
    number: '<path d="M6 2.5 5 13.5M11 2.5l-1 11M3 6h10.5M2.5 10H13"/>',
    info: '<circle cx="8" cy="8" r="6"/><path d="M8 7.2v3.8"/><circle cx="8" cy="5" r=".8" fill="currentColor" stroke="none"/>',
    eyedropper: '<path d="m9.5 4 2.5 2.5M3 13l1-3 6-6 2 2-6 6z"/><path d="M11 2.5a1.4 1.4 0 0 1 2.5 2.5l-1 1-2.5-2.5z"/>',
    up: '<path d="M5 6.5 8 3.5l3 3"/>',
    down: '<path d="M5 9.5 8 12.5l3-3"/>',
  };
  const GLYPHS = { typography: 'Aa', 'font-family': 'Ag', 'font-weight': 'Aa', 'font-size': 'Tt', 'letter-spacing': 'VA', 'text-case': 'Aa', 'text-decoration': 'U' };
  const ICON_OF = {
    'border-radius': 'radius',
    spacing: 'spacing',
    sizing: 'sizing',
    dimension: 'sizing',
    'stroke-width': 'stroke',
    rotation: 'rotation',
    number: 'number',
  };

  function svg(name) {
    return `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[name]}</svg>`;
  }

  /** `el('div.a.b', {attrs}, ...children)`: a small hyperscript. */
  function el(tag, attrs, ...children) {
    const [name, ...classes] = tag.split('.');
    const e = document.createElement(name);
    if (classes.length > 0) {
      e.className = classes.join(' ');
    }
    for (const [k, v] of Object.entries(attrs || {})) {
      if (v === undefined || v === null || v === false) {
        continue;
      }
      if (k === 'onhover') {
        // A preview on pointing: after a real move over it, not when a
        // redraw puts it under a pointer that stayed still.
        let armed = false;
        e.addEventListener('pointermove', () => {
          if (!armed) {
            armed = true;
            v();
          }
        });
        e.addEventListener('pointerleave', () => {
          if (armed) {
            armed = false;
            attrs.onunhover?.();
          }
        });
      } else if (k === 'onunhover') {
        continue;
      } else if (k.startsWith('on')) {
        e.addEventListener(k.slice(2), v);
      } else if (k === 'html') {
        e.innerHTML = v;
      } else if (k === 'style') {
        Object.assign(e.style, v);
      } else {
        e.setAttribute(k, v === true ? '' : v);
      }
    }
    for (const c of children.flat()) {
      if (c !== undefined && c !== null && c !== false) {
        e.append(c);
      }
    }
    return e;
  }

  /**
   * Build the drawer in `root`. `ctx` is preview.js's side:
   *   post(message)        to the host
   *   caps()               what the host can do ({goToLine, editTokens})
   *   map()                the layer map of the picture shown
   *   point(layers, kept)  outline those layers on the canvas (none: [])
   *   toast({kind, text, action})
   *   save(patch), state() the page's remembered state
   *   opened(open)         the drawer opened or closed
   */
  function mount(root, ctx) {
    /** The last list from the host, and the drawing's file name. */
    let list;
    let fileName = '';
    let query = '';
    /** The token whose details are open, by name. */
    let openName = ctx.state().tokenOpen;
    /** Sections folded, by type. */
    const folded = new Set(ctx.state().tokensFolded || []);
    /** Values being tried, not written: spec key (set:name/part) → value. */
    const trying = new Map();
    /** Field errors, by spec key. */
    const errors = new Map();
    /** What was typed in a field, valid or not, until it is written or put back. */
    const drafts = new Map();
    let tryTimer;
    /** Whether an editor has the pointer down: the list isn't redrawn under it. */
    let dragging = false;
    /** A list that came while dragging, drawn when the drag ends. */
    let deferred;

    /** What the host found: undefined until asked and answered. */
    let fonts;
    let fontsAsked = false;
    let fontQuery = '';
    let fontKindShown = 'all';
    let fontScroll = 0;
    /** Rows shown per group, past the first: "Show more" adds to it. */
    const fontShown = new Map();
    /** Fonts loaded for the rows, by family in lower case: {name} once loaded, {failed}, or {waiting: Set of elements}. */
    const faces = new Map();
    const sampleQueue = [];
    let sampling = 0;
    let faceCount = 0;
    /** Whether the font tried came from the keyboard: leaving the list puts it back. */
    let fontKeyTried = false;
    const FONT_ROWS = 60;

    const count = el('span.drawer-count');
    const filter = el('input.drawer-filter-input', {
      type: 'search',
      placeholder: 'Filter by name or value',
      'aria-label': 'Filter tokens by name or value',
      spellcheck: 'false',
    });
    const note = el('div.drawer-note');
    const body = el('div.drawer-body', { role: 'tree', 'aria-label': 'Design tokens' });
    root.append(
      el(
        'div.drawer-head',
        {},
        el('div.drawer-title', {}, el('span', {}, 'Tokens'), count),
        el('button.icon-button', { title: 'Close (Esc)', 'aria-label': 'Close the tokens', html: svg('close'), onclick: () => close() }),
      ),
      el('label.drawer-filter', {}, el('span.ico', { html: svg('search') }), filter),
      note,
      body,
    );
    filter.addEventListener('input', () => {
      query = filter.value;
      draw();
    });
    filter.addEventListener('keydown', (e) => {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        rows()[0]?.focus();
      } else if (e.key === 'Escape' && filter.value) {
        e.stopPropagation();
        filter.value = '';
        query = '';
        draw();
      }
    });

    function isOpen() {
      return !root.hidden;
    }

    function open() {
      root.hidden = false;
      ctx.save({ tokens: true });
      ctx.opened(true);
      draw();
      pointAt(openName, true);
    }

    function close() {
      if (!isOpen()) {
        return;
      }
      cancelTrying();
      root.hidden = true;
      ctx.save({ tokens: false });
      ctx.opened(false);
      ctx.point([], false);
    }

    function editable() {
      return !!ctx.caps().editTokens;
    }

    function token(name) {
      return list?.tokens.find((t) => t.name === name);
    }

    function rows() {
      return [...body.querySelectorAll('.token-row')];
    }

    // ---- Pointing at a token outlines its layers -----------------------------

    function pointAt(name, kept) {
      const t = name && list && token(name);
      ctx.point(t ? users(ctx.map(), list, name) : [], kept);
    }

    // ---- Trying and writing values ------------------------------------------

    function key(set, name, part) {
      return `${set}:${name}${part ? `/${part}` : ''}`;
    }

    /** Render with the values being tried, at most once a frame. */
    function sendTrying() {
      clearTimeout(tryTimer);
      tryTimer = setTimeout(() => {
        const tokens = [];
        for (const [k, v] of trying) {
          tokens.push(`${k}=${v}`);
        }
        ctx.post({ type: 'tryTokens', tokens });
      }, 16);
    }

    /** Try `value` for a field: on the canvas only, if it passes the quick check. */
    function tryValue(t, set, part, value) {
      const k = key(set, t.name, part);
      drafts.set(k, value);
      const cls = part ? partClass(part) : t.class;
      const problem = quickCheck(cls, t.type, value);
      if (problem) {
        errors.set(k, problem);
        trying.delete(k);
      } else {
        errors.delete(k);
        trying.set(k, value);
      }
      sendTrying();
      refreshRow(t);
      return problem;
    }

    /** Forget what was tried in a field: the written value shows again. */
    function untry(t, set, part) {
      const k = key(set, t.name, part);
      trying.delete(k);
      drafts.delete(k);
      errors.delete(k);
      sendTrying();
      refreshRow(t);
    }

    /** The row's mark and value follow what is tried, without redrawing the list under a drag. */
    function refreshRow(t) {
      const row = body.querySelector(`[data-key="row:${CSS.escape(t.name)}"]`);
      if (!row) {
        return;
      }
      row.firstChild.replaceWith(mark(t));
      const value = shownValue(t);
      const text = row.querySelector(t.class === 'typography' ? '.token-typo' : '.token-value');
      if (text && !t.error) {
        text.textContent = summary(t, value);
      }
    }

    function cancelTrying() {
      drafts.clear();
      if (trying.size > 0 || errors.size > 0) {
        trying.clear();
        errors.clear();
        sendTrying();
      }
    }

    /** Write `value` for a field, when it differs from what is written. */
    function write(t, def, part, value) {
      const k = key(def.set, t.name, part);
      const before = part ? def.value?.[part] : def.value;
      const problem = quickCheck(part ? partClass(part) : t.class, t.type, value);
      if (problem) {
        errors.set(k, problem);
        draw();
        return;
      }
      if (String(value).trim() === String(before ?? '').trim()) {
        untry(t, def.set, part);
        return;
      }
      errors.delete(k);
      ctx.post({ type: 'setToken', token: spec(def.set, t.name, part, value), undo: before === undefined ? undefined : spec(def.set, t.name, part, before), label: `${t.name}${part ? ` ${PART_LABELS[part].toLowerCase()}` : ''}` });
    }

    /** The host's answer to a write. */
    function onWritten(m) {
      const k = m.token.split('=')[0];
      if (m.ok) {
        trying.delete(k);
        drafts.delete(k);
        errors.delete(k);
        // The new list comes with the redraw; until then, keep showing the value.
        ctx.toast({
          kind: 'ok',
          text: m.text || `Changed ${m.label}`,
          action: m.undo ? { label: 'Undo', run: () => ctx.post({ type: 'setToken', token: m.undo, label: m.label, isUndo: true }) } : undefined,
        });
      } else {
        trying.delete(k);
        errors.set(k, m.text || 'kaku could not write this value.');
        draw();
      }
      sendTrying();
    }

    // ---- Drawing ---------------------------------------------------------------

    /** Whether the drawer is in use: a drag, or a field being typed in. Lists wait for it. */
    function busy() {
      const a = document.activeElement;
      return (
        dragging ||
        (a instanceof HTMLInputElement && (a.classList.contains('field-input') || a.classList.contains('font-search-input')) && root.contains(a))
      );
    }

    function take(m) {
      fileName = m.file || fileName;
      if (busy()) {
        deferred = m;
        return;
      }
      list = m.list || undefined;
      ctx.available(!!list && list.tokens.length > 0);
      // Values written since: those tried are now the file's.
      for (const [k, v] of [...trying]) {
        const [setName, rest] = splitKey(k);
        const [name, part] = rest.split('/');
        const def = token(name)?.defs.find((d) => d.set === setName);
        const now = def && (part ? def.value?.[part] : def.value);
        if (now !== undefined && String(now) === String(v)) {
          trying.delete(k);
          drafts.delete(k);
        }
      }
      if (isOpen()) {
        draw();
      }
    }

    function takeDeferred() {
      if (deferred && !busy()) {
        const m = deferred;
        deferred = undefined;
        take(m);
      }
    }
    // A field let go of: the list that waited for it.
    root.addEventListener('focusout', () => setTimeout(takeDeferred, 0));

    function splitKey(k) {
      const i = k.indexOf(':');
      return [k.slice(0, i), k.slice(i + 1)];
    }

    function draw() {
      if (!isOpen()) {
        return;
      }
      const focusedKey = document.activeElement?.dataset?.key;
      const scroll = body.scrollTop;
      body.replaceChildren();
      if (!list) {
        count.textContent = '';
        note.hidden = true;
        body.append(el('div.drawer-empty', {}, 'Reading the tokens…'));
        return;
      }
      count.textContent = String(list.tokens.length);
      const themeText = themeNote(list);
      note.hidden = !themeText;
      if (themeText) {
        note.replaceChildren(el('span.swatch.split.small', {}, el('i', { style: { background: 'var(--vscode-foreground)' } }), el('i')), themeText);
      }
      if (list.tokens.length === 0) {
        body.append(el('div.drawer-empty', {}, 'This drawing has no tokens.'));
        return;
      }
      let hidden = 0;
      for (const s of sections(list)) {
        const shown = s.tokens.filter((t) => matches(t, query));
        hidden += s.tokens.length - shown.length;
        if (query && shown.length === 0) {
          continue;
        }
        const isFolded = !query && folded.has(s.type) && !s.tokens.some((t) => t.name === openName);
        const head = el(
          'button.section-head',
          {
            'aria-expanded': String(!isFolded),
            onclick: () => {
              if (folded.has(s.type)) {
                folded.delete(s.type);
              } else {
                folded.add(s.type);
                if (s.tokens.some((t) => t.name === openName)) {
                  openName = undefined;
                }
              }
              ctx.save({ tokensFolded: [...folded], tokenOpen: openName });
              draw();
            },
          },
          el('span.ico.caret', { html: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="${isFolded ? 'M6.5 4.5 10 8l-3.5 3.5' : 'M4.5 6.5 8 10l3.5-3.5'}"/></svg>` }),
          el('span.section-label', {}, s.label),
          el('span.section-count', {}, query ? `${shown.length} of ${s.tokens.length}` : String(s.tokens.length)),
        );
        body.append(head);
        if (isFolded) {
          continue;
        }
        for (const t of shown) {
          body.append(row(t));
        }
      }
      if (query && hidden > 0) {
        body.append(
          el(
            'div.drawer-hidden',
            {},
            `${hidden} more don't match. `,
            el('button.link-button', { onclick: () => ((filter.value = ''), (query = ''), draw(), filter.focus()) }, 'Clear the filter'),
          ),
        );
      }
      body.scrollTop = scroll;
      if (focusedKey) {
        body.querySelector(`[data-key="${CSS.escape(focusedKey)}"]`)?.focus();
      }
    }

    /** The value a token shows: what is being tried for its shown field, else the theme's. */
    function shownValue(t) {
      const f = fields(t, list.shown)[0];
      if (!f) {
        return t.value;
      }
      if (t.class === 'typography') {
        const v = { ...(t.value || {}) };
        for (const part of Object.keys(PART_LABELS)) {
          const tried = trying.get(key(f.def.set, t.name, part));
          if (tried !== undefined) {
            v[part] = PART_NUMERIC[part] ? Number(tried) : tried;
          }
        }
        return v;
      }
      const tried = trying.get(key(f.def.set, t.name));
      if (tried === undefined) {
        return t.value;
      }
      if (t.class === 'number') {
        const n = Number(tried);
        return Number.isFinite(n) ? n : t.value;
      }
      return tried;
    }

    function mark(t) {
      const value = shownValue(t);
      if (t.class === 'color') {
        const other = otherTheme(list);
        const b = other ? t.values?.[other] : undefined;
        const a = typeof value === 'string' ? value : null;
        return el(
          `span.swatch${t.varies && b ? '.split' : ''}`,
          {},
          el('i', { style: { background: a ? cssColor(a) : 'transparent' } }),
          t.varies && b ? el('i', { style: { background: cssColor(b) } }) : null,
        );
      }
      if (t.type === 'opacity') {
        const n = typeof value === 'number' ? (value <= 1 ? value : value / 100) : 1;
        return el('span.swatch.checker', {}, el('i', { style: { background: 'var(--vscode-foreground)', opacity: String(n) } }));
      }
      if (GLYPHS[t.type]) {
        const style = {};
        if (t.class === 'typography' && value) {
          style.fontFamily = cssFont(value.font);
          style.fontWeight = String(value.weight ?? '');
        } else if (t.type === 'font-family' && typeof value === 'string') {
          style.fontFamily = cssFont(value);
        } else if (t.type === 'font-weight') {
          style.fontWeight = String(value ?? '');
        }
        return el(`span.glyph${t.class === 'typography' ? '.boxed' : ''}`, { style }, GLYPHS[t.type]);
      }
      return el('span.ico.token-ico', { html: svg(ICON_OF[t.type] || 'number') });
    }

    function row(t) {
      const isOpen = t.name === openName;
      const value = shownValue(t);
      const typo = t.class === 'typography';
      const head = el(
        'button.token-row',
        {
          'data-key': `row:${t.name}`,
          'aria-expanded': String(isOpen),
          title: t.error || undefined,
          onclick: () => {
            openName = isOpen ? undefined : t.name;
            if (!openName) {
              cancelTrying();
            }
            ctx.save({ tokenOpen: openName });
            draw();
            pointAt(openName, true);
          },
          onmouseenter: () => pointAt(t.name, false),
          onmouseleave: () => pointAt(openName, true),
          onfocus: () => pointAt(t.name, false),
          onkeydown: (e) => rowKey(e),
        },
        mark(t),
        typo
          ? el('span.token-name.two', {}, el('span.mono', {}, t.name), el('span.token-typo', {}, summary(t, value)))
          : el('span.token-name.mono', {}, t.name),
        typo ? null : el(`span.token-value.mono${t.error ? '.danger' : ''}`, {}, t.error ? 'error' : summary(t, value)),
      );
      const box = el(`div.token${isOpen ? '.open' : ''}${t.error ? '.failed' : ''}`, {}, head);
      if (isOpen) {
        box.append(details(t));
      }
      return box;
    }

    function rowKey(e) {
      const all = rows();
      const i = all.indexOf(/** @type {HTMLElement} */ (e.currentTarget));
      if (e.key === 'ArrowDown' && i < all.length - 1) {
        e.preventDefault();
        all[i + 1].focus();
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        (i > 0 ? all[i - 1] : filter).focus();
      }
    }

    function details(t) {
      const box = el('div.token-details', {
        // Escape puts back what was there when it opened.
        onkeydown: (e) => {
          if (e.key === 'Escape') {
            e.stopPropagation();
            const had = trying.size > 0 || errors.size > 0;
            cancelTrying();
            if (had) {
              draw();
            } else {
              openName = undefined;
              ctx.save({ tokenOpen: undefined });
              draw();
              body.querySelector(`[data-key="row:${CSS.escape(t.name)}"]`)?.focus();
            }
          }
        },
      });
      const defs = t.defs;
      const first = defs[0];
      const where = (d) => `${d.file ? shortFile(d.file) : fileName}:${d.line}`;
      const facts = [];
      if (defs.length === 1) {
        facts.push(`${first.set} set`, where(first));
      } else {
        facts.push(`${defs.length} sets: ${defs.map((d) => d.set).join(', ')}`);
      }
      const themes = list.themes || [];
      if (themes.length > 1 && !t.varies && defs.length === 1) {
        facts.push('the same in every theme');
      }
      box.append(el('div.token-facts', {}, facts.join(' · ')));
      const imported = defs.find((d) => d.file);
      if (imported && editable()) {
        box.append(
          el(
            'div.token-imported',
            {},
            el('span.ico', { html: svg('info') }),
            el('span', {}, `From ${shortFile(imported.file)}:${imported.line}, which this drawing imports: other drawings that import it change too.`),
          ),
        );
      }
      if (t.error) {
        box.append(el('div.field-error', {}, t.error));
      }
      if (editable()) {
        box.append(editors(t));
      } else if (themes.length > 1 && t.varies) {
        // Read-only: each theme's value.
        const per = el('div.token-themes');
        for (const path of themes) {
          per.append(el('span.muted', {}, themeName(path)), el('span.mono', {}, summary(t, t.values?.[path])));
        }
        box.append(per);
      }
      const layers = users(ctx.map(), list, t.name);
      const refs = referrers(list, t.name);
      let used = layers.length === 0 ? 'Not used on this page.' : `Used by ${layers.length} layer${layers.length === 1 ? '' : 's'} on this page.`;
      if (refs.length > 0) {
        used += ` ${refs.join(', ')} ${refs.length === 1 ? 'refers' : 'refer'} to it.`;
      }
      box.append(el('div.token-used', {}, used));
      const actions = el('div.token-actions');
      actions.append(
        el('button.chip-button', { onclick: () => ctx.post({ type: 'copy', text: `{${t.name}}`, done: `Copied {${t.name}}` }) }, `Copy {${t.name}}`),
      );
      if (ctx.caps().goToLine) {
        const d = fields(t, list.shown)[0]?.def || first;
        actions.append(
          el('button.chip-button', { onclick: () => ctx.post({ type: 'reveal', line: d.line, source: d.file || undefined, focus: true }) }, 'Show in the code'),
        );
      }
      box.append(actions);
      return box;
    }

    function shortFile(f) {
      return String(f).split(/[\\/]/).slice(-2).join('/');
    }

    // ---- Editors -----------------------------------------------------------------

    /** A field for each line the token is written on: one per theme set. */
    function editors(t) {
      const box = el('div.token-editors');
      const fs = fields(t, list.shown);
      fs.forEach((f, i) => {
        const editor = editorFor(t, f.def, i > 0);
        if (fs.length > 1) {
          box.append(el('div.field-row', {}, el('span.field-label', {}, f.label), editor));
        } else {
          box.append(editor);
        }
      });
      return box;
    }

    /** The editor for one line of a token; `compact` for a theme's second field. */
    function editorFor(t, def, compact) {
      if (t.class === 'typography') {
        return typographyEditor(t, def);
      }
      if (t.class === 'color') {
        return compact ? compactColor(t, def) : colorEditor(t, def);
      }
      switch (t.type) {
        case 'font-weight':
          return weightEditor(t, def);
        case 'text-case':
          return segments(t, def, undefined, [
            ['none', 'None'],
            ['uppercase', 'AA'],
            ['lowercase', 'aa'],
            ['capitalize', 'Aa'],
          ]);
        case 'text-decoration':
          return segments(t, def, undefined, [
            ['none', 'None'],
            ['underline', 'Underline'],
            ['line-through', 'Strike'],
          ]);
        case 'font-family':
          return fontEditor(t, def);
      }
      return numberEditor(t, def);
    }

    /** The value a field holds: what is tried, else what is written. */
    function current(t, def, part) {
      const draft = drafts.get(key(def.set, t.name, part));
      if (draft !== undefined) {
        return draft;
      }
      const tried = trying.get(key(def.set, t.name, part));
      if (tried !== undefined) {
        return tried;
      }
      const v = part ? def.value?.[part] : def.value;
      return v === undefined ? '' : String(v);
    }

    /** The field's error, if any, under it. */
    function errorOf(t, def, part) {
      const e = errors.get(key(def.set, t.name, part));
      return e ? el('div.field-error', { role: 'alert' }, e) : null;
    }

    /**
     * A text field: tried as it is typed, written on Enter or when it
     * loses the focus, put back on Escape. A reference shows as a chip.
     */
    function textField(t, def, part, opts = {}) {
      const value = current(t, def, part);
      const k = key(def.set, t.name, part);
      const input = el('input.field-input.mono', {
        value,
        'data-key': `field:${k}`,
        spellcheck: 'false',
        'aria-label': opts.label || `${t.name}${part ? ` ${part}` : ''}`,
        'aria-invalid': errors.has(k) ? 'true' : undefined,
        list: opts.datalist,
        placeholder: opts.placeholder,
      });
      let committed = false;
      input.addEventListener('input', () => {
        committed = false;
        const v = opts.parse ? opts.parse(input.value) : input.value;
        const problem = tryValue(t, def.set, part, v);
        input.toggleAttribute('aria-invalid', !!problem);
        opts.onInput?.(v);
      });
      const commit = () => {
        if (committed) {
          return;
        }
        committed = true;
        const v = opts.parse ? opts.parse(input.value) : input.value;
        if (v !== value || trying.has(k)) {
          write(t, def, part, v);
        }
      };
      input.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          commit();
        } else if (e.key === 'Escape') {
          committed = true;
        } else if ((e.key === 'ArrowUp' || e.key === 'ArrowDown') && opts.numeric) {
          const n = typedNumber(input.value, undefined);
          if (n !== undefined) {
            e.preventDefault();
            const next = n + (e.key === 'ArrowUp' ? 1 : -1) * step(e);
            input.value = fmt(Math.round(next * 1000) / 1000);
            input.dispatchEvent(new Event('input'));
          }
        }
      });
      input.addEventListener('blur', commit);
      const ref = referenceIn(value);
      const box = el(`div.field${errors.has(k) ? '.invalid' : ''}`, {}, opts.before || null, input);
      if (ref && !errors.has(k)) {
        const chip = el(
          'button.ref-chip.mono',
          {
            title: `Go to ${ref}; click the field to type a value`,
            onclick: (e) => {
              e.stopPropagation();
              goTo(ref);
            },
          },
          `{${ref}}`,
        );
        input.classList.add('behind');
        box.classList.add('has-ref');
        box.addEventListener('click', (e) => {
          if (e.target === box) {
            box.classList.remove('has-ref');
            input.classList.remove('behind');
            input.focus();
          }
        });
        input.addEventListener('focus', () => {
          box.classList.remove('has-ref');
          input.classList.remove('behind');
        });
        box.append(chip);
      }
      if (opts.after) {
        box.append(opts.after);
      }
      return box;
    }

    /** A datalist of `{name}` for the tokens of a class, for typing a reference. */
    function referenceList(cls, except) {
      const id = `refs-${cls}`;
      let dl = document.getElementById(id);
      if (!dl) {
        dl = el('datalist', { id });
        root.append(dl);
      }
      dl.replaceChildren(...list.tokens.filter((t) => t.class === cls && t.name !== except).map((t) => el('option', { value: `{${t.name}}` })));
      return id;
    }

    function goTo(name) {
      if (!token(name)) {
        return;
      }
      openName = name;
      query = '';
      filter.value = '';
      const t = token(name);
      folded.delete(t.type);
      ctx.save({ tokenOpen: openName, tokensFolded: [...folded] });
      draw();
      pointAt(name, true);
      body.querySelector(`[data-key="row:${CSS.escape(name)}"]`)?.scrollIntoView({ block: 'nearest' });
    }

    /** Track a pointer drag on `target`: `move(e)` while it lasts, `done()` when let go. */
    function drag(target, move, done) {
      target.addEventListener('pointerdown', (e) => {
        if (e.button !== 0) {
          return;
        }
        e.preventDefault();
        target.setPointerCapture(e.pointerId);
        dragging = true;
        move(e);
        const onMove = (ev) => move(ev);
        const onUp = () => {
          target.removeEventListener('pointermove', onMove);
          target.removeEventListener('pointerup', onUp);
          target.removeEventListener('pointercancel', onUp);
          dragging = false;
          done();
          takeDeferred();
        };
        target.addEventListener('pointermove', onMove);
        target.addEventListener('pointerup', onUp);
        target.addEventListener('pointercancel', onUp);
      });
    }

    // Colour ---------------------------------------------------------------------

    /** Another theme's colour: its swatch and hex, the picker staying with the first. */
    function compactColor(t, def) {
      const swatch = el('span.swatch', {}, el('i'));
      const paint = (v) => {
        const p = parseHex(v);
        swatch.firstChild.style.background = p ? cssColor(hexWithAlpha(p.hex, p.alpha)) : 'transparent';
      };
      const field = textField(t, def, undefined, { before: swatch, datalist: referenceList('color', t.name), label: `${t.name} in ${def.set}`, onInput: paint });
      const text = current(t, def);
      const ref = referenceIn(text);
      paint(ref ? token(ref)?.values?.[def.themes?.[0]] ?? '' : text);
      const box = el('div.color-editor', {}, field);
      const problem = errorOf(t, def);
      if (problem) {
        box.append(problem);
      }
      return box;
    }

    function colorEditor(t, def) {
      const k = key(def.set, t.name);
      const text = current(t, def);
      const ref = referenceIn(text);
      const resolved = ref ? token(ref)?.values?.[def.themes?.[0]] ?? token(ref)?.value : text;
      const parsed = parseHex(typeof resolved === 'string' ? resolved : '') || { hex: '#000000', alpha: 1 };
      let hsv = hexToHsv(parsed.hex);
      let alpha = parsed.alpha;
      const box = el('div.color-editor');

      const square = el('div.sv', { style: { backgroundColor: hsvToHex(hsv.h, 1, 1) } }, el('div.sv-knob'));
      const hue = el('div.hue', {}, el('div.hue-knob'));
      const swatch = el('span.swatch', {}, el('i'));
      const pct = el('input.field-input.mono.alpha', { value: `${Math.round(alpha * 100)}%`, 'aria-label': 'Opacity', spellcheck: 'false' });
      const hexBox = textField(t, def, undefined, {
        before: swatch,
        datalist: referenceList('color', t.name),
        label: `${t.name} colour`,
        onInput: (v) => {
          const p = parseHex(v);
          if (p) {
            hsv = hexToHsv(p.hex);
            alpha = p.alpha;
            place();
          }
        },
      });
      const hexInput = hexBox.querySelector('input');

      function value() {
        return hexWithAlpha(hsvToHex(hsv.h, hsv.s, hsv.v), alpha);
      }
      function place() {
        square.style.backgroundColor = hsvToHex(hsv.h, 1, 1);
        const knob = square.firstChild;
        knob.style.left = `${hsv.s * 100}%`;
        knob.style.top = `${(1 - hsv.v) * 100}%`;
        hue.firstChild.style.left = `${(hsv.h / 360) * 100}%`;
        swatch.firstChild.style.background = cssColor(value());
        if (document.activeElement !== pct) {
          pct.value = `${Math.round(alpha * 100)}%`;
        }
      }
      function live() {
        const v = value();
        hexInput.value = v;
        hexBox.classList.remove('has-ref');
        hexInput.classList.remove('behind');
        tryValue(t, def.set, undefined, v);
        place();
      }
      drag(
        square,
        (e) => {
          const r = square.getBoundingClientRect();
          hsv = { ...hsv, s: clamp01((e.clientX - r.left) / r.width), v: 1 - clamp01((e.clientY - r.top) / r.height) };
          live();
        },
        () => write(t, def, undefined, value()),
      );
      drag(
        hue,
        (e) => {
          const r = hue.getBoundingClientRect();
          hsv = { ...hsv, h: clamp01((e.clientX - r.left) / r.width) * 359.9 };
          live();
        },
        () => write(t, def, undefined, value()),
      );
      pct.addEventListener('keydown', (e) => {
        const n = typedNumber(pct.value.replace('%', ''), Math.round(alpha * 100));
        if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
          e.preventDefault();
          alpha = clamp01(((n ?? alpha * 100) + (e.key === 'ArrowUp' ? 1 : -1) * step(e)) / 100);
          pct.value = `${Math.round(alpha * 100)}%`;
          live();
        } else if (e.key === 'Enter' && n !== undefined) {
          alpha = clamp01(n / 100);
          live();
          write(t, def, undefined, value());
        }
      });
      pct.addEventListener('change', () => {
        const n = typedNumber(pct.value.replace('%', ''), Math.round(alpha * 100));
        if (n !== undefined) {
          alpha = clamp01(n / 100);
          live();
          write(t, def, undefined, value());
        }
      });
      const tools = el('div.color-fields', {}, hexBox, pct);
      if (typeof window.EyeDropper === 'function') {
        tools.append(
          el('button.icon-button', {
            title: 'Pick a colour from the screen',
            html: svg('eyedropper'),
            onclick: async () => {
              try {
                const picked = await new window.EyeDropper().open();
                const p = parseHex(picked.sRGBHex);
                if (p) {
                  hsv = hexToHsv(p.hex);
                  live();
                  write(t, def, undefined, value());
                }
              } catch {
                // Cancelled.
              }
            },
          }),
        );
      }
      box.append(square, hue, tools);
      if (errors.has(k)) {
        box.append(errorOf(t, def));
      }
      // Or refer to another colour token.
      const others = list.tokens.filter((o) => o.class === 'color' && o.name !== t.name && !(o.refs || []).includes(t.name));
      if (others.length > 0) {
        const refs = el('div.ref-swatches');
        for (const o of others.slice(0, 24)) {
          refs.append(
            el(
              `button.swatch.pick${ref === o.name ? '.chosen' : ''}`,
              { title: `{${o.name}}`, 'aria-label': `Refer to ${o.name}`, onclick: () => write(t, def, undefined, `{${o.name}}`) },
              el('i', { style: { background: typeof o.value === 'string' ? cssColor(o.value) : 'transparent' } }),
            ),
          );
        }
        box.append(el('div.field-caption', {}, 'Or refer to a colour token'), refs);
      }
      const contrastBox = contrastLines(t);
      if (contrastBox) {
        box.append(contrastBox);
      }
      place();
      return box;
    }

    /**
     * Contrast with the colours a colour is used with: for a colour used as
     * a background, the text colour tokens used on layers inside it. Only
     * what the layer map shows: texts whose box is within a layer filled
     * with the colour.
     */
    function contrastLines(t) {
      const map = ctx.map();
      if (!map || typeof t.value !== 'string') {
        return undefined;
      }
      const fills = users(map, list, t.name).filter((l) => l.kind !== 'text');
      const pairs = new Map();
      for (const l of map.layers) {
        if (l.kind !== 'text') {
          continue;
        }
        const inside = fills.some((f) => l.x >= f.x && l.y >= f.y && l.x + l.width <= f.x + f.width && l.y + l.height <= f.y + f.height);
        if (!inside) {
          continue;
        }
        for (const name of l.tokens || []) {
          const o = token(name);
          if (o && o.class === 'color' && typeof o.value === 'string' && o.name !== t.name) {
            pairs.set(o.name, o);
          }
        }
      }
      if (pairs.size === 0) {
        return undefined;
      }
      const box = el('div.contrast', {}, el('div.field-caption', {}, 'Contrast where it is used'));
      const mine = parseHex(String(shownValue(t)))?.hex;
      for (const o of [...pairs.values()].slice(0, 4)) {
        const other = parseHex(o.value)?.hex;
        if (!mine || !other) {
          continue;
        }
        const r = contrast(mine, other);
        const grade = r >= 7 ? 'AAA' : r >= 4.5 ? 'AA' : r >= 3 ? 'large text' : 'too low';
        box.append(
          el(
            'div.contrast-line',
            {},
            el('span', {}, `${o.name} text on it`),
            el(`span.grade${r >= 4.5 ? '.good' : r >= 3 ? '.fair' : '.poor'}`, {}, `${(Math.round(r * 10) / 10).toFixed(1)}:1 · ${grade}`),
          ),
        );
      }
      return box;
    }

    // Numbers --------------------------------------------------------------------

    /** The other tokens of a type, by value: the drawing's own scale. */
    function scaleOf(t) {
      return list.tokens
        .filter((o) => o.type === t.type && typeof o.value === 'number')
        .map((o) => ({ name: o.name, value: o.value, short: o.name.split('.').pop() }))
        .sort((a, b) => a.value - b.value);
    }

    function numberEditor(t, def) {
      const box = el('div.number-editor');
      const text = current(t, def);
      const n = typedNumber(text, undefined);
      const resolved = n !== undefined ? n : typeof t.value === 'number' ? t.value : 0;
      const snaps = ['spacing', 'sizing', 'dimension'].includes(t.type);
      const field = textField(t, def, undefined, {
        numeric: true,
        parse: (v) => {
          const x = typedNumber(v, resolved);
          return x === undefined ? v.trim() : fmt(x);
        },
        onInput: (v) => {
          const x = Number(v);
          if (Number.isFinite(x)) {
            redraw(x);
          }
        },
      });
      const input = field.querySelector('input');
      let redraw = () => undefined;
      if (n === undefined && text && !referenceIn(text)) {
        // An expression keeps its text, with the result beside it.
        field.append(el('span.field-result.mono', {}, `= ${summary(t)}`));
      }

      const set = (x, final) => {
        const v = fmt(x);
        input.value = v;
        tryValue(t, def.set, undefined, v);
        redraw(x);
        if (final) {
          write(t, def, undefined, v);
        }
      };

      if (t.type === 'border-radius') {
        box.append(radiusVisual(resolved, set, (f) => (redraw = f)));
      } else if (snaps) {
        box.append(spacingVisual(t, resolved, set, (f) => (redraw = f)));
      } else if (t.type === 'opacity') {
        box.append(opacityVisual(resolved, set, (f) => (redraw = f)));
      } else if (t.type === 'rotation') {
        box.append(rotationVisual(resolved, set, (f) => (redraw = f)));
      } else if (t.type === 'stroke-width') {
        box.append(choices(t, def, [0.5, 1, 1.5, 2, 3], (v) => el('span.stroke-sample', { style: { height: `${v}px` } }), resolved));
      }
      // Presets: the other tokens of this type, and for radius the values in use.
      const presets = scaleOf(t).filter((p) => p.name !== t.name);
      if (presets.length > 0 && t.type !== 'stroke-width') {
        const chips = el('div.presets');
        for (const p of presets.slice(0, 8)) {
          chips.append(
            el(
              `button.preset${p.value === resolved ? '.chosen' : ''}`,
              {
                title: `${p.name}: ${fmt(p.value)} (a value, not a reference)`,
                onhover: () => tryValue(t, def.set, undefined, fmt(p.value)),
                onunhover: () => untry(t, def.set),
                onclick: () => set(p.value, true),
              },
              fmt(p.value),
            ),
          );
        }
        box.append(chips);
      }
      const hint = snaps ? '⇧ steps by 10, ⌥ by 0.1; drags snap to 4' : '↑↓ step by 1, ⇧ by 10, ⌥ by 0.1; +4 or *1.5 does the maths';
      // Drag the label to scrub.
      const scrub = el('span.scrub', { title: 'Drag to change' }, '↔');
      let start;
      drag(
        scrub,
        (e) => {
          if (start === undefined) {
            start = { x: e.clientX, v: Number(input.value) || resolved };
          }
          const dx = e.clientX - start.x;
          const unit = e.shiftKey ? 10 : e.altKey ? 0.1 : 1;
          set(Math.round((start.v + Math.round(dx / 4) * unit) * 1000) / 1000, false);
        },
        () => {
          start = undefined;
          write(t, def, undefined, input.value);
        },
      );
      box.append(el('div.number-row', {}, scrub, field, el('span.field-hint', {}, hint)));
      const problem = errorOf(t, def);
      if (problem) {
        box.append(problem);
      }
      return box;
    }

    /** A corner to drag: the radius, drawn at 2×. */
    function radiusVisual(value, set, onRedraw) {
      const corner = el('div.radius-corner');
      const knob = el('div.radius-knob');
      const area = el('div.radius-area', { title: 'Drag the corner' }, corner, knob);
      const label = el('div.big-value', {}, fmt(value));
      const redraw = (v) => {
        const px = Math.min(56, Math.max(0, v * 2));
        corner.style.borderTopLeftRadius = `${px}px`;
        knob.style.left = knob.style.top = `${12 + px * 0.29}px`;
        label.textContent = fmt(v);
      };
      onRedraw(redraw);
      redraw(value);
      let last = value;
      drag(
        area,
        (e) => {
          const r = area.getBoundingClientRect();
          const d = Math.max(0, Math.min(e.clientX - r.left, e.clientY - r.top) - 12);
          last = Math.round(d / 0.29 / 2);
          set(last, false);
        },
        () => set(last, true),
      );
      return el('div.visual', {}, area, el('div', {}, label, el('div.field-hint', {}, 'Drag the corner (drawn at 2×), or pick one')));
    }

    /** A gap to drag wider, and the spacing scale under it. */
    function spacingVisual(t, value, set, onRedraw) {
      const scale = scaleOf(t);
      const max = Math.max(64, ...scale.map((s) => s.value * 1.25), value * 1.5);
      const gap = el('div.gap', {}, el('span.gap-label.mono'));
      const handle = el('div.gap-handle', { title: 'Drag the edge; it snaps to 4' });
      const blocks = el('div.gap-blocks', {}, el('div.gap-block'), gap, handle, el('div.gap-block'));
      const track = el('div.scale-track', {}, el('div.scale-fill'), el('div.scale-knob'));
      for (const s of scale) {
        track.append(el('span.scale-tick', { style: { left: `${(s.value / max) * 100}%` }, title: `${s.name}: ${fmt(s.value)}` }, el('span.mono', {}, s.short)));
      }
      const redraw = (v) => {
        gap.style.width = `${Math.min(160, Math.max(2, v))}px`;
        gap.firstChild.textContent = fmt(v);
        const at = `${Math.min(100, (v / max) * 100)}%`;
        track.children[0].style.width = at;
        track.children[1].style.left = at;
      };
      onRedraw(redraw);
      redraw(value);
      let last = value;
      let startX;
      drag(
        handle,
        (e) => {
          const r = gap.getBoundingClientRect();
          startX ??= r.left;
          last = snap(Math.max(0, e.clientX - startX), e.altKey);
          set(last, false);
        },
        () => {
          startX = undefined;
          set(last, true);
        },
      );
      drag(
        track,
        (e) => {
          const r = track.getBoundingClientRect();
          last = snap(clamp01((e.clientX - r.left) / r.width) * max, e.altKey);
          set(last, false);
        },
        () => set(last, true),
      );
      return el('div.spacing-visual', {}, el('div.visual', {}, blocks, el('div.field-hint', {}, 'Drag the edge; it snaps to 4')), track);
    }

    function opacityVisual(value, set, onRedraw) {
      const percent = value > 1;
      const frac = percent ? value / 100 : value;
      const sample = el('span.swatch.checker.large', {}, el('i', { style: { background: 'var(--vscode-foreground)' } }));
      const track = el('div.scale-track', {}, el('div.scale-fill'), el('div.scale-knob'));
      const redraw = (v) => {
        const f = percent ? v / 100 : v;
        sample.firstChild.style.opacity = String(clamp01(f));
        track.children[0].style.width = track.children[1].style.left = `${clamp01(f) * 100}%`;
      };
      onRedraw(redraw);
      redraw(value);
      let last = frac;
      drag(
        track,
        (e) => {
          const r = track.getBoundingClientRect();
          last = Math.round(clamp01((e.clientX - r.left) / r.width) * 100) / 100;
          set(percent ? last * 100 : last, false);
        },
        () => set(percent ? last * 100 : last, true),
      );
      return el('div.visual.row', {}, sample, track);
    }

    function rotationVisual(value, set, onRedraw) {
      const hand = el('div.dial-hand');
      const dial = el('div.dial', { title: 'Drag the hand; ⇧ snaps to 15°' }, hand);
      const label = el('div.big-value', {}, `${fmt(value)}°`);
      const redraw = (v) => {
        hand.style.transform = `rotate(${v}deg)`;
        label.textContent = `${fmt(v)}°`;
      };
      onRedraw(redraw);
      redraw(value);
      let last = value;
      drag(
        dial,
        (e) => {
          const r = dial.getBoundingClientRect();
          const a = (Math.atan2(e.clientX - (r.left + r.width / 2), -(e.clientY - (r.top + r.height / 2))) * 180) / Math.PI;
          const deg = (a + 360) % 360;
          last = e.shiftKey ? Math.round(deg / 15) * 15 : Math.round(deg);
          set(last, false);
        },
        () => set(last, true),
      );
      const right = el('div.presets');
      for (const a of [0, 45, 90, 180]) {
        right.append(el('button.preset', { onclick: () => set(a, true) }, String(a)));
      }
      return el('div.visual.row', {}, dial, el('div', {}, label, right));
    }

    /** A row of fixed choices that write a value: stroke widths. */
    function choices(t, def, values, sample, now) {
      const box = el('div.seg-row');
      for (const v of values) {
        box.append(
          el(
            `button.seg-choice${v === now ? '.chosen' : ''}`,
            {
              onhover: () => tryValue(t, def.set, undefined, fmt(v)),
              onunhover: () => untry(t, def.set),
              onclick: () => write(t, def, undefined, fmt(v)),
            },
            sample(v),
            el('span', {}, fmt(v)),
          ),
        );
      }
      return box;
    }

    /** Segments for a choice of a few: one click each writes it. */
    function segments(t, def, part, options) {
      const now = current(t, def, part);
      const box = el('div.seg-group', { role: 'radiogroup' });
      for (const [value, label] of options) {
        box.append(
          el(
            'button',
            {
              role: 'radio',
              'aria-checked': String(now === value),
              onhover: () => tryValue(t, def.set, part, value),
              onunhover: () => untry(t, def.set, part),
              onclick: () => write(t, def, part, value),
            },
            label,
          ),
        );
      }
      return box;
    }

    /** Aa in every weight: the font's own, when the font is installed here. */
    function weightEditor(t, def, part, font) {
      const now = current(t, def, part);
      const box = el('div.weights', { role: 'radiogroup' });
      for (const w of ['100', '200', '300', '400', '500', '600', '700', '800', '900']) {
        box.append(
          el(
            'button.weight',
            {
              role: 'radio',
              'aria-checked': String(now === w || weightNumber(now) === w),
              style: { fontWeight: w, fontFamily: font ? cssFont(font) : undefined },
              onhover: () => tryValue(t, def.set, part, w),
              onunhover: () => untry(t, def.set, part),
              onclick: () => write(t, def, part, w),
            },
            el('span', {}, 'Aa'),
            el('small.mono', {}, w),
          ),
        );
      }
      return box;
    }

    function fontEditor(t, def, part) {
      const used = usedFonts();
      const id = `fonts-${part || 'family'}`;
      let dl = document.getElementById(id);
      if (!dl) {
        dl = el('datalist', { id });
        root.append(dl);
      }
      const refs = list.tokens.filter((o) => o.type === 'font-family' && o.name !== t.name).map((o) => `{${o.name}}`);
      dl.replaceChildren(...[...used, ...refs].map((f) => el('option', { value: f })));
      const field = textField(t, def, part, { datalist: id, label: 'Font family' });
      const box = el('div.font-editor', {}, field, errorOf(t, def, part));
      if (ctx.caps().fonts) {
        box.append(fontCallout(t, def, part), fontPicker(t, def, part, used));
      }
      return box;
    }

    /** The families the drawing's tokens name. */
    function usedFonts() {
      const families = new Set();
      for (const o of list.tokens) {
        if (o.type === 'font-family' && typeof o.value === 'string') {
          families.add(o.value);
        }
        if (o.class === 'typography' && typeof o.value?.font === 'string') {
          families.add(o.value.font);
        }
      }
      return [...families];
    }

    // ---- The font picker ----------------------------------------------------------


    function askFonts() {
      if (!fontsAsked) {
        fontsAsked = true;
        ctx.post({ type: 'fonts' });
      }
    }

    /** The host's list of fonts: the pickers show it. */
    function takeFonts(m) {
      fonts = m.list || undefined;
      if (isOpen()) {
        if (busy()) {
          deferred ??= { list, file: fileName };
        } else {
          draw();
        }
      }
    }

    /** Show `family` in its own face in `e`: at once when loaded, else once its sample comes. */
    function inFace(e, row) {
      if (row.source === 'system') {
        e.style.fontFamily = cssFont(row.family);
        return;
      }
      const k = row.family.toLowerCase();
      const face = faces.get(k);
      if (face?.name) {
        e.style.fontFamily = `"${face.name}", ${cssFont(row.family)}`;
        return;
      }
      if (face?.failed) {
        return;
      }
      if (face) {
        face.waiting.add(e);
        return;
      }
      faces.set(k, { waiting: new Set([e]) });
      sampleQueue.push(row.family);
      nextSample();
    }

    /** At most a few samples asked for at once: rows load as they scroll into view. */
    function nextSample() {
      while (sampling < 4 && sampleQueue.length > 0) {
        sampling++;
        ctx.post({ type: 'fontSample', family: sampleQueue.shift() });
      }
    }

    /** A sample from the host: a font for the rows that wait for it. */
    async function takeFace(m) {
      sampling = Math.max(0, sampling - 1);
      nextSample();
      const k = String(m.family).toLowerCase();
      const face = faces.get(k);
      if (!face?.waiting) {
        return;
      }
      if (!m.ok || !m.data || typeof FontFace === 'undefined') {
        faces.set(k, { failed: true });
        return;
      }
      try {
        const bytes = Uint8Array.from(atob(m.data), (c) => c.charCodeAt(0));
        const name = `kaku-face-${++faceCount}`;
        const loaded = await new FontFace(name, bytes.buffer).load();
        document.fonts.add(loaded);
        faces.set(k, { name });
        for (const e of face.waiting) {
          e.style.fontFamily = `"${name}", ${cssFont(m.family)}`;
        }
      } catch {
        faces.set(k, { failed: true });
      }
    }

    /** What the drawing's font means for others, under its field: where kaku takes it from. */
    function fontCallout(t, def, part) {
      const family = String(part ? def.value?.[part] ?? '' : def.value ?? '').trim();
      if (!fonts || !family || referenceIn(family)) {
        return null;
      }
      const source = fontSource(fonts, family);
      const google = (fonts.google.families || []).find((x) => sameFamily(x.family, family));
      const weights = google?.weights.length;
      const button = (label, onclick) => el('button.chip-button', { onclick }, label);
      if (source === 'google') {
        return el(
          'div.callout',
          {},
          el('span.ico', { html: svg('info') }),
          el(
            'div',
            {},
            el('p', {}, `From Google Fonts${weights ? `: ${weights} weight${weights === 1 ? '' : 's'}` : ''}. kaku downloads what the drawing uses as it renders, wherever it is online.`),
            button('Copy into fonts/', () => ctx.post({ type: 'copyFont', family: google?.family || family })),
          ),
        );
      }
      if (source === 'system') {
        return el(
          'div.callout.warn',
          {},
          el('span.ico', { html: svg('info') }),
          el(
            'div',
            {},
            el('p', {}, 'Only on this computer: elsewhere the drawing falls back to Source Sans Pro. Put its files in fonts/ to share it.'),
            button('Open fonts/', () => ctx.post({ type: 'openFonts' })),
          ),
        );
      }
      if (source === 'missing' && !fonts.google.error) {
        return el(
          'div.callout.warn',
          {},
          el('span.ico', { html: svg('info') }),
          el('div', {}, el('p', {}, `kaku finds no font called ${family}: it draws Source Sans Pro instead.`)),
        );
      }
      return null;
    }

    /** The fonts kaku can find, in its order, each in its own face. */
    function fontPicker(t, def, part, used) {
      askFonts();
      const k = key(def.set, t.name, part);
      const box = el('div.font-picker');
      if (!fonts) {
        box.append(el('div.font-note', {}, 'Looking for fonts…'));
        return box;
      }
      const search = el('input.font-search-input', {
        type: 'search',
        value: fontQuery,
        placeholder: `Search ${fontCount(fonts).toLocaleString('en')} fonts`,
        'aria-label': 'Search fonts',
        spellcheck: 'false',
        'data-key': `fontsearch:${k}`,
      });
      const kinds = el('div.font-kinds', { role: 'radiogroup', 'aria-label': 'Kinds of Google font' });
      const listBox = el('div.font-list', { role: 'listbox', 'aria-label': 'Fonts' });
      const written = String(part ? def.value?.[part] ?? '' : def.value ?? '');
      const tried = trying.get(k);
      const observer =
        typeof IntersectionObserver === 'undefined'
          ? undefined
          : new IntersectionObserver(
              (entries) => {
                for (const entry of entries) {
                  if (entry.isIntersecting) {
                    observer.unobserve(entry.target);
                    inFace(entry.target, entry.target.fontRow);
                  }
                }
              },
              { root: listBox, rootMargin: '120px 0px' },
            );

      const fill = () => {
        observer?.disconnect();
        const rows = [];
        for (const g of fontGroups(fonts, used, fontQuery, fontKindShown)) {
          rows.push(el('div.font-group', { role: 'presentation' }, g.label));
          const limit = fontShown.get(g.id) || FONT_ROWS;
          for (const r of g.rows.slice(0, limit)) {
            const name = el('span.font-name', {}, r.family);
            name.fontRow = r;
            if (observer) {
              observer.observe(name);
            } else {
              inFace(name, r);
            }
            const chosen = sameFamily(r.family, written);
            const trial = tried !== undefined && sameFamily(r.family, tried) && !chosen;
            rows.push(
              el(
                'button.font-row',
                {
                  role: 'option',
                  'aria-selected': String(chosen),
                  title: r.source === 'google' ? `${r.family}: from Google Fonts` : r.family,
                  onhover: () => tryValue(t, def.set, part, r.family),
                  onunhover: () => untry(t, def.set, part),
                  onclick: () => {
                    fontKeyTried = false;
                    write(t, def, part, r.family);
                  },
                },
                name,
                trial ? el('span.font-trial', {}, 'Previewing') : null,
                r.weights.length > 0 ? el('small.font-meta', {}, `${r.weights.length} weight${r.weights.length === 1 ? '' : 's'}`) : null,
                chosen ? el('span.font-mark', {}, '✓') : null,
              ),
            );
          }
          if (g.rows.length > limit) {
            rows.push(
              el(
                'button.font-more',
                {
                  onclick: () => {
                    fontShown.set(g.id, limit + FONT_ROWS * 2);
                    fill();
                  },
                },
                `Show more · ${(g.rows.length - limit).toLocaleString('en')} left`,
              ),
            );
          }
        }
        if (rows.length === 1 && fontQuery) {
          rows.push(el('div.font-note', {}, `No font called “${fontQuery.trim()}”.`));
        }
        listBox.replaceChildren(...rows);
      };
      const drawKinds = () => {
        kinds.replaceChildren(
          ...FONT_KINDS.map(([kind, label]) =>
            el(
              `button.preset${kind === fontKindShown ? '.chosen' : ''}`,
              {
                role: 'radio',
                'aria-checked': String(kind === fontKindShown),
                onclick: () => {
                  fontKindShown = kind;
                  fontShown.delete('google');
                  drawKinds();
                  fill();
                },
              },
              label,
            ),
          ),
        );
      };

      search.addEventListener('input', () => {
        fontQuery = search.value;
        fontShown.clear();
        listBox.scrollTop = 0;
        fill();
      });
      search.addEventListener('keydown', (e) => {
        if (e.key === 'ArrowDown') {
          e.preventDefault();
          listBox.querySelector('.font-row')?.focus();
        } else if (e.key === 'Escape' && search.value) {
          e.stopPropagation();
          search.value = '';
          fontQuery = '';
          fill();
        } else if (e.key === 'Enter') {
          e.preventDefault();
          listBox.querySelector('.font-row')?.click();
        }
      });
      listBox.addEventListener('keydown', (e) => {
        const rows = [...listBox.querySelectorAll('.font-row')];
        const i = rows.indexOf(/** @type {any} */ (document.activeElement));
        if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
          e.preventDefault();
          const next = rows[i + (e.key === 'ArrowDown' ? 1 : -1)];
          if (next) {
            next.focus();
          } else if (e.key === 'ArrowUp') {
            search.focus();
          }
        }
      });
      // Previewed by keyboard as by pointer: the focused row is tried.
      listBox.addEventListener('focusin', (e) => {
        const row = /** @type {any} */ (e.target).closest?.('.font-row');
        const name = row?.querySelector('.font-name')?.fontRow?.family;
        if (name && row.matches(':focus-visible')) {
          fontKeyTried = true;
          tryValue(t, def.set, part, name);
        }
      });
      listBox.addEventListener('focusout', (e) => {
        if (fontKeyTried && !listBox.contains(/** @type {Node} */ (e.relatedTarget))) {
          fontKeyTried = false;
          untry(t, def.set, part);
        }
      });
      listBox.addEventListener('scroll', () => {
        fontScroll = listBox.scrollTop;
      });

      if (fonts.google.families) {
        drawKinds();
      }
      fill();
      box.append(el('label.drawer-filter.font-search', {}, el('span.ico', { html: svg('search') }), search), fonts.google.families ? kinds : null, listBox);
      if (fonts.google.error) {
        box.append(
          el(
            'div.font-note',
            {},
            fonts.google.families
              ? `Google Fonts' list may be out of date: ${fonts.google.error}.`
              : `Can't reach Google Fonts (${fonts.google.error}): it lists the fonts kaku downloaded before; the rest come back when you are online.`,
          ),
        );
      }
      box.append(el('div.field-caption', {}, 'Point at a font to preview it on the canvas, click to use it.'));
      requestAnimationFrame(() => {
        listBox.scrollTop = fontScroll;
      });
      return box;
    }

    // Typography ----------------------------------------------------------------

    function typographyEditor(t, def) {
      const box = el('div.typo-editor');
      const value = shownValue(t) || {};
      const sample = el(
        'div.typo-sample',
        {
          style: {
            fontFamily: cssFont(value.font),
            fontWeight: String(value.weight ?? ''),
            fontSize: `${Math.min(40, (value.size || 16) / 2)}px`,
            letterSpacing: value.ls !== undefined ? `${value.ls / 2}px` : undefined,
            lineHeight: value.lh !== undefined ? String(value.lh) : undefined,
            textTransform: { uppercase: 'uppercase', lowercase: 'lowercase', capitalize: 'capitalize' }[value.case] || undefined,
          },
        },
        'The quick brown fox',
      );
      box.append(el('div.typo-sample-box', {}, sample, el('div.field-hint', {}, `At half size: ${fmt(value.size)} → ${fmt((value.size || 0) / 2)}`)));
      box.append(el('div.field-caption', {}, 'Font'), fontEditor(t, def, 'font'));
      const grid = el('div.typo-grid');
      const sizes = [...new Set(list.tokens.filter((o) => o.class === 'typography' && typeof o.value?.size === 'number').map((o) => o.value.size))].sort((a, b) => a - b);
      grid.append(
        el(
          'div',
          {},
          el('div.field-caption', {}, 'Size'),
          partNumber(t, def, 'size', value.size),
          el(
            'div.presets',
            {},
            sizes.slice(0, 6).map((s) => el(`button.preset${s === value.size ? '.chosen' : ''}`, { onclick: () => write(t, def, 'size', fmt(s)), onhover: () => tryValue(t, def.set, 'size', fmt(s)), onunhover: () => untry(t, def.set, 'size') }, fmt(s))),
          ),
        ),
        el('div', {}, el('div.field-caption', {}, 'Line height'), partNumber(t, def, 'lh', value.lh)),
        el('div', {}, el('div.field-caption', {}, 'Letter spacing'), partNumber(t, def, 'ls', value.ls)),
      );
      box.append(grid, el('div.field-caption', {}, 'Weight'), weightEditor(t, def, 'weight', value.font));
      box.append(
        el('div.field-caption', {}, 'Text case'),
        segments(t, def, 'case', [
          ['none', 'None'],
          ['uppercase', 'AA'],
          ['lowercase', 'aa'],
          ['capitalize', 'Aa'],
        ]),
      );
      return box;
    }

    function partNumber(t, def, part, resolved) {
      const field = textField(t, def, part, {
        numeric: true,
        label: PART_LABELS[part],
        placeholder: part === 'ls' ? '0' : undefined,
        parse: (v) => {
          const x = typedNumber(v, typeof resolved === 'number' ? resolved : undefined);
          return x === undefined ? v.trim() : fmt(x);
        },
      });
      return el('div', {}, field, errorOf(t, def, part));
    }

    // ---- Wiring ------------------------------------------------------------------

    return {
      take,
      written: onWritten,
      fonts: takeFonts,
      fontFace: takeFace,
      open,
      close,
      isOpen,
      toggle: () => (isOpen() ? close() : open()),
      /** The layer map changed: the counts and outlines with it. */
      mapChanged: () => {
        if (isOpen() && !dragging) {
          draw();
          pointAt(openName, true);
        }
      },
      /** Escape anywhere closes the drawer, unless an editor took it. */
      escape: () => {
        if (isOpen()) {
          close();
          return true;
        }
        return false;
      },
    };
  }

  const PART_LABELS = { font: 'Font', size: 'Size', weight: 'Weight', lh: 'Line height', ls: 'Letter spacing', case: 'Text case', decoration: 'Decoration' };
  const PART_NUMERIC = { size: true, lh: true, ls: true };

  /** The class of a typography part's value, for the quick check. */
  function partClass(part) {
    return { font: 'font-family', weight: 'font-weight', case: 'text-case', decoration: 'text-decoration' }[part] || 'number';
  }

  function weightNumber(w) {
    const names = { thin: '100', extralight: '200', light: '300', regular: '400', normal: '400', medium: '500', semibold: '600', bold: '700', extrabold: '800', black: '900' };
    return names[String(w).toLowerCase().replace('-', '')] || String(w);
  }

  function clamp01(x) {
    return Math.min(1, Math.max(0, x));
  }

  /** A colour token's value for CSS: `#RRGGBBAA` works as it is. */
  function cssColor(v) {
    return /^#[0-9a-f]{3,8}$/i.test(String(v)) ? v : 'transparent';
  }

  /** A font family for CSS, with the editor's own font after it. */
  function cssFont(name) {
    return name ? `"${String(name).replace(/"/g, '')}", var(--vscode-font-family)` : undefined;
  }

  exports.mount = mount;
})(typeof module !== 'undefined' ? module.exports : (globalThis.kakuTokens = {}));

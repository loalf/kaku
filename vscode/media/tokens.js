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
    const texts = [summary(token), ...token.defs.map((d) => written(d.value)), ...Object.values(token.values || {}).map((v) => summary(token, v))];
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

  /**
   * A row's value: as written for the theme shown when that is a
   * reference (`tried`: the text being tried there), else the value.
   */
  function rowText(token, shown, value = token.value, tried = undefined) {
    const text = tried !== undefined ? tried : fields(token, shown)[0]?.def.value;
    return token.class !== 'typography' && referenceIn(text) ? String(text).trim() : summary(token, value);
  }

  /** The theme a split swatch compares with: the first not shown. */
  function otherTheme(list) {
    const shown = list.shown || [];
    const others = (list.themes || []).filter((t) => !shown.includes(t));
    // The other of a group shown (Mode/Dark beside Mode/Light), else the first.
    const group = (t) => (t.includes('/') ? t.slice(0, t.lastIndexOf('/')) : '');
    return others.find((t) => shown.some((s) => group(s) === group(t))) || others[0];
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
    if (!other) {
      return `Values in ${shown.join(' + ')}.`;
    }
    // The split compares the theme shown of the other's group with it.
    const group = (t) => (t.includes('/') ? t.slice(0, t.lastIndexOf('/')) : '');
    const left = (list.shown || []).find((t) => group(t) === group(other)) || list.shown[0];
    return `Values in ${shown.join(' + ')}. A split swatch: ${themeName(left)} | ${themeName(other)}.`;
  }

  /**
   * The lines a token can be edited on: each definition, the one that
   * gives the value in the theme shown first, labelled by the themes it
   * applies in (else its set).
   */
  function fields(token, shown = []) {
    const out = token.defs.map((d) => {
      // Labelled by its set: the line it is written on. The themes it applies in go in the tooltip.
      const themes = d.themes || [];
      return { def: d, label: d.set, themes, shown: themes.length === 0 || themes.some((t) => shown.includes(t)) };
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
    const names = standsFor(list, name, true);
    return map.layers.filter((l) => (l.tokens || []).some((t) => names.has(t)));
  }

  /** The `{names}` a written value refers to. */
  function refsIn(v) {
    return [...written(v).matchAll(/\{([^{}]+)\}/g)].map((m) => m[1].trim());
  }

  /** Whether a definition gives the value in the themes shown (every one does without themes). */
  function activeDef(list, d) {
    const shown = list.shown || [];
    return shown.length === 0 || !d.themes || d.themes.length === 0 || d.themes.some((t) => shown.includes(t));
  }

  /**
   * `name` and the tokens that refer to it, and those that refer to them:
   * through the definitions of the themes shown only (`shownOnly`), or
   * through any (to keep a reference from going round in a loop).
   */
  function standsFor(list, name, shownOnly) {
    const names = new Set([name]);
    let grew = true;
    while (grew) {
      grew = false;
      for (const t of list.tokens) {
        if (names.has(t.name)) {
          continue;
        }
        const refs = shownOnly ? t.defs.filter((d) => activeDef(list, d)).flatMap((d) => refsIn(d.value)) : t.refs || t.defs.flatMap((d) => refsIn(d.value));
        if (refs.some((r) => names.has(r))) {
          names.add(t.name);
          grew = true;
        }
      }
    }
    return names;
  }

  /** The tokens that refer to `name` in the themes shown. */
  function referrers(list, name) {
    return list.tokens.filter((t) => t.defs.some((d) => activeDef(list, d) && refsIn(d.value).includes(name))).map((t) => t.name);
  }

  /** The layers using `name` on each page, the drawing over: `{page: n}` from the list's `usedOn`, through references too. */
  function usedOnPages(list, name) {
    const out = {};
    for (const n of standsFor(list, name, true)) {
      for (const [page, count] of Object.entries(token0(list, n)?.usedOn || {})) {
        out[page] = (out[page] || 0) + count;
      }
    }
    return out;
  }

  function token0(list, name) {
    return list.tokens.find((t) => t.name === name);
  }

  /**
   * Where `name` (or a token standing for it) meets text on the page: for
   * each text layer coloured by a token, the layer painted under it, the
   * topmost before it in paint order that covers it and has a fill.
   * `[{fg, bgToken?, bgHex?, role}]`: role `background` when the colour is
   * under the text, `text` when it is the text's.
   */
  /** The layer painted under layer `i`: the topmost before it that covers it and has a fill. */
  function underLayer(layers, i) {
    const text = layers[i];
    const e = 0.5;
    for (let j = i - 1; j >= 0; j--) {
      const l = layers[j];
      if (l.kind === 'text' || (!l.fill && !l.fillToken)) {
        continue;
      }
      if (text.x >= l.x - e && text.y >= l.y - e && text.x + text.width <= l.x + l.width + e && text.y + text.height <= l.y + l.height + e) {
        return l;
      }
    }
    return undefined;
  }

  function contrastPairs(map, list, name) {
    if (!map || !map.layers) {
      return [];
    }
    const names = standsFor(list, name, true);
    const isColor = (n) => token0(list, n)?.class === 'color';
    const out = new Map();
    const layers = map.layers;
    for (let i = 0; i < layers.length; i++) {
      const text = layers[i];
      if (text.kind !== 'text' || !text.fillToken || !isColor(text.fillToken)) {
        continue;
      }
      const under = underLayer(layers, i);
      if (!under) {
        continue;
      }
      const bgToken = under.fillToken && isColor(under.fillToken) ? under.fillToken : undefined;
      const pair = { fg: text.fillToken, bgToken, bgHex: bgToken ? undefined : under.fill };
      if (bgToken && names.has(bgToken)) {
        out.set(`${pair.fg}|${bgToken}`, { ...pair, role: 'background' });
      } else if (names.has(text.fillToken) && (bgToken || under.fill)) {
        out.set(`${pair.fg}|${bgToken || under.fill}`, { ...pair, role: 'text' });
      }
    }
    return [...out.values()];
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

  // ---- Chips, forms and reach ---------------------------------------------------

  /**
   * The start every name shares, in whole parts (`color.` for
   * color.gray.50 and color.fg.muted), never a whole name: '' when they
   * share none, or there is one name.
   */
  function sharedStart(names) {
    if (names.length < 2) {
      return '';
    }
    const split = names.map((n) => n.split('.'));
    let i = 0;
    while (split.every((p) => p.length > i + 1 && p[i] === split[0][i])) {
      i++;
    }
    return i === 0 ? '' : `${split[0].slice(0, i).join('.')}.`;
  }

  /** A token's name in a chip: without the start the tokens of its type share. */
  function chipName(list, name) {
    const t = token0(list, name);
    if (!t) {
      return name;
    }
    const start = sharedStart(list.tokens.filter((o) => o.type === t.type).map((o) => o.name));
    return start && name.startsWith(start) ? name.slice(start.length) : name;
  }

  /** What a written value is: `ref` (a token's name alone), `formula` (maths that names tokens), `value`. */
  function valueForm(v) {
    if (typeof v !== 'string') {
      return 'value';
    }
    if (referenceIn(v)) {
      return 'ref';
    }
    return /\{[^{}]+\}/.test(v) ? 'formula' : 'value';
  }

  /** A formula as a chip shows it: each name it refers to as `chipName` gives it. */
  function chipFormula(list, v) {
    return String(v)
      .trim()
      .replace(/\{([^{}]+)\}/g, (_, n) => `{${chipName(list, n.trim())}}`);
  }

  /** Names in words: `a`, `a and b`, `a, b and c`. */
  function andList(names) {
    return names.length <= 1 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
  }

  /**
   * Which themes a write to `def` reaches, in words: its set, and either
   * every theme or the themes that keep a value of their own.
   */
  function reach(list, def) {
    const themes = list.themes || [];
    if (themes.length < 2) {
      return `In the ${def.set} set`;
    }
    const inThemes = def.themes && def.themes.length > 0 ? def.themes : themes;
    const others = themes.filter((t) => !inThemes.includes(t)).map(themeName);
    if (others.length === 0) {
      return `In the ${def.set} set: every theme changes`;
    }
    return `In the ${def.set} set: ${andList(others)} keep${others.length === 1 ? 's its' : ' their'} own`;
  }

  /**
   * The texts on the page that fail against what they are drawn on, in
   * the theme shown, by token: the text's colour token and the token of
   * the layer under it each get the worst. `valueOf(name)` is a colour
   * token's value now (what is tried counts). `{name: {ratio, needed, fg, bg}}`.
   */
  function contrastFailures(map, list, valueOf) {
    const out = {};
    if (!map || !map.layers) {
      return out;
    }
    const isColor = (n) => token0(list, n)?.class === 'color';
    const layers = map.layers;
    for (let i = 0; i < layers.length; i++) {
      const text = layers[i];
      if (text.kind !== 'text' || !text.fillToken || !isColor(text.fillToken)) {
        continue;
      }
      const under = underLayer(layers, i);
      if (!under) {
        continue;
      }
      const bgToken = under.fillToken && isColor(under.fillToken) ? under.fillToken : undefined;
      const fg = parseHex(String(valueOf(text.fillToken) ?? ''));
      const bg = parseHex(String(bgToken ? valueOf(bgToken) ?? '' : under.fill ?? ''));
      if (!fg || !bg) {
        continue;
      }
      const ratio = contrast(fg.hex, bg.hex);
      const needed = text.large ? 3 : 4.5;
      if (ratio >= needed) {
        continue;
      }
      const failure = { ratio, needed, fg: text.fillToken, bg: bgToken || under.fill, layer: text };
      for (const n of [text.fillToken, bgToken]) {
        if (n && (!out[n] || out[n].ratio > ratio)) {
          out[n] = failure;
        }
      }
    }
    return out;
  }

  exports.sharedStart = sharedStart;
  exports.chipName = chipName;
  exports.valueForm = valueForm;
  exports.chipFormula = chipFormula;
  exports.reach = reach;
  exports.contrastFailures = contrastFailures;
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
  exports.contrastPairs = contrastPairs;
  exports.rowText = rowText;
  exports.usedOnPages = usedOnPages;
  exports.standsFor = standsFor;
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
    go: '<path d="M3.5 8h9M9 4.5 12.5 8 9 11.5"/>',
    scrub: '<path d="M5.5 5 2.5 8l3 3M10.5 5l3 3-3 3"/>',
    link: '<path d="M6.5 9.5 9.5 6.5"/><path d="M7 4.5 8.5 3a2.5 2.5 0 0 1 3.5 3.5L10.5 8M9 11.5 7.5 13A2.5 2.5 0 0 1 4 9.5L5.5 8"/>',
    pin: '<path d="M8 14s4.5-4 4.5-7.5a4.5 4.5 0 0 0-9 0C3.5 10 8 14 8 14z"/><circle cx="8" cy="6.5" r="1.5"/>',
    down: '<path d="M5 9.5 8 12.5l3-3"/>',
    warn: '<path d="M8 2.5 14 13H2z"/><path d="M8 6.5v2.7"/><circle cx="8" cy="11.2" r=".8" fill="currentColor" stroke="none"/>',
    tokens:
      '<rect x="2.5" y="2.5" width="5" height="11" rx="1.5"/><path d="M7.5 5.2 10 3.4a1.5 1.5 0 0 1 2.1.4l.5.7a1.5 1.5 0 0 1-.4 2.1L7.5 10M7.5 13.5h4.5a1.5 1.5 0 0 0 1.5-1.5v-1a1.5 1.5 0 0 0-1.5-1.5h-1"/><circle cx="5" cy="11" r=".8" fill="currentColor" stroke="none"/>',
    caret: '<path d="M4.5 6.5 8 10l3.5-3.5"/>',
    eye: '<path d="M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z"/><circle cx="8" cy="8" r="2"/>',
    eyeOff: '<path d="M2 8.5s2.5 3 6 3 6-3 6-3"/><path d="m3.5 10.3-1.2 1.4M6 11.3l-.5 1.7M10 11.3l.5 1.7M12.5 10.3l1.2 1.4"/>',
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
      if (k.startsWith('on')) {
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
    /** The token whose dialog is open, by name: its row is highlighted. */
    let openName = ctx.state().tokenOpen;
    /** The token whose layers are outlined on the canvas (its eye is open), by name. */
    let shownName = ctx.state().tokenShown;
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
    /** The layer map changed while busy: redraw when free. */
    let mapStale = false;
    /** Set while the list is rebuilt: fields taken away then don't write. */
    let redrawing = false;
    /** Fields written, kept as tried until a list says so: spec key → value. */
    const writtenKeys = new Map();
    /** Writes made here, for Undo and Redo: {token, undo, label}. */
    const history = [];
    const redoStack = [];
    /** What is typed in the search of a list of tokens to refer to. */
    let refQuery = '';
    /** Writes asked for and not yet answered, by spec: how they go in the history. */
    const asked = new Map();
    /**
     * The open token's dialog, beside the drawer: `{name, kind, mode, sub}`.
     * `kind` is `edit` or `problem`; `mode` says which editor a colour or
     * number shows (`own` or `refer`) when it isn't the one its value calls
     * for; `sub` is the list open under a typography's part.
     */
    let dialog = openName ? { name: openName, kind: 'edit' } : undefined;
    /** The problems of the tokens, worked out once a draw: name → text. */
    let problemsNow = new Map();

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
    const FONT_ROWS = 60;

    const count = el('span.drawer-count');
    const filter = el('input.drawer-filter-input', {
      type: 'search',
      placeholder: 'Filter by name or value',
      'aria-label': 'Filter tokens by name or value',
      spellcheck: 'false',
    });
    const note = el('div.drawer-note');
    /** The tokens of the layer last clicked on the canvas. */
    const layerBar = el('div.drawer-layer', { hidden: true });
    let chosenLayer;
    const body = el('div.drawer-body', { role: 'tree', 'aria-label': 'Design tokens' });
    const dialogEl = el('div.token-dialog', { role: 'dialog', hidden: true, onkeydown: (e) => dialogKey(e) });
    body.addEventListener('scroll', () => placeDialog());
    root.append(
      el(
        'div.drawer-head',
        {},
        el('div.drawer-title', {}, el('span', {}, 'Tokens'), count),
        el('button.icon-button', { title: 'Close (Esc)', 'aria-label': 'Close the tokens', html: svg('close'), onclick: () => close() }),
      ),
      el('label.drawer-filter', {}, el('span.ico', { html: svg('search') }), filter),
      note,
      layerBar,
      body,
      dialogEl,
    );

    /** A layer clicked on the canvas: the tokens it uses, a click from each. */
    function showLayerTokens(l) {
      chosenLayer = l && (l.tokens || []).length > 0 ? l : undefined;
      layerBar.hidden = !chosenLayer || !list;
      if (layerBar.hidden) {
        layerBar.replaceChildren();
        return;
      }
      const names = chosenLayer.tokens.filter((n) => token(n));
      layerBar.replaceChildren(
        el('div.drawer-layer-head', {}, el('span.mono', { title: chosenLayer.path }, String(chosenLayer.path || '').split('/').slice(-2).join(' / ')), el('span.muted', {}, ` uses ${names.length} token${names.length === 1 ? '' : 's'}`)),
        el(
          'button.icon-button',
          {
            title: 'Hide',
            'aria-label': 'Hide the layer\'s tokens',
            html: svg('close'),
            onclick: () => showLayerTokens(undefined),
          },
        ),
        el(
          'div.used-layers',
          {},
          names.map((n) => el(`button.used-layer.mono${n === openName ? '.chosen' : ''}`, { title: `Open ${n}`, onclick: () => goTo(n) }, n)),
        ),
      );
    }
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

    // ⌘Z / Ctrl+Z undoes the drawer's last write, ⇧ redoes it: not while typing in a field (that's the field's own).
    window.addEventListener('keydown', (e) => {
      if (!isOpen() || !(e.metaKey || e.ctrlKey) || e.altKey || e.key.toLowerCase() !== 'z' || history.length + redoStack.length === 0) {
        return;
      }
      const a = /** @type {HTMLElement} */ (e.target);
      if ((a instanceof HTMLInputElement && a.type !== 'button') || a instanceof HTMLTextAreaElement || a?.isContentEditable) {
        return;
      }
      e.preventDefault();
      undoLast(e.shiftKey);
    });

    function open() {
      root.hidden = false;
      if (ctx.caps().fonts) {
        askFonts();
      }
      ctx.save({ tokens: true });
      ctx.opened(true);
      draw();
      showUses();
    }

    function close() {
      if (!isOpen()) {
        return;
      }
      cancelTrying();
      dialog = undefined;
      openName = undefined;
      ctx.save({ tokenOpen: undefined });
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

    // ---- A token's eye outlines its layers ------------------------------------

    /** Outline the layers of the token whose eye is open; none when it is shut. */
    function showUses() {
      // While a dialog is open the outlines go without the wash, so the colours read true.
      document.body.classList.toggle('tokens-editing', !!dialog && isOpen());
      const t = shownName && list && token(shownName);
      ctx.point(t ? users(ctx.map(), list, shownName) : [], true);
    }

    /** Open or shut a token's eye: one token's layers are outlined at a time. */
    function toggleEye(name) {
      shownName = shownName === name ? undefined : name;
      ctx.save({ tokenShown: shownName });
      for (const b of body.querySelectorAll('.token-eye')) {
        const on = b.dataset.name === shownName;
        b.classList.toggle('on', on);
        b.setAttribute('aria-pressed', String(on));
        b.innerHTML = svg(on ? 'eye' : 'eyeOff');
      }
      showUses();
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
      row.querySelector('.token-mark')?.replaceChildren(mark(t));
      const value = shownValue(t);
      if (t.class === 'typography') {
        const text = row.querySelector('.token-typo');
        if (text) {
          text.textContent = summary(t, value);
        }
      } else if (!t.error) {
        row.querySelector('.token-end')?.replaceChildren(...rowEnd(t, value));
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
      const label = `${t.name}${part ? ` ${PART_LABELS[part].toLowerCase()}` : ''}`;
      const token = spec(def.set, t.name, part, value);
      const undo = before === undefined ? undefined : spec(def.set, t.name, part, before);
      asked.set(token, { entry: undo ? { token, undo, label } : undefined });
      ctx.post({ type: 'setToken', token, undo, label });
    }

    /** Undo the last write made here (`redo`: write it again). */
    function undoLast(redo = false) {
      const from = redo ? redoStack : history;
      const h = from.pop();
      if (!h) {
        ctx.toast({ kind: 'ok', text: redo ? 'Nothing to redo' : 'Nothing to undo' });
        return;
      }
      const token = redo ? h.token : h.undo;
      asked.set(token, { entry: h, isUndo: !redo, isRedo: redo });
      ctx.post({ type: 'setToken', token, label: h.label, isUndo: !redo });
    }

    /** The host's answer to a write. */
    function onWritten(m) {
      const eq = m.token.indexOf('=');
      const k = m.token.slice(0, eq);
      const v = m.token.slice(eq + 1);
      if (m.ok) {
        // The new list comes with the redraw (the file changed): until then
        // the value written stays as tried, so nothing shows the old one.
        trying.set(k, v);
        writtenKeys.set(k, { lists: 0 });
        drafts.delete(k);
        errors.delete(k);
        const how = asked.get(m.token) || { entry: m.undo ? { token: m.token, undo: m.undo, label: m.label } : undefined };
        asked.delete(m.token);
        if (how.isUndo) {
          redoStack.push(how.entry);
        } else if (how.entry) {
          history.push(how.entry);
          if (history.length > 100) {
            history.shift();
          }
          if (!how.isRedo) {
            redoStack.length = 0;
          }
        }
        const mod = /Mac/.test(navigator.platform) ? '⌘' : 'Ctrl+';
        ctx.toast({
          kind: 'ok',
          text: m.text || `Changed ${m.label}`,
          hold: 8000,
          action: how.isUndo ? { label: `Redo (⇧${mod}Z)`, run: () => undoLast(true) } : history.length > 0 ? { label: `Undo (${mod}Z)`, run: () => undoLast() } : undefined,
        });
        const written = token(splitKey(k)[1].split('/')[0]);
        if (written && isOpen()) {
          refreshRow(written);
        }
      } else {
        asked.delete(m.token);
        trying.delete(k);
        errors.set(k, m.text || 'kaku could not write this value.');
        sendTrying();
        draw();
      }
    }

    // ---- Drawing ---------------------------------------------------------------

    /** Whether the drawer is in use: a drag, or a field being typed in. Lists wait for it. */
    function busy() {
      const a = document.activeElement;
      if (dragging) {
        return true;
      }
      if (!(a instanceof HTMLInputElement) || !root.contains(a)) {
        return false;
      }
      if (a.classList.contains('font-search-input')) {
        return true;
      }
      // A field holds the list back only while what is typed in it isn't written.
      const k = a.dataset.key?.startsWith('field:') ? a.dataset.key.slice(6) : undefined;
      return a.classList.contains('field-input') && (k === undefined || drafts.has(k));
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
        // A written value whose list never says it (written another way): two lists on, let go.
        const w = writtenKeys.get(k);
        if (w) {
          w.lists++;
        }
        if ((now !== undefined && String(now).trim() === String(v).trim()) || (w && w.lists > 2)) {
          trying.delete(k);
          drafts.delete(k);
          writtenKeys.delete(k);
        }
      }
      if (isOpen()) {
        mapStale = false;
        draw();
      }
    }

    function takeDeferred() {
      if (busy()) {
        return;
      }
      if (deferred) {
        const m = deferred;
        deferred = undefined;
        take(m);
      } else if (mapStale && isOpen()) {
        mapStale = false;
        draw();
        showUses();
      }
    }
    // A field let go of: the list that waited for it.
    root.addEventListener('focusout', () => setTimeout(takeDeferred, 0));

    /** Tokens by the name in front of their last part (`color.gray.50` → color.gray), in order of first use. */
    function groupsOf(tokens) {
      const groups = new Map();
      for (const t of tokens) {
        const g = t.name.includes('.') ? t.name.slice(0, t.name.lastIndexOf('.')) : '';
        if (!groups.has(g)) {
          groups.set(g, { name: g, tokens: [] });
        }
        groups.get(g).tokens.push(t);
      }
      return [...groups.values()];
    }

    function splitKey(k) {
      const i = k.indexOf(':');
      return [k.slice(0, i), k.slice(i + 1)];
    }

    function draw() {
      if (!isOpen()) {
        return;
      }
      const active = document.activeElement;
      const focusedKey = root.contains(active) ? active?.dataset?.key : undefined;
      const caret = active instanceof HTMLInputElement && focusedKey ? [active.selectionStart, active.selectionEnd, active.scrollLeft] : undefined;
      const scroll = body.scrollTop;
      redrawing = true;
      try {
        body.replaceChildren();
        dialogEl.replaceChildren();
      } finally {
        redrawing = false;
      }
      if (!list) {
        count.textContent = '';
        note.hidden = true;
        dialogEl.hidden = true;
        body.append(el('div.drawer-empty', {}, 'Reading the tokens…'));
        return;
      }
      problemsNow = problems();
      count.textContent = String(list.tokens.length);
      const themeText = themeNote(list);
      note.hidden = !themeText;
      if (themeText) {
        note.replaceChildren(el('span.swatch.split.small', {}, el('i', { style: { background: 'var(--vscode-foreground)' } }), el('i')), themeText);
      }
      if (list.tokens.length === 0) {
        dialogEl.hidden = true;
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
                  dialog = undefined;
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
        // A long section in groups by name (color.gray, color.blue), each
        // foldable; a name only two tokens share needs no heading.
        const groups = groupsOf(shown);
        if (groups.filter((g) => g.tokens.length >= 3).length < 2 || shown.length <= 12) {
          for (const t of shown) {
            body.append(row(t));
          }
          continue;
        }
        for (const g of groups) {
          if (g.tokens.length < 3) {
            for (const t of g.tokens) {
              body.append(row(t));
            }
            continue;
          }
          const gk = `${s.type}|${g.name}`;
          const gFolded = !query && folded.has(gk) && !g.tokens.some((t) => t.name === openName);
          body.append(
            el(
              'button.group-head',
              {
                'aria-expanded': String(!gFolded),
                onclick: () => {
                  if (folded.has(gk)) {
                    folded.delete(gk);
                  } else {
                    folded.add(gk);
                  }
                  ctx.save({ tokensFolded: [...folded] });
                  draw();
                },
              },
              el('span.ico.caret', { html: `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="${gFolded ? 'M6.5 4.5 10 8l-3.5 3.5' : 'M4.5 6.5 8 10l3.5-3.5'}"/></svg>` }),
              el('span.group-label.mono', {}, g.name || 'other'),
              gFolded && s.type === 'color'
                ? el(
                    'span.group-strip',
                    {},
                    g.tokens.slice(0, 12).map((t) => el('i', { style: { background: typeof t.value === 'string' ? cssColor(t.value) : 'transparent' } })),
                  )
                : null,
              el('span.section-count', {}, String(g.tokens.length)),
            ),
          );
          if (!gFolded) {
            body.append(el('div.group-body', { role: 'group', 'aria-label': g.name }, g.tokens.map((t) => row(t))));
          }
        }
      }
      if (query && hidden === list.tokens.length) {
        body.append(
          el(
            'div.drawer-empty',
            {},
            `No token matches “${query.trim()}”. `,
            el('button.link-button', { onclick: () => ((filter.value = ''), (query = ''), draw(), filter.focus()) }, 'Clear the filter'),
          ),
        );
      } else if (query && hidden > 0) {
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
      drawDialog();
      if (focusedKey) {
        const again = root.querySelector(`[data-key="${CSS.escape(focusedKey)}"]`);
        if (again) {
          again.focus();
          if (caret && again instanceof HTMLInputElement) {
            const end = again.value.length;
            again.setSelectionRange(Math.min(caret[0] ?? end, end), Math.min(caret[1] ?? end, end));
            again.scrollLeft = caret[2];
          }
        }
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

    /** A row's tooltip: its value in each theme. */
    function rowTitle(t) {
      if (t.error) {
        return t.error;
      }
      const themes = list.themes || [];
      if (themes.length < 2 || !t.varies) {
        return `${t.name}: ${summary(t)}`;
      }
      return [t.name, ...themes.map((th) => `${th}: ${summary(t, t.values?.[th])}`)].join('\n');
    }

    /** What a row shows after its name: a chip for a reference or a formula, then the value. */
    function rowEnd(t, value) {
      if (t.error) {
        return [el('span.token-value.mono.danger', {}, 'error')];
      }
      const f = fields(t, list.shown)[0];
      const k = f && key(f.def.set, t.name);
      const text = k && trying.has(k) ? trying.get(k) : f?.def.value;
      const form = valueForm(text);
      const out = [];
      if (form === 'ref') {
        const ref = referenceIn(text);
        out.push(el('span.row-chip.mono', { title: `Refers to {${ref}}` }, `→ ${chipName(list, ref)}`));
      } else if (form === 'formula') {
        out.push(el('span.row-chip.mono', { title: String(text).trim() }, chipFormula(list, text)));
      }
      // A colour that names a token shows the chip alone: its swatch is the colour.
      if (!(form === 'ref' && t.class === 'color')) {
        out.push(el('span.token-value.mono', {}, summary(t, value)));
      }
      return out;
    }

    /** Open `name` and its dialog: its editor (`edit`), or what is wrong with it (`problem`). */
    function openDialog(name, kind = 'edit') {
      if (openName !== name) {
        cancelTrying();
        openName = name;
        ctx.save({ tokenOpen: openName });
      }
      dialog = { name, kind };
      draw();
      showUses();
      scrollOpenIntoView();
      placeDialog();
      dialogEl.focus({ preventScroll: true });
    }

    /** Close the dialog and fold its row; what was tried is put back. */
    function closeDialog() {
      const name = dialog?.name ?? openName;
      dialog = undefined;
      openName = undefined;
      ctx.save({ tokenOpen: undefined });
      cancelTrying();
      draw();
      showUses();
      if (name) {
        body.querySelector(`[data-key="row:${CSS.escape(name)}"]`)?.focus();
      }
    }

    /** A click on a row: open its dialog, or close it when it is the one open. */
    function toggleDialog(name) {
      if (dialog?.name === name) {
        closeDialog();
      } else {
        openDialog(name, 'edit');
      }
    }

    function dialogKey(e) {
      if (e.key !== 'Escape') {
        return;
      }
      e.stopPropagation();
      e.preventDefault();
      if (trying.size > 0 || errors.size > 0) {
        cancelTrying();
        draw();
      } else {
        closeDialog();
      }
    }

    function row(t) {
      const isOpen = t.name === openName;
      const value = shownValue(t);
      const typo = t.class === 'typography';
      const problem = problemsNow.get(t.name);
      const warn = problem
        ? el('button.token-warn', {
            title: `${problem}: show the details`,
            'aria-label': `${t.name}: ${problem}. Show the details`,
            tabindex: '-1',
            html: svg('warn'),
            onclick: (e) => {
              e.stopPropagation();
              openDialog(t.name, 'problem');
            },
          })
        : null;
      const on = shownName === t.name;
      // The eye: outline the layers that use it on the canvas, until it is shut again.
      const eye = el('button.icon-button.token-eye' + (on ? '.on' : ''), {
        title: on ? 'Stop showing where it is used' : 'Show where it is used',
        'aria-label': `Show where ${t.name} is used`,
        'aria-pressed': String(on),
        'data-name': t.name,
        tabindex: '-1',
        html: svg(on ? 'eye' : 'eyeOff'),
        onclick: (e) => {
          e.stopPropagation();
          toggleEye(t.name);
        },
      });
      const head = el(
        'div.token-row',
        {
          role: 'treeitem',
          tabindex: '0',
          'data-key': `row:${t.name}`,
          'aria-expanded': String(isOpen),
          title: rowTitle(t),
          onclick: () => toggleDialog(t.name),
          onkeydown: (e) => rowKey(e, t),
        },
        el('span.token-mark', {}, mark(t)),
        typo
          ? el('span.token-name.two', {}, el('span.token-line', {}, el('span.mono', {}, t.name), warn), el('span.token-typo', {}, summary(t, value)))
          : el('span.token-name.mono', {}, t.name),
        typo ? null : warn,
        typo ? null : el('span.token-fill'),
        typo ? null : el('span.token-end', {}, rowEnd(t, value)),
        eye,
      );
      return el(`div.token${isOpen ? '.open' : ''}${t.error ? '.failed' : ''}${dialog?.name === t.name ? '.editing' : ''}`, {}, head);
    }

    /** The open token, as much of it as fits, in view. */
    function scrollOpenIntoView() {
      const box = openName && body.querySelector(`[data-key="row:${CSS.escape(openName)}"]`)?.parentElement;
      if (!box) {
        return;
      }
      const b = box.getBoundingClientRect();
      const view = body.getBoundingClientRect();
      if (b.bottom > view.bottom || b.top < view.top) {
        // Its top in view, and as much under it as there is room for.
        body.scrollTop += b.height > view.height ? b.top - view.top : b.bottom > view.bottom ? b.bottom - view.bottom : b.top - view.top;
      }
    }

    function rowKey(e, t) {
      if (e.target !== e.currentTarget) {
        return;
      }
      const all = rows();
      const i = all.indexOf(/** @type {HTMLElement} */ (e.currentTarget));
      if (e.key === 'ArrowDown' && i < all.length - 1) {
        e.preventDefault();
        all[i + 1].focus();
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        (i > 0 ? all[i - 1] : filter).focus();
      } else if (e.key === 'Enter' || e.key === ' ') {
        // Enter opens a token's dialog, or closes it.
        e.preventDefault();
        toggleDialog(t.name);
      } else if (e.key === 'e' && !e.metaKey && !e.ctrlKey && !e.altKey) {
        // E opens or shuts its eye.
        e.preventDefault();
        toggleEye(t.name);
      } else if (e.key === 'Escape' && openName) {
        // Escape closes the dialog; the next one closes the drawer.
        e.stopPropagation();
        e.preventDefault();
        closeDialog();
      }
    }

    // ---- The dialog -----------------------------------------------------------------

    /** What is wrong with each token now: a value that doesn't work, a text that fails its contrast, a font kaku can't find. */
    function problems() {
      const out = new Map();
      const failing = contrastFailures(ctx.map(), list, (n) => {
        const o = token(n);
        return o ? shownValue(o) : undefined;
      });
      for (const t of list.tokens) {
        if (t.error) {
          out.set(t.name, t.error);
          continue;
        }
        const f = failing[t.name];
        if (f) {
          const against = f.fg === t.name ? `on ${f.bg}` : `under ${f.fg}`;
          out.set(t.name, `Low contrast ${against}: ${(Math.floor(f.ratio * 10) / 10).toFixed(1)}:1, ${f.needed}:1 needed`);
          continue;
        }
        const font = missingFont(t);
        if (font) {
          out.set(t.name, `kaku finds no font called ${font}`);
        }
      }
      return out;
    }

    /** The family a font or typography token names, when kaku can't find it. */
    function missingFont(t) {
      if (!fonts || fonts.google?.error) {
        return undefined;
      }
      const v = t.type === 'font-family' ? t.value : t.class === 'typography' ? t.value?.font : undefined;
      const family = typeof v === 'string' ? v.split(',')[0].trim().replace(/^["']|["']$/g, '') : '';
      return family && fontSource(fonts, family) === 'missing' ? family : undefined;
    }

    /** Where it is written: a click goes to the line (in an editor), or copies it. */
    function lineLink(d) {
      const where = `${d.file ? shortFile(d.file) : fileName}:${d.line}`;
      return el(
        'button.link-button.mono',
        {
          title: ctx.caps().goToLine ? `Show line ${d.line} in the code` : `Copy ${where}`,
          onclick: () =>
            ctx.caps().goToLine
              ? ctx.post({ type: 'reveal', line: d.line, source: d.file || undefined, focus: true })
              : ctx.post({ type: 'copy', text: `${d.file || fileName}:${d.line}`, done: `Copied ${where}` }),
        },
        where,
      );
    }

    /** Lay the dialog beside the drawer, its top level with the open row, inside the drawer's height. */
    function placeDialog() {
      if (!dialog || dialogEl.hidden) {
        return;
      }
      const rowEl = body.querySelector(`[data-key="row:${CSS.escape(dialog.name)}"]`);
      const box = root.getBoundingClientRect();
      const h = dialogEl.offsetHeight;
      const top = rowEl ? rowEl.getBoundingClientRect().top - box.top - 8 : 52;
      dialogEl.style.top = `${Math.round(Math.max(8, Math.min(top, box.height - h - 8)))}px`;
    }

    function drawDialog() {
      const t = dialog && dialog.name === openName ? token(dialog.name) : undefined;
      if (!t) {
        dialog = undefined;
        dialogEl.hidden = true;
        return;
      }
      dialogEl.tabIndex = -1;
      dialogEl.setAttribute('aria-label', t.name);
      const f = fields(t, list.shown)[0];
      const def = f?.def;
      const theme = t.varies && (list.shown || []).length > 0 ? ` · ${list.shown.map(themeName).join(' + ')}` : '';
      dialogEl.append(
        el(
          'div.dialog-head',
          {},
          el('span.dialog-name.mono', { title: t.name }, `${t.name}${theme}`),
          el('button.icon-button.dialog-close', { title: 'Close (Esc)', 'aria-label': 'Close the dialog', html: svg('close'), onclick: () => closeDialog() }),
        ),
      );
      if (dialog.kind === 'problem') {
        dialogEl.append(problemDetails(t, def));
      } else {
        if (def) {
          dialogEl.append(el('div.dialog-where', {}, `${reach(list, def)} · `, lineLink(def)));
          // Another theme's line: a click shows the drawing in that theme, where it is edited.
          for (const o of fields(t, list.shown).slice(1)) {
            const th = !o.shown && ctx.showTheme ? o.themes.find((x) => (list.themes || []).includes(x)) : undefined;
            if (th) {
              dialogEl.append(
                el('div.dialog-where', {}, `${andList(o.themes.map(themeName))} has its own, in the ${o.label} set: `, el('button.link-button', { onclick: () => ctx.showTheme(th) }, `show ${themeName(th)}`)),
              );
            }
          }
          const imported = def.file;
          if (imported && editable()) {
            dialogEl.append(
              el('div.token-imported', {}, el('span.ico', { html: svg('info') }), el('span', {}, `From ${shortFile(imported)}, which this drawing imports: other drawings that import it change too.`)),
            );
          }
        }
        if (t.error) {
          dialogEl.append(el('div.field-error', {}, t.error));
        }
        if (editable() && def) {
          dialogEl.append(editorIn(t, def));
        } else {
          dialogEl.append(readOnly(t));
        }
        const end = foot(t);
        if (end) {
          dialogEl.append(end);
        }
      }
      dialogEl.hidden = false;
      placeDialog();
    }

    /** The values of a token the drawer can't edit: each theme's. */
    function readOnly(t) {
      const themes = list.themes || [];
      const per = el('div.token-themes');
      if (themes.length > 1 && t.varies) {
        for (const path of themes) {
          per.append(el('span.muted', {}, themeName(path)), el('span.mono', {}, summary(t, t.values?.[path])));
        }
      } else {
        per.append(el('span.muted', {}, 'Value'), el('span.mono', {}, t.defs[0] ? written(t.defs[0].value) : summary(t)));
      }
      return per;
    }

    /** Under the editor: the tokens that refer to it, if any. */
    function foot(t) {
      const used = usage(t);
      return used ? el('div.dialog-foot', {}, used) : null;
    }

    /** What is wrong with a token, and how to put it right. */
    function problemDetails(t, def) {
      const box = el('div.dialog-problem');
      if (t.error) {
        box.append(el('div.field-error', {}, t.error));
      }
      const contrastBox = contrastLines(t);
      if (contrastBox) {
        box.append(contrastBox);
      }
      if (def && (t.type === 'font-family' || t.class === 'typography')) {
        const callout = fontCallout(t, def, t.class === 'typography' ? 'font' : undefined);
        if (callout) {
          box.append(callout);
        }
      }
      if (box.children.length === 0) {
        box.append(el('div.field-hint', {}, 'Nothing is wrong with it now.'));
      }
      if (editable() && def) {
        box.append(el('button.link-button.dialog-switch', { onclick: () => openDialog(t.name, 'edit') }, `Edit ${t.name}`));
      }
      return box;
    }

    /** A link that changes the dialog's editor: a colour of its own, or a token to refer to. */
    function switchTo(label, mode, before) {
      return el(
        'button.link-button.dialog-switch',
        {
          onclick: () => {
            before?.();
            if (dialog) {
              dialog.mode = mode;
            }
            draw();
          },
        },
        label,
      );
    }

    /** The editor its value calls for. */
    function editorIn(t, def) {
      if (t.class === 'typography') {
        return typographyParts(t, def);
      }
      const ref = referenceIn(current(t, def));
      const mode = dialog.mode || (ref ? 'refer' : 'own');
      if (t.class === 'color') {
        if (mode === 'refer') {
          return el(
            'div.dialog-editor',
            {},
            tokenChoices(t, def, undefined, {
              candidates: list.tokens.filter((o) => o.class === 'color'),
              chosen: ref,
              noun: 'colour',
              sample: (o) => el('span.swatch', {}, el('i', { style: { background: typeof o.value === 'string' ? cssColor(o.value) : 'transparent' } })),
            }),
            ref
              ? switchTo('Use a colour of its own', 'own', () => {
                  const v = shownValue(t);
                  if (typeof v === 'string') {
                    write(t, def, undefined, v);
                  }
                })
              : switchTo('Back to the picker', 'own'),
          );
        }
        return el('div.dialog-editor', {}, colorEditor(t, def), switchTo('Refer to a token instead', 'refer'));
      }
      switch (t.type) {
        case 'font-weight':
          return weightEditor(t, def);
        case 'text-case':
          return choiceList(t, def, undefined, CASES);
        case 'text-decoration':
          return choiceList(t, def, undefined, DECORATIONS);
        case 'font-family':
          return fontEditor(t, def);
      }
      if (mode === 'refer') {
        const kinds = new Set([t.type, ...(ref && token(ref) ? [token(ref).type] : [])]);
        return el(
          'div.dialog-editor',
          {},
          tokenChoices(t, def, undefined, {
            candidates: list.tokens.filter((o) => kinds.has(o.type)),
            chosen: ref,
            noun: (LABELS[t.type] || t.type).toLowerCase(),
            sample: (o) => numberSample(o),
          }),
          ref
            ? switchTo('Use a value of its own', 'own', () => {
                if (typeof t.value === 'number') {
                  write(t, def, undefined, fmt(t.value));
                }
              })
            : switchTo('Back to its value', 'own'),
        );
      }
      return numberEditor(t, def);
    }

    /** A number token drawn small in a list: a span for a length, a corner for a radius. */
    function numberSample(o) {
      const v = typeof o.value === 'number' ? o.value : 0;
      if (o.type === 'border-radius') {
        return el('span.sample-box', {}, el('span.sample-corner', { style: { borderTopLeftRadius: `${Math.min(14, v)}px` } }));
      }
      if (['spacing', 'sizing', 'dimension', 'letter-spacing', 'font-size'].includes(o.type)) {
        return el('span.sample-box', {}, el('span.sample-span', { style: { width: `${Math.max(2, Math.min(32, v))}px` } }));
      }
      return el('span.sample-box', { html: svg(ICON_OF[o.type] || 'number') });
    }

    /**
     * The tokens a value can refer to, as a list: each one's sample, name
     * and value, the one it names ringed, a search when there are many.
     * A token that refers to this one is greyed: naming it would make a loop.
     */
    function tokenChoices(t, def, part, opts) {
      const loops = standsFor(list, t.name, false);
      const candidates = opts.candidates.filter((o) => o.name !== t.name);
      const k = key(def.set, t.name, part);
      const box = el('div.ref-choices');
      if (candidates.length === 0) {
        box.append(el('div.field-hint', {}, `This drawing has no other ${opts.noun} tokens.`));
        return box;
      }
      const options = el('div.ref-options', { role: 'listbox', 'aria-label': `${opts.noun} tokens` });
      const fill = () => {
        const q = refQuery.trim().toLowerCase();
        const shown = candidates.filter((o) => !q || o.name.toLowerCase().includes(q) || summary(o).toLowerCase().includes(q));
        options.replaceChildren(
          ...shown.map((o) => {
            const looped = loops.has(o.name);
            const chosen = o.name === opts.chosen;
            return el(
              `button.ref-option${chosen ? '.chosen' : ''}`,
              {
                role: 'option',
                'aria-selected': String(chosen),
                'aria-disabled': looped ? 'true' : undefined,
                title: looped ? `${o.name} refers to ${t.name}: naming it would make a loop` : `Refer to {${o.name}}`,
                onclick: () => {
                  if (looped) {
                    return;
                  }
                  if (dialog) {
                    dialog.mode = undefined;
                    dialog.sub = undefined;
                  }
                  write(t, def, part, `{${o.name}}`);
                },
              },
              opts.sample ? opts.sample(o) : null,
              el('span.ref-option-name.mono', {}, o.name),
              el('span.ref-option-value.mono', {}, looped ? `refers to ${chipName(list, t.name)}` : summary(o)),
            );
          }),
        );
        if (shown.length === 0) {
          options.append(el('div.font-note', {}, `No ${opts.noun} token matches “${refQuery.trim()}”.`));
        }
      };
      if (candidates.length > 8) {
        const search = el('input.font-search-input', {
          type: 'search',
          value: refQuery,
          placeholder: `Search ${candidates.length} ${opts.noun} tokens`,
          'aria-label': `Search ${opts.noun} tokens`,
          spellcheck: 'false',
          'data-key': `refsearch:${k}`,
        });
        search.addEventListener('input', () => {
          refQuery = search.value;
          fill();
        });
        search.addEventListener('keydown', (e) => {
          if (e.key === 'Enter') {
            options.querySelector('.ref-option:not([aria-disabled])')?.click();
          }
        });
        box.append(el('label.drawer-filter.font-search', {}, el('span.ico', { html: svg('search') }), search));
      }
      fill();
      box.append(options);
      const problem = errorOf(t, def, part);
      if (problem) {
        box.append(problem);
      }
      return box;
    }

    /** A choice of a few (a case, a decoration), each drawn as it looks; then the tokens of its kind. */
    function choiceList(t, def, part, options) {
      const now = current(t, def, part);
      const box = el('div.dialog-editor');
      const list1 = el('div.ref-options', { role: 'listbox', 'aria-label': PART_LABELS[part] || t.name });
      for (const [value, style] of options) {
        const chosen = now === value;
        list1.append(
          el(
            `button.ref-option.choice${chosen ? '.chosen' : ''}`,
            {
              role: 'option',
              'aria-selected': String(chosen),
              // Pointing at one shows it on the canvas; a click writes it.
              onmouseenter: () => tryValue(t, def.set, part, value),
              onmouseleave: () => untry(t, def.set, part),
              onclick: () => write(t, def, part, value),
            },
            el('span.choice-sample', { style }, 'The quick brown fox'),
            el('span.ref-option-value.mono', {}, value),
          ),
        );
      }
      box.append(list1);
      const type = part ? partClass(part) : t.type;
      const same = list.tokens.filter((o) => o.type === type && o.name !== t.name);
      if (same.length > 0) {
        box.append(
          el('div.field-caption', {}, 'Or refer to a token'),
          tokenChoices(t, def, part, { candidates: same, chosen: referenceIn(now), noun: (LABELS[type] || type).toLowerCase() }),
        );
      }
      const problem = errorOf(t, def, part);
      if (problem) {
        box.append(problem);
      }
      return box;
    }

    // ---- Typography, by part ---------------------------------------------------------

    /** The value a part has when the token doesn't set it: kaku's default. */
    const PART_DEFAULTS = { font: 'Source Sans Pro', size: '14', weight: '400', lh: '1.2', ls: '0', case: 'none', decoration: 'none' };
    /** The token types a part can refer to. */
    const PART_TYPES = {
      font: ['font-family'],
      size: ['font-size', 'dimension'],
      weight: ['font-weight'],
      lh: ['number'],
      ls: ['letter-spacing', 'dimension'],
      case: ['text-case'],
      decoration: ['text-decoration'],
    };

    /** The sample, in the token's style and in the colours of a text that uses it. */
    function typoSample(t) {
      const value = shownValue(t) || {};
      const size = value.size || 16;
      const shownSize = Math.min(32, size);
      const sample = el(
        'div.typo-sample',
        {
          style: {
            fontFamily: cssFont(value.font),
            fontWeight: String(value.weight ?? ''),
            fontSize: `${shownSize}px`,
            letterSpacing: value.ls !== undefined ? `${(value.ls * shownSize) / size}px` : undefined,
            lineHeight: value.lh !== undefined ? String(value.lh) : undefined,
            textTransform: { uppercase: 'uppercase', lowercase: 'lowercase', capitalize: 'capitalize' }[value.case] || undefined,
            textDecoration: { underline: 'underline', 'strike-through': 'line-through' }[value.decoration] || undefined,
          },
        },
        'The quick brown fox',
      );
      const ink = textColours(t.name);
      const box = el('div.typo-sample-box', { style: ink ? { background: ink.bg, color: ink.fg } : {} }, sample);
      if (size > 32) {
        box.append(el('div.field-hint', { style: ink ? { color: 'inherit', opacity: '0.7' } : {} }, `Shown at ${Math.round((32 / size) * 100)}% to fit: ${fmt(size)}px`));
      }
      return box;
    }

    /**
     * A typography's dialog: its sample, then a row for each part. A part
     * written out is a field with the tokens button; a part that names a
     * token is a chip, which opens the list of those tokens.
     */
    function typographyParts(t, def) {
      const box = el('div.typo-editor', {}, typoSample(t));
      const set = def.value && typeof def.value === 'object' ? def.value : {};
      const extra = ['ls', 'case', 'decoration'];
      const parts = ['font', 'size', 'weight', 'lh', ...extra.filter((p) => set[p] !== undefined || dialog.more)];
      for (const part of parts) {
        box.append(partRow(t, def, part));
      }
      if (!dialog.more && extra.some((p) => set[p] === undefined)) {
        box.append(
          el(
            'button.link-button.dialog-switch',
            {
              onclick: () => {
                dialog.more = true;
                draw();
              },
            },
            andList(extra.filter((p) => set[p] === undefined).map((p) => PART_LABELS[p])).replace(/^./, (c) => c.toUpperCase()),
          ),
        );
      }
      return box;
    }

    function toggleSub(name) {
      if (dialog) {
        dialog.sub = dialog.sub === name ? undefined : name;
        refQuery = '';
      }
      draw();
    }

    function partRow(t, def, part) {
      const text = current(t, def, part);
      const form = valueForm(text);
      const value = (shownValue(t) || {})[part];
      const kinds = PART_TYPES[part];
      const candidates = list.tokens.filter((o) => kinds.includes(o.type));
      const label = el('span.part-label', {}, PART_LABELS[part]);
      let field;
      if (form === 'ref') {
        const ref = referenceIn(text);
        field = el(
          'button.part-chip',
          {
            title: `Refers to {${ref}}${token(ref) ? ` = ${summary(token(ref))}` : ''}: the list of those tokens`,
            'aria-expanded': String(dialog.sub === `${part}:tokens`),
            onclick: () => toggleSub(`${part}:tokens`),
          },
          el('span.row-chip.mono', {}, `→ ${chipName(list, ref)}`),
          el('span.part-resolved.mono', {}, value === undefined ? '' : String(part === 'font' ? value : fmt(value))),
        );
      } else if (part === 'case' || part === 'decoration') {
        field = segments(t, def, part, part === 'case' ? CASE_SEGMENTS : DECORATION_SEGMENTS);
      } else {
        const numeric = PART_NUMERIC[part];
        const after = [];
        if (form === 'formula' && value !== undefined) {
          after.push(el('span.field-result.mono', {}, `= ${fmt(value)}`));
        }
        if (text === '') {
          after.push(el('span.field-result', {}, 'not set'));
        }
        if (part === 'font' || part === 'weight') {
          const sub = `${part}:list`;
          after.push(
            el('button.icon-button.field-caret', {
              title: part === 'font' ? 'The fonts kaku can find' : "The font's weights",
              'aria-expanded': String(dialog.sub === sub),
              html: svg('caret'),
              onclick: (e) => {
                e.stopPropagation();
                toggleSub(sub);
              },
            }),
          );
        }
        field = el(
          'div.part-field',
          {},
          textField(t, def, part, {
            numeric,
            label: PART_LABELS[part],
            placeholder: PART_DEFAULTS[part],
            datalist: part === 'font' ? fontList() : undefined,
            parse: numeric
              ? (v) => {
                  const x = typedNumber(v, typeof value === 'number' ? value : undefined);
                  return x === undefined ? v.trim() : fmt(x);
                }
              : undefined,
            after: after.length > 0 ? el('span.field-after', {}, after) : undefined,
          }),
        );
      }
      const refer =
        form !== 'value' || candidates.length === 0
          ? el('span.tokens-gap')
          : el('button.icon-button.tokens-button', {
              title: `Refer to a ${(LABELS[kinds[0]] || kinds[0]).toLowerCase()} token instead`,
              'aria-label': `Refer the ${PART_LABELS[part].toLowerCase()} to a token`,
              'aria-expanded': String(dialog.sub === `${part}:tokens`),
              html: svg('tokens'),
              onclick: () => toggleSub(`${part}:tokens`),
            });
      const box = el('div.part', {}, el('div.part-row', {}, label, field, refer));
      if (form !== 'ref') {
        const problem = errorOf(t, def, part);
        if (problem) {
          box.append(problem);
        }
      }
      if (dialog.sub === `${part}:tokens`) {
        box.append(
          el(
            'div.part-sub',
            {},
            tokenChoices(t, def, part, {
              candidates,
              chosen: referenceIn(text),
              noun: (LABELS[kinds[0]] || kinds[0]).toLowerCase(),
              sample: part === 'font' ? (o) => el('span.glyph', { style: { fontFamily: cssFont(String(o.value)) } }, 'Ag') : part === 'weight' ? (o) => el('span.glyph', { style: { fontWeight: String(o.value) } }, 'Aa') : (o) => numberSample(o),
            }),
            form === 'ref' && value !== undefined
              ? switchTo('Use a value of its own', undefined, () => {
                  dialog.sub = undefined;
                  write(t, def, part, part === 'font' ? String(value) : fmt(value));
                })
              : null,
          ),
        );
      } else if (dialog.sub === 'font:list' && part === 'font' && ctx.caps().fonts) {
        const callout = fontCallout(t, def, 'font');
        box.append(el('div.part-sub', {}, callout, fontPicker(t, def, 'font', usedFonts())));
      } else if (dialog.sub === 'weight:list' && part === 'weight') {
        box.append(el('div.part-sub', {}, weightEditor(t, def, 'weight', (shownValue(t) || {}).font)));
      }
      return box;
    }

    /** A datalist of the drawing's fonts, for typing a family. */
    function fontList() {
      const id = 'fonts-font';
      let dl = document.getElementById(id);
      if (!dl) {
        dl = el('datalist', { id });
        root.append(dl);
      }
      dl.replaceChildren(...usedFonts().map((f) => el('option', { value: f })));
      return id;
    }

    /**
     * Where a token is used: the layers on this page (each a click away on
     * the canvas), the other pages, and the tokens that refer to it.
     */
    /** The tokens that refer to this one, each a click from its dialog: the eye shows the layers. */
    function usage(t) {
      const refs = referrers(list, t.name);
      if (refs.length === 0) {
        return null;
      }
      const box = el('div.token-used');
      const r = el('div', {});
      refs.forEach((n, i) => r.append(i > 0 ? ', ' : '', el('button.link-button.mono', { onclick: () => goTo(n) }, n)));
      r.append(` ${refs.length === 1 ? 'refers' : 'refer'} to it.`);
      box.append(r);
      return box;
    }

    function shortFile(f) {
      return String(f).split(/[\\/]/).slice(-2).join('/');
    }

    // ---- Editors -----------------------------------------------------------------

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
        // A field taken away by a redraw writes nothing: the list comes back with what was typed.
        if (committed || redrawing || !drafts.has(k)) {
          return;
        }
        committed = true;
        const v = opts.parse ? opts.parse(input.value) : input.value;
        write(t, def, part, v);
      };
      input.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          commit();
        } else if (e.key === 'Escape') {
          committed = true;
          if (drafts.has(k)) {
            e.stopPropagation();
            untry(t, def.set, part);
            const was = part ? def.value?.[part] : def.value;
            input.value = was === undefined || was === null ? '' : String(was);
            input.removeAttribute('aria-invalid');
          }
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
      if (ref && !errors.has(k) && document.activeElement?.dataset?.key !== `field:${k}`) {
        // The reference reads as a chip; a click anywhere on it types over it,
        // and the arrow beside it opens the token it refers to.
        const edit = () => {
          box.classList.remove('has-ref');
          input.classList.remove('behind');
          chip.remove();
          input.focus();
          input.select();
        };
        const chip = el(
          'span.ref-chip.mono',
          {
            title: `Refers to {${ref}}${token(ref) ? ` = ${summary(token(ref))}` : ''}. Click to type another value.`,
          },
          `{${ref}}`,
        );
        input.classList.add('behind');
        box.classList.add('has-ref');
        box.addEventListener('click', (e) => {
          if (box.classList.contains('has-ref') && !(/** @type {HTMLElement} */ (e.target).closest('.ref-go'))) {
            edit();
          }
        });
        input.addEventListener('focus', () => {
          if (box.classList.contains('has-ref')) {
            edit();
          }
        });
        box.append(chip);
        if (token(ref)) {
          box.append(
            el('button.ref-go.icon-button', {
              title: `Open ${ref}`,
              'aria-label': `Open the token ${ref}`,
              html: svg('go'),
              onclick: (e) => {
                e.stopPropagation();
                goTo(ref);
              },
            }),
          );
        }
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

    /** Open `name`'s dialog from elsewhere (a chip, a layer's tokens), its section unfolded and the filter cleared. */
    function goTo(name) {
      const t = token(name);
      if (!t) {
        return;
      }
      query = '';
      filter.value = '';
      folded.delete(t.type);
      ctx.save({ tokensFolded: [...folded] });
      openDialog(name, 'edit');
      if (chosenLayer) {
        showLayerTokens(chosenLayer);
      }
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
        // The outlines would stand between the eye and the value being dragged.
        document.body.classList.add('tokens-dragging');
        move(e);
        const onMove = (ev) => move(ev);
        const onUp = () => {
          target.removeEventListener('pointermove', onMove);
          target.removeEventListener('pointerup', onUp);
          target.removeEventListener('pointercancel', onUp);
          dragging = false;
          document.body.classList.remove('tokens-dragging');
          done();
          takeDeferred();
        };
        target.addEventListener('pointermove', onMove);
        target.addEventListener('pointerup', onUp);
        target.addEventListener('pointercancel', onUp);
      });
    }

    // Colour ---------------------------------------------------------------------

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
      if (ref) {
        box.append(el('div.field-hint', {}, `Picking a colour replaces the reference {${ref}}.`));
      }
      if (errors.has(k)) {
        box.append(errorOf(t, def));
      }
      place();
      return box;
    }

    /**
     * Contrast where the colour meets text: for each text whose colour is
     * a token, the layer painted under it (the topmost shape before it
     * that covers it and has a fill); a pair when either is this colour
     * (or a token standing for it). Graded in each theme where it differs.
     */
    /** The text and background colours of the first text on the page that uses `name`, as CSS. */
    function textColours(name) {
      const map = ctx.map();
      if (!map || !map.layers) {
        return undefined;
      }
      const i = map.layers.findIndex((l) => l.kind === 'text' && (l.tokens || []).includes(name) && l.fillToken);
      if (i < 0) {
        return undefined;
      }
      const under = underLayer(map.layers, i);
      const fg = token(map.layers[i].fillToken)?.value;
      const bg = under ? (under.fillToken ? token(under.fillToken)?.value : under.fill) : undefined;
      return typeof fg === 'string' && typeof bg === 'string' ? { fg: cssColor(fg), bg: cssColor(bg) } : undefined;
    }

    function contrastLines(t) {
      const pairs = contrastPairs(ctx.map(), list, t.name);
      if (pairs.length === 0) {
        return undefined;
      }
      const box = el('div.contrast', {}, el('div.field-caption', {}, 'Contrast where it meets text'));
      const themes = list.themes && list.themes.length > 0 ? list.themes : [undefined];
      const shown = list.shown || [];
      const valueIn = (name, theme) => {
        if (name === t.name && (theme === undefined || shown.includes(theme))) {
          return shownValue(t);
        }
        const o = token(name);
        return o ? (theme !== undefined ? o.values?.[theme] ?? o.value : o.value) : undefined;
      };
      for (const p of pairs.slice(0, 6)) {
        const grades = [];
        const seen = new Set();
        // The theme shown first, then the others where the ratio differs.
        const order = [...themes.filter((x) => x === undefined || shown.includes(x)), ...themes.filter((x) => x !== undefined && !shown.includes(x))];
        for (const theme of order) {
          const fg = parseHex(String(valueIn(p.fg, theme) ?? ''))?.hex;
          const bg = parseHex(String(p.bgToken ? valueIn(p.bgToken, theme) ?? '' : p.bgHex ?? ''))?.hex;
          if (!fg || !bg) {
            continue;
          }
          const r = Math.round(contrast(fg, bg) * 10) / 10;
          if (seen.has(r)) {
            continue;
          }
          seen.add(r);
          grades.push({ theme, r });
        }
        if (grades.length === 0) {
          continue;
        }
        const label = p.bgToken === undefined ? `${p.fg} on ${p.bgHex}` : p.role === 'background' ? `${p.fg} text on it` : `on ${p.bgToken}`;
        const chips = el('span.grades');
        for (const g of grades.slice(0, 3)) {
          const grade = g.r >= 7 ? 'AAA' : g.r >= 4.5 ? 'AA' : g.r >= 3 ? 'AA large' : 'low';
          chips.append(
            el(
              `span.grade${g.r >= 4.5 ? '.good' : g.r >= 3 ? '.fair' : '.poor'}`,
              { title: `${g.theme ? `${themeName(g.theme)}: ` : ''}${g.r.toFixed(1)}:1 (${grade}; 4.5:1 for body text, 3:1 for large)` },
              `${grades.length > 1 && g.theme ? `${themeName(g.theme)} ` : ''}${g.r.toFixed(1)} · ${grade}`,
            ),
          );
        }
        box.append(el('div.contrast-line', {}, el('span.contrast-name.mono', { title: label }, label), chips));
      }
      return box.children.length > 1 ? box : undefined;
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
      // A formula keeps its text, with the result beside it, and is never
      // dragged: a drag would write a number over the tokens it names.
      const formula = n === undefined && !!text && !referenceIn(text);
      if (formula) {
        field.append(el('span.field-result.mono', {}, `= ${summary(t)}`));
      }

      const set = (x, final) => {
        if (formula) {
          return;
        }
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
        box.append(opacityVisual(t, resolved, set, (f) => (redraw = f)));
      } else if (t.type === 'rotation') {
        box.append(rotationVisual(resolved, set, (f) => (redraw = f)));
      } else if (t.type === 'stroke-width') {
        box.append(choices(t, def, [0.5, 1, 1.5, 2, 3], (v) => el('span.stroke-sample', { style: { height: `${v}px` } }), resolved));
      }
      if (formula && box.lastChild) {
        box.lastChild.classList.add('fixed');
        box.lastChild.title = 'A formula: edit it as text';
        const said = box.lastChild.querySelector('.visual .field-hint');
        if (said) {
          said.textContent = 'A formula: drawn, not dragged';
        }
      }
      const ref = referenceIn(text);
      const hint = formula
        ? 'A formula: edit it as text, Enter writes it'
        : `↑↓ ±1, ⇧ ±10, ⌥ ±0.1; +4 or *1.5 does the maths${snaps ? '; drags snap to 4 (⌥: free)' : ''}`;
      // The tokens button: refer to a token of its kind instead.
      const others = list.tokens.filter((o) => o.type === t.type && o.name !== t.name);
      const refer =
        others.length > 0 && !formula
          ? el('button.icon-button.tokens-button', {
              title: `Refer to a ${(LABELS[t.type] || t.type).toLowerCase()} token instead`,
              'aria-label': 'Refer to a token instead',
              html: svg('tokens'),
              onclick: () => {
                if (dialog) {
                  dialog.mode = 'refer';
                }
                draw();
              },
            })
          : null;
      // The handle left of the field: drag it sideways to scrub the value.
      const scrub = el('span.scrub', { title: 'Drag sideways to change the value', 'aria-hidden': 'true', html: svg('scrub') });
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
      box.append(el('div.number-row', {}, formula ? null : scrub, field, refer), el('div.field-hint', {}, hint));
      const problem = errorOf(t, def);
      if (problem) {
        box.append(problem);
      }
      // Two tokens of a type with one value: one may be meant to refer to the other.
      const same = n !== undefined && !ref ? scaleOf(t).filter((p) => p.name !== t.name && p.value === n) : [];
      if (same.length > 0) {
        box.append(el('div.field-hint.warn', {}, `The same as ${same.map((p) => p.name).join(', ')}: refer to it instead, if it is meant to stay the same.`));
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
      return el('div.visual', {}, area, el('div', {}, label, el('div.field-hint', {}, 'Drag the corner (drawn at 2×)')));
    }

    /** A gap to drag wider, and the spacing scale under it. */
    function spacingVisual(t, value, set, onRedraw) {
      const scale = scaleOf(t);
      const max = Math.max(64, ...scale.map((s) => s.value * 1.25), value * 1.5);
      const gap = el('div.gap', {}, el('span.gap-label.mono'));
      const handle = el('div.gap-handle', { title: 'Drag the edge; it snaps to 4' });
      const blocks = el('div.gap-blocks', {}, el('div.gap-block'), gap, handle, el('div.gap-block'));
      const track = el('div.scale-track', {}, el('div.scale-fill'), el('div.scale-knob'));
      let lastLabel = -Infinity;
      for (const s of scale) {
        const at = (s.value / max) * 100;
        // A name only where it has room: ticks close together keep theirs in the tooltip.
        const room = at - lastLabel >= 9;
        if (room) {
          lastLabel = at;
        }
        track.append(el('span.scale-tick', { style: { left: `${at}%` }, title: `${s.name}: ${fmt(s.value)}` }, room ? el('span.mono', {}, s.short) : null));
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

    function opacityVisual(t, value, set, onRedraw) {
      const percent = value > 1;
      const frac = percent ? value / 100 : value;
      const sample = el('span.swatch.checker.large', {}, el('i', { style: { background: 'var(--vscode-foreground)' } }));
      const label = el('div.big-value', {});
      const track = el('div.scale-track', {}, el('div.scale-fill'), el('div.scale-knob'));
      // A tick for each of the other opacity tokens.
      for (const s of scaleOf(t)) {
        if (s.name !== t.name) {
          const at = clamp01(s.value > 1 ? s.value / 100 : s.value) * 100;
          track.append(el('span.scale-tick', { style: { left: `${at}%` }, title: `${s.name}: ${fmt(s.value)}` }, el('span.mono', {}, s.short)));
        }
      }
      const redraw = (v) => {
        const f = clamp01(percent ? v / 100 : v);
        sample.firstChild.style.opacity = String(f);
        track.children[0].style.width = track.children[1].style.left = `${f * 100}%`;
        label.textContent = `${Math.round(f * 100)}%`;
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
      return el('div.spacing-visual', {}, el('div.visual', {}, sample, el('div', {}, label, el('div.field-hint', {}, 'Drag the slider'))), track);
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
          // 0° is up and clockwise is positive, as rotate= is: a turn left of up is negative.
          const deg = a > 180 ? a - 360 : a;
          last = e.shiftKey ? Math.round(deg / 15) * 15 : Math.round(deg);
          set(last, false);
        },
        () => set(last, true),
      );
      return el('div.visual.row', {}, dial, el('div', {}, label, el('div.field-hint', {}, 'Turn it · ⇧ 15°')));
    }

    /** A row of fixed choices that write a value: stroke widths. */
    function choices(t, def, values, sample, now) {
      const box = el('div.seg-row');
      for (const v of values) {
        box.append(
          el(
            `button.seg-choice${v === now ? '.chosen' : ''}`,
            {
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
      // A typography's font can refer to a font-family token: those first.
      const familyTokens = list.tokens.filter((o) => o.type === 'font-family' && o.name !== t.name);
      const ref = referenceIn(current(t, def, part));
      if (part && familyTokens.length > 0) {
        box.append(
          el(
            'div.presets',
            {},
            familyTokens.map((o) =>
              el(
                `button.preset${ref === o.name ? '.chosen' : ''}`,
                { title: `Refer to {${o.name}} (${o.value})`, onclick: () => write(t, def, part, `{${o.name}}`) },
                el('span.mono', {}, o.name.split('.').pop()),
                el('small', { style: { fontFamily: cssFont(String(o.value)) } }, String(o.value)),
              ),
            ),
          ),
        );
      }
      if (ctx.caps().fonts) {
        const callout = fontCallout(t, def, part);
        if (callout) {
          box.append(callout);
        }
        if (ref) {
          box.append(el('div.field-hint', {}, `Picking a font below replaces the reference {${ref}}; to change ${ref} everywhere, open it.`));
        }
        box.append(fontPicker(t, def, part, used));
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
            rows.push(
              el(
                'button.font-row',
                {
                  role: 'option',
                  'aria-selected': String(chosen),
                  title: r.source === 'google' ? `${r.family}: from Google Fonts` : r.family,
                  onclick: () => write(t, def, part, r.family),
                },
                name,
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
      box.append(el('div.field-caption', {}, 'Click a font to use it.'));
      requestAnimationFrame(() => {
        listBox.scrollTop = fontScroll;
      });
      return box;
    }

    // Typography ----------------------------------------------------------------

    // ---- Wiring ------------------------------------------------------------------

    return {
      take,
      written: onWritten,
      fonts: takeFonts,
      fontFace: takeFace,
      open,
      close,
      isOpen,
      /** A layer was clicked on the canvas (none: undefined). */
      layerChosen: (l) => {
        if (isOpen()) {
          showLayerTokens(l);
        }
      },
      toggle: () => (isOpen() ? close() : open()),
      /** The layer map changed: the counts and outlines with it. */
      mapChanged: () => {
        if (!isOpen()) {
          return;
        }
        if (busy()) {
          // Not under a drag or a field being typed in: after.
          mapStale = true;
          return;
        }
        draw();
        showUses();
      },
      /** Escape anywhere closes the drawer, unless an editor took it. */
      escape: () => {
        if (isOpen() && dialog) {
          closeDialog();
          return true;
        }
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
  /** A text case's and a decoration's values, each with how it looks. */
  const CASES = [
    ['none', {}],
    ['uppercase', { textTransform: 'uppercase' }],
    ['lowercase', { textTransform: 'lowercase' }],
    ['capitalize', { textTransform: 'capitalize' }],
  ];
  const DECORATIONS = [
    ['none', {}],
    ['underline', { textDecoration: 'underline' }],
    ['strike-through', { textDecoration: 'line-through' }],
  ];
  /** The same, as segments in a typography's row. */
  const CASE_SEGMENTS = [
    ['none', 'None'],
    ['uppercase', 'AA'],
    ['lowercase', 'aa'],
    ['capitalize', 'Aa'],
  ];
  const DECORATION_SEGMENTS = [
    ['none', 'None'],
    ['underline', 'U'],
    ['strike-through', 'S'],
  ];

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

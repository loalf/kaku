// kaku serve's stand-in for VS Code. The preview (preview.js) talks to its
// host in messages, as in the extension's webview; here the host is this
// script, which asks the server for what the extension asks the CLI:
// renders, the page and theme lists, lint's findings, the design tokens
// (and writes a token's new value) and the fonts kaku can find. It redraws when
// the server says the file changed, and lists the findings when the
// problems badge is clicked. It copies and exports what the right-click
// menu asks for: the server saves an export where the app says, or sends
// it back to download. It runs before preview.js.
//
// The website's examples use it too, with no server: there `config.data`
// is a folder of the answers, worked out when the site was built
// (site/build.py), and `index.json` there says which file answers what.
(function () {
  const config = JSON.parse(document.getElementById('kaku-config').textContent);
  /** The website: answers from files, nothing to export or redraw. */
  const fixed = Boolean(config.data);
  let index;
  const storageKey = `kaku-serve:${config.path}`;

  /** The page or board shown (an id), and the theme; none for the defaults. */
  let target;
  let theme;
  let ready = false;
  /** Whether the last list had the pages and boards: not when it didn't compile. */
  let listed = false;
  let themes = [];
  let activeTheme;
  /** Token values the Tokens drawer is trying, not yet written: `SET:NAME=VALUE`. */
  let trying = [];
  /** The requests under way, so that a newer one replaces them. */
  const pending = {};

  // ---- The API preview.js expects ------------------------------------------

  const api = {
    getState() {
      try {
        return JSON.parse(localStorage.getItem(storageKey) || 'null') || undefined;
      } catch {
        return undefined;
      }
    },
    setState(s) {
      try {
        localStorage.setItem(storageKey, JSON.stringify(s));
      } catch {
        // Private windows may refuse: the page still works, it only forgets.
      }
    },
    // Asynchronous both ways, as in VS Code; but a copy is made at once,
    // while the click that asked for it still lets the page use the
    // clipboard.
    postMessage(m) {
      if (m?.type === 'copy') {
        copy(m.text, m.done);
        return;
      }
      setTimeout(() => receive(m), 0);
    },
  };
  window.acquireVsCodeApi = () => api;

  function send(message) {
    setTimeout(() => window.dispatchEvent(new MessageEvent('message', { data: message })), 0);
  }

  // The preview's styles follow VS Code's theme classes.
  const dark = window.matchMedia('(prefers-color-scheme: dark)');
  function followScheme() {
    document.body.classList.toggle('vscode-dark', dark.matches);
    document.body.classList.toggle('vscode-light', !dark.matches);
  }
  followScheme();
  dark.addEventListener('change', followScheme);

  function state() {
    return { uri: config.path, target, theme };
  }

  function receive(m) {
    switch (m.type) {
      case 'ready':
        ready = true;
        // The website names the view an example starts on.
        target = m.saved?.target ?? config.target;
        // A --theme given to kaku serve wins over the one last shown.
        theme = config.theme ?? m.saved?.theme;
        send({
          type: 'init',
          state: state(),
          capabilities: fixed
            ? { goToLine: false, revealFile: false, penpot: false, detail: false, exports: false }
            : { goToLine: false, revealFile: config.saves, penpot: config.kaku, detail: true, editTokens: config.kaku, fonts: config.kaku },
        });
        refresh();
        break;
      case 'target':
        target = m.id || undefined;
        send({ type: 'state', state: state() });
        render();
        break;
      case 'theme':
        theme = m.name || undefined;
        send({ type: 'state', state: state() });
        render();
        lint();
        void tokens();
        break;
      case 'showProblems':
        toggleFindings();
        break;
      case 'export':
        void exportAs(m.format, m.node, m.name);
        break;
      case 'detail':
        void detail(m);
        break;
      case 'tryTokens':
        trying = Array.isArray(m.tokens) ? m.tokens.map(String) : [];
        void tryNow();
        break;
      case 'setToken':
        void setToken(m);
        break;
      case 'fonts':
        void fonts();
        break;
      case 'fontSample':
        void fontSample(m.family);
        break;
      case 'copyFont':
        void copyFont(m.family);
        break;
      case 'openFonts':
        void openFonts();
        break;
      case 'revealFile':
        act('/api/reveal', { path: m.path }).catch(() => toast('error', STOPPED));
        break;
      case 'openSource':
        if (config.source) {
          window.open(config.source, '_blank', 'noopener');
        }
        break;
      // 'reveal' and 'select' show the code: there is no editor here.
    }
  }

  // ---- The right-click menu's copies and exports ----------------------------

  function toast(kind, text, path) {
    send({ type: 'toast', kind, text, path });
  }

  async function copy(text, done) {
    try {
      await navigator.clipboard.writeText(text);
      toast('ok', done);
      return;
    } catch {
      // Not allowed here: the older way, still within the click.
    }
    const area = document.createElement('textarea');
    area.value = text;
    area.style.position = 'fixed';
    area.style.opacity = '0';
    document.body.append(area);
    area.select();
    const copied = document.execCommand('copy');
    area.remove();
    toast(copied ? 'ok' : 'error', copied ? done : 'Could not copy: the clipboard is not available here');
  }

  /** POST to `path`, as only this page may (see Shared::respond in mod.rs). */
  async function act(path, params) {
    const url = new URL(path, location.href);
    for (const [k, v] of Object.entries(params)) {
      if (v !== undefined && v !== null && v !== '') {
        url.searchParams.set(k, v);
      }
    }
    const response = await fetch(url, { method: 'POST', headers: { 'X-Kaku': '1' }, cache: 'no-store' });
    return response.json();
  }

  const EXTENSIONS = { png: 'png', jpeg: 'jpg', svg: 'svg', penpot: 'penpot', figma: 'figma.json' };

  async function exportAs(format, node, name) {
    const file = `${name}.${EXTENSIONS[format] ?? format}`;
    // The app's save dialog comes first; a download has nothing to wait for.
    if (!config.saves) {
      toast('busy', `Exporting ${file}…`);
    }
    let r;
    try {
      // An image of no layer is of what the page shows: its page or board.
      const image = format === 'png' || format === 'jpeg' || format === 'svg';
      r = await act('/api/export', { format, node: node ?? (image ? target : undefined), name, theme });
    } catch {
      toast('error', STOPPED);
      return;
    }
    if (r.cancelled) {
      toast('none');
    } else if (!r.ok) {
      toast('error', `Could not export ${file}: ${(r.place?.message ?? r.text ?? '').split('\n')[0]}`);
    } else if (r.path) {
      toast('ok', `Exported ${r.file}`, r.path);
    } else {
      download(r.file, r.mime, r.data);
      toast('ok', `Downloaded ${r.file}`);
    }
  }

  /** Have the browser save `data` (base64) as `file`. */
  function download(file, mime, data) {
    const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
    const url = URL.createObjectURL(new Blob([bytes], { type: mime }));
    const a = document.createElement('a');
    a.href = url;
    a.download = file;
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
  }

  // ---- Asking the server ---------------------------------------------------

  /**
   * GET `path` with `params` as JSON; undefined when a newer `path` replaced
   * it. The token values being tried go with every request.
   */
  async function ask(path, params) {
    if (fixed) {
      return answer(path, params);
    }
    pending[path]?.abort();
    const abort = (pending[path] = new AbortController());
    const url = new URL(path, location.href);
    for (const [k, v] of Object.entries(params)) {
      if (v !== undefined && v !== null && v !== '') {
        url.searchParams.set(k, v);
      }
    }
    for (const t of trying) {
      url.searchParams.append('token', t);
    }
    try {
      const response = await fetch(url, { signal: abort.signal, cache: 'no-store' });
      const body = await response.json();
      return abort.signal.aborted ? undefined : body;
    } catch (e) {
      if (abort.signal.aborted) {
        return undefined;
      }
      throw e;
    } finally {
      if (pending[path] === abort) {
        delete pending[path];
      }
    }
  }

  /** On the website: the file built for `path` with `params`, or a stand-in for one not built. */
  async function answer(path, params) {
    const get = async (file) => {
      const response = await fetch(new URL(file, new URL(config.data, location.href)));
      if (!response.ok) {
        throw new Error(`${file}: ${response.status}`);
      }
      return response.json();
    };
    index ??= await get('index.json');
    const key = `${params.target ?? ''}|${params.theme ?? ''}`;
    const file = {
      '/api/lists': index.lists,
      '/api/lint': index.lint[params.theme ?? ''],
      '/api/tokens': index.tokens?.[params.theme ?? ''],
      '/api/render': index.render[key],
    }[path];
    if (!file) {
      return path === '/api/render'
        ? { ok: false, text: 'This view was not drawn for the website. Open the drawing with kaku serve to see it.' }
        : { error: 'not built' };
    }
    return get(file);
  }

  const STOPPED = fixed
    ? 'The drawing could not be loaded. Check the connection and reload the page.'
    : 'kaku serve has stopped. Run it again to see the drawing.';

  function refresh() {
    void list();
    void render();
    void lint();
    void tokens();
  }

  /**
   * The drawing's tokens, for the Tokens drawer: none for a .penpot file;
   * on the website, those the site was built with, to read only.
   */
  async function tokens() {
    if (!config.kaku) {
      return;
    }
    let r;
    try {
      r = await ask('/api/tokens', { theme });
    } catch {
      return;
    }
    // A drawing that doesn't parse keeps its last list.
    if (r?.ok) {
      send({ type: 'tokens', list: r, file: config.file });
    }
  }

  /**
   * Draw the values tried. One drawing at a time, each finished, then the
   * latest values: a drag over a drawing slower than the pointer still
   * shows on the canvas as it goes, where cancelling each for the next
   * would show nothing until the drag ends.
   */
  let tryRunning = false;
  let tryAgain = false;
  async function tryNow() {
    if (tryRunning) {
      tryAgain = true;
      return;
    }
    tryRunning = true;
    try {
      await Promise.all([render(), tokens()]);
    } finally {
      tryRunning = false;
      if (tryAgain) {
        tryAgain = false;
        void tryNow();
      }
    }
  }

  /** Write a token's value, as the drawer asks: the server changes its line. */
  async function setToken(m) {
    let r;
    try {
      r = await act('/api/tokens/edit', { token: m.token });
    } catch {
      r = { ok: false, text: STOPPED };
    }
    // Once written the file says it: nothing left to try for it.
    const key = String(m.token).split('=')[0];
    trying = trying.filter((t) => t.split('=')[0] !== key);
    send({
      type: 'tokenSet',
      ok: !!r.ok,
      text: r.ok ? (m.isUndo ? `Put back ${m.label}` : `Changed ${m.label}${r.file ? ` in ${r.file.split(/[\\/]/).pop()}` : ''}`) : r.text,
      token: m.token,
      undo: m.isUndo ? undefined : m.undo,
      label: m.label,
    });
  }

  // ---- Fonts, for the Tokens drawer's font picker -----------------------------

  /** GET `path` as JSON, beside the other requests: none replaces another. */
  async function get(path, params) {
    const url = new URL(path, location.href);
    for (const [k, v] of Object.entries(params)) {
      url.searchParams.set(k, v);
    }
    const response = await fetch(url, { cache: 'no-store' });
    return response.json();
  }

  /** The fonts kaku can find for the drawing: its folders, Google Fonts, this computer. */
  async function fonts() {
    try {
      send({ type: 'fontList', list: await get('/api/fonts', {}) });
    } catch {
      // The picker keeps saying it is looking.
    }
  }

  /** A font file to show `family`'s name in its own face. */
  async function fontSample(family) {
    let r;
    try {
      r = await get('/api/fonts/sample', { family });
    } catch {
      r = { ok: false };
    }
    send({ type: 'fontFace', family, ok: !!r.ok, data: r.data });
  }

  async function copyFont(family) {
    toast('busy', `Copying ${family} into fonts/…`);
    let r;
    try {
      r = await act('/api/fonts/copy', { family });
    } catch {
      toast('error', STOPPED);
      return;
    }
    if (r.ok) {
      toast('ok', `Copied ${family} into fonts/: ${r.files} file${r.files === 1 ? '' : 's'}`);
      void fonts();
    } else {
      toast('error', `Could not copy ${family}: ${r.text}`);
    }
  }

  async function openFonts() {
    let r;
    try {
      r = await act('/api/fonts/open', {});
    } catch {
      toast('error', STOPPED);
      return;
    }
    if (!r.ok && r.dir) {
      // No file manager to show it in: say where it is.
      toast('ok', `The fonts folder is ${r.dir}`);
    } else if (!r.ok) {
      toast('error', r.text);
    }
  }

  async function render() {
    send({ type: 'busy' });
    const started = performance.now();
    let r;
    try {
      r = await ask('/api/render', { target, theme });
    } catch {
      send({ type: 'error', text: STOPPED });
      return;
    }
    if (!r) {
      return;
    }
    if (r.ok) {
      send({
        type: 'image',
        format: r.format,
        data: r.data,
        scale: r.layers?.scale,
        layers: r.layers,
        ms: Math.round(performance.now() - started),
      });
      if (!listed) {
        // Opened broken, or fixed since: it has pages and boards now.
        void list();
      }
    } else {
      send({ type: 'error', text: r.text, place: r.place ?? undefined });
    }
  }

  /** A closer look at the area `m` asks for, for the page to lay over its picture. */
  async function detail(m) {
    let r;
    try {
      r = await ask('/api/detail', { x: m.x, y: m.y, w: m.w, h: m.h, scale: m.scale, target, theme });
    } catch {
      return;
    }
    if (r?.ok) {
      send({ type: 'detail', id: m.id, gen: m.gen, data: r.data, area: r.area });
    }
  }

  async function list() {
    let r;
    try {
      r = await ask('/api/lists', { theme });
    } catch {
      return;
    }
    if (!r) {
      return;
    }
    // A drawing that doesn't compile keeps its last lists.
    const targets = r.targets ?? undefined;
    listed = targets !== undefined;
    if (r.themes) {
      themes = r.themes;
      activeTheme = r.active ?? undefined;
    }
    let gone = false;
    if (targets && target && !targets.some((t) => t.id === target)) {
      target = undefined;
      gone = true;
    }
    if (r.themes && theme && !themes.includes(theme)) {
      theme = undefined;
      gone = true;
    }
    send({ type: 'lists', targets, themes, active: activeTheme, state: state() });
    if (gone) {
      void render();
      void lint();
    }
  }

  // ---- Lint's findings -----------------------------------------------------

  const findings = document.createElement('ul');
  findings.className = 'findings';
  findings.hidden = true;
  findings.setAttribute('aria-label', 'Problems');
  document.body.append(findings);

  async function lint() {
    let r;
    try {
      r = await ask('/api/lint', { theme });
    } catch {
      return;
    }
    if (!r) {
      return;
    }
    if (r.error) {
      send({ type: 'problems', enabled: false });
      findings.hidden = true;
      return;
    }
    send({ type: 'problems', enabled: true, errors: r.errors, warnings: r.warnings, hints: r.hints });
    drawFindings(r.findings);
  }

  function drawFindings(list) {
    findings.replaceChildren();
    if (list.length === 0) {
      const li = document.createElement('li');
      li.className = 'findings-empty';
      li.textContent = 'No problems';
      findings.append(li);
      return;
    }
    for (const f of list) {
      const li = document.createElement('li');
      li.className = 'finding';
      li.title = f.level;
      const dot = document.createElement('span');
      dot.className = `finding-dot ${f.level}`;
      const text = document.createElement('span');
      if (f.layer) {
        const layer = document.createElement('span');
        layer.className = 'finding-layer';
        layer.textContent = `${f.layer}: `;
        text.append(layer);
      }
      text.append(f.message);
      li.append(dot, text);
      findings.append(li);
    }
  }

  function toggleFindings() {
    findings.hidden = !findings.hidden;
  }
  window.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') {
      findings.hidden = true;
    }
  });
  window.addEventListener('pointerdown', (e) => {
    const t = /** @type {Element} */ (e.target);
    if (!findings.hidden && !findings.contains(t) && !t.closest('#problems')) {
      findings.hidden = true;
    }
  });

  // ---- Redrawing when the file changes -------------------------------------

  if (fixed) {
    return;
  }
  const events = new EventSource('/api/events');
  let lost = false;
  events.onmessage = (e) => {
    if (e.data === 'change' && ready) {
      refresh();
    }
  };
  events.onerror = () => {
    if (!lost && ready) {
      lost = true;
      send({ type: 'error', text: STOPPED });
    }
  };
  events.onopen = () => {
    // Back (kaku serve run again on the same --port): catch up.
    if (lost) {
      lost = false;
      refresh();
    }
  };
})();

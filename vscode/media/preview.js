// The preview webview: shows the PNG kaku rendered and the controls around it.
(function () {
  const vscode = acquireVsCodeApi();
  /** @type {{uri?: string, target?: string, theme?: string, zoom?: 'fit' | number, checker?: boolean}} */
  let state = vscode.getState() || {};
  let zoom = state.zoom ?? 'fit';
  let scale = 1;

  const $ = (id) => document.getElementById(id);
  const stage = $('stage');
  const image = $('image');
  const empty = $('empty');
  const error = $('error');
  const status = $('status');
  const targetSelect = $('target');
  const themeSelect = $('theme');

  function save(patch) {
    state = { ...state, ...patch };
    vscode.setState(state);
  }

  function layout() {
    if (!image.naturalWidth) {
      return;
    }
    const w = image.naturalWidth / scale;
    const h = image.naturalHeight / scale;
    let factor;
    if (zoom === 'fit') {
      const style = getComputedStyle(stage);
      const availW = stage.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
      const availH = stage.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom);
      factor = Math.min(1, availW / w, availH / h);
    } else {
      factor = zoom;
    }
    image.style.width = `${Math.max(1, w * factor)}px`;
    image.style.height = `${Math.max(1, h * factor)}px`;
    stage.classList.toggle('fit', zoom === 'fit');
    $('zoom-fit').classList.toggle('active', zoom === 'fit');
    $('zoom-1').classList.toggle('active', zoom === 1);
  }

  function currentFactor() {
    if (zoom !== 'fit' || !image.naturalWidth) {
      return zoom === 'fit' ? 1 : zoom;
    }
    return image.getBoundingClientRect().width / (image.naturalWidth / scale);
  }

  function setZoom(z) {
    zoom = z === 'fit' ? 'fit' : Math.min(16, Math.max(0.05, z));
    save({ zoom });
    layout();
  }

  function fill(select, items, selected, first) {
    select.replaceChildren();
    select.append(new Option(first, ''));
    for (const item of items) {
      const option = new Option(item.label, item.value);
      option.disabled = !!item.disabled;
      select.append(option);
    }
    select.value = selected || '';
  }

  window.addEventListener('message', (event) => {
    const m = event.data;
    switch (m.type) {
      case 'init':
      case 'state':
        save(m.state);
        break;
      case 'busy':
        document.body.classList.add('busy');
        break;
      case 'image':
        scale = m.scale || 1;
        image.onload = () => {
          image.hidden = false;
          empty.hidden = true;
          layout();
          status.textContent = `${Math.round(image.naturalWidth / scale)}×${Math.round(
            image.naturalHeight / scale,
          )} · ${m.ms} ms`;
        };
        image.src = `data:image/png;base64,${m.data}`;
        error.hidden = true;
        document.body.classList.remove('busy', 'stale');
        break;
      case 'error':
        error.textContent = m.text;
        error.hidden = false;
        empty.textContent = 'Nothing rendered yet.';
        document.body.classList.remove('busy');
        document.body.classList.add('stale');
        status.textContent = 'Not rendered';
        break;
      case 'lists':
        save(m.state);
        if (m.targets) {
          const items = [];
          for (const t of m.targets) {
            items.push(
              t.kind === 'page'
                ? { label: `Page: ${t.name}`, value: t.id }
                : { label: ` ${t.name}`, value: t.id },
            );
          }
          fill(targetSelect, items, state.target, 'First page');
        }
        fill(
          themeSelect,
          m.themes.map((t) => ({ label: t, value: t })),
          state.theme,
          'Active theme',
        );
        themeSelect.hidden = m.themes.length === 0;
        break;
    }
  });

  targetSelect.addEventListener('change', () => {
    vscode.postMessage({ type: 'target', id: targetSelect.value });
  });
  themeSelect.addEventListener('change', () => {
    vscode.postMessage({ type: 'theme', name: themeSelect.value });
  });
  $('zoom-in').addEventListener('click', () => setZoom(currentFactor() * 1.25));
  $('zoom-out').addEventListener('click', () => setZoom(currentFactor() / 1.25));
  $('zoom-fit').addEventListener('click', () => setZoom('fit'));
  $('zoom-1').addEventListener('click', () => setZoom(1));
  $('source').addEventListener('click', () => vscode.postMessage({ type: 'openSource' }));
  $('background').addEventListener('click', () => {
    save({ checker: !state.checker });
    document.body.classList.toggle('checker', !!state.checker);
  });
  document.body.classList.toggle('checker', !!state.checker);

  // Pinch, or Ctrl/Cmd + wheel, zooms.
  stage.addEventListener(
    'wheel',
    (e) => {
      if (e.ctrlKey || e.metaKey) {
        e.preventDefault();
        setZoom(currentFactor() * Math.exp(-e.deltaY / 200));
      }
    },
    { passive: false },
  );
  new ResizeObserver(() => {
    if (zoom === 'fit') {
      layout();
    }
  }).observe(stage);

  vscode.postMessage({ type: 'ready' });
})();

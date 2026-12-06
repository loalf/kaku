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

  exports.layerAt = layerAt;
  exports.layerName = layerName;
  exports.reference = reference;
  exports.shortId = shortId;
  exports.shortPath = shortPath;
  exports.layersOnLine = layersOnLine;
})(typeof module !== 'undefined' ? module.exports : (globalThis.kakuLayers = {}));

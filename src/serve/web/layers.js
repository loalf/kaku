// Hit-testing kaku layer maps (`kaku --layers`). Loaded by the preview
// webview, and required by the unit tests.
(function (exports) {
  /**
   * The layer drawn at canvas point (cx, cy): the topmost one (layers are
   * in paint order) whose box, grown by `slop` canvas units so thin lines
   * can be hit, contains it. Only layers with a source line count.
   */
  function layerAt(map, cx, cy, slop) {
    slop = slop || 0;
    for (let i = map.layers.length - 1; i >= 0; i--) {
      const l = map.layers[i];
      if (
        l.line !== null &&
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

  exports.layerAt = layerAt;
  exports.shortPath = shortPath;
  exports.layersOnLine = layersOnLine;
})(typeof module !== 'undefined' ? module.exports : (globalThis.kakuLayers = {}));

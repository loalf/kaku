// Pan and zoom of the preview canvas. A view is `{ factor, x, y }`: CSS
// pixels per canvas unit, and where the drawing's top-left corner is in the
// stage, in CSS pixels. Loaded by the preview webview, and required by the
// unit tests.
(function (exports) {
  const MIN_ZOOM = 0.05;
  const MAX_ZOOM = 16;
  /** How much of the drawing stays on screen however far it is panned. */
  const KEEP_PX = 64;

  function clampZoom(z) {
    return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, z));
  }

  /**
   * The view that shows a drawing of `w`×`h` units whole and centred in a
   * stage of `sw`×`sh` pixels with `margin` around it, never enlarged.
   * `extra` (`{top, right, bottom, left}`, in pixels) is room for what is
   * drawn around the drawing at any zoom, such as the screens' headers.
   */
  function fit(w, h, sw, sh, margin, extra) {
    const e = { top: 0, right: 0, bottom: 0, left: 0, ...extra };
    const aw = sw - 2 * margin - e.left - e.right;
    const ah = sh - 2 * margin - e.top - e.bottom;
    const factor = clampZoom(Math.min(1, aw / w, ah / h));
    return { factor, x: margin + e.left + (aw - w * factor) / 2, y: margin + e.top + (ah - h * factor) / 2 };
  }

  /** `view` zoomed to `z`, keeping stage point (px, py) where it is. */
  function zoomAt(view, z, px, py) {
    const factor = clampZoom(z);
    const k = factor / view.factor;
    return { factor, x: px - (px - view.x) * k, y: py - (py - view.y) * k };
  }

  /**
   * `view` with its offset limited so at least KEEP_PX of the drawing (all
   * of it, when it is smaller) stays in the stage: the canvas pans freely,
   * but the drawing can't be lost off screen.
   */
  function clampPan(view, w, h, sw, sh) {
    const iw = w * view.factor;
    const ih = h * view.factor;
    const kx = Math.min(KEEP_PX, iw);
    const ky = Math.min(KEEP_PX, ih);
    return {
      factor: view.factor,
      x: Math.min(sw - kx, Math.max(kx - iw, view.x)),
      y: Math.min(sh - ky, Math.max(ky - ih, view.y)),
    };
  }

  /**
   * Pixels a wheel event scrolls by: lines and pages (a mouse wheel on some
   * systems) become pixels, and Shift turns a vertical wheel horizontal.
   */
  function wheelDelta(e, pageHeight) {
    const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? pageHeight : 1;
    let dx = e.deltaX * unit;
    let dy = e.deltaY * unit;
    if (e.shiftKey && dx === 0) {
      dx = dy;
      dy = 0;
    }
    return { dx, dy };
  }

  /**
   * The zoom multiplier of a pinch or Ctrl/Cmd + wheel step. Trackpad
   * pinches send many small deltas and a wheel notch one large one, so the
   * delta is capped: a notch zooms by about 1.65x.
   */
  function wheelZoom(deltaY) {
    return Math.exp(-Math.max(-50, Math.min(50, deltaY)) / 100);
  }

  /** Whether all of a `w`×`h` drawing is in the `sw`×`sh` stage. */
  function fits(view, w, h, sw, sh) {
    return (
      view.x >= -0.5 &&
      view.y >= -0.5 &&
      view.x + w * view.factor <= sw + 0.5 &&
      view.y + h * view.factor <= sh + 0.5
    );
  }

  /**
   * The minimap of a `w`×`h` drawing: its size when it fits in
   * `maxW`×`maxH`, the scale from canvas units to it, and the part of the
   * drawing in view as a box on it.
   */
  function minimap(view, w, h, sw, sh, maxW, maxH) {
    const scale = Math.min(maxW / w, maxH / h);
    const x1 = Math.max(0, -view.x / view.factor);
    const y1 = Math.max(0, -view.y / view.factor);
    const x2 = Math.min(w, (sw - view.x) / view.factor);
    const y2 = Math.min(h, (sh - view.y) / view.factor);
    return {
      scale,
      width: w * scale,
      height: h * scale,
      box: { x: x1 * scale, y: y1 * scale, w: Math.max(0, x2 - x1) * scale, h: Math.max(0, y2 - y1) * scale },
    };
  }

  /** `view` moved so canvas point (cx, cy) is in the middle of the stage. */
  function centreOn(view, cx, cy, sw, sh) {
    return { factor: view.factor, x: sw / 2 - cx * view.factor, y: sh / 2 - cy * view.factor };
  }

  exports.MIN_ZOOM = MIN_ZOOM;
  exports.fits = fits;
  exports.minimap = minimap;
  exports.centreOn = centreOn;
  exports.MAX_ZOOM = MAX_ZOOM;
  exports.clampZoom = clampZoom;
  exports.fit = fit;
  exports.zoomAt = zoomAt;
  exports.clampPan = clampPan;
  exports.wheelDelta = wheelDelta;
  exports.wheelZoom = wheelZoom;
})(typeof module !== 'undefined' ? module.exports : (globalThis.kakuViewport = {}));

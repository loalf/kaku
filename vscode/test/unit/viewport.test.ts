import * as assert from 'node:assert/strict';
import { test } from 'node:test';
const V = require('../../../media/viewport.js');

test('fit centres the drawing and only ever shrinks it', () => {
  // 1000x500 in a 532x532 stage with 16 of margin: 500 wide, centred.
  assert.deepEqual(V.fit(1000, 500, 532, 532, 16), { factor: 0.5, x: 16, y: 141 });
  // A small drawing stays at 100%.
  assert.deepEqual(V.fit(100, 50, 532, 532, 16), { factor: 1, x: 216, y: 241 });
});

test('fit leaves room for what is drawn around the drawing', () => {
  // 40 above for the screens' headers and 100 on the right for tags: the
  // drawing gets 400x460 of the 532x532 stage, below and left of them.
  const v = V.fit(1000, 500, 532, 532, 16, { top: 40, right: 100 });
  assert.equal(v.factor, 0.4);
  assert.equal(v.x, 16);
  assert.equal(v.y, 16 + 40 + (460 - 200) / 2);
});

test('zoomAt keeps the point under the pointer still', () => {
  const view = { factor: 1, x: 10, y: 20 };
  const z = V.zoomAt(view, 2, 110, 70);
  // Canvas point (100, 50) was at (110, 70); it still is.
  assert.equal(z.x + 100 * z.factor, 110);
  assert.equal(z.y + 50 * z.factor, 70);
  assert.equal(V.zoomAt(view, 1000, 0, 0).factor, V.MAX_ZOOM);
  assert.equal(V.zoomAt(view, 0, 0, 0).factor, V.MIN_ZOOM);
});

test('clampPan lets the canvas move freely but keeps some of the drawing on screen', () => {
  const inside = { factor: 2, x: -300, y: 40 };
  assert.deepEqual(V.clampPan(inside, 400, 300, 500, 400), inside);
  // Panned far off to the left and down: 64 px stay visible.
  assert.deepEqual(V.clampPan({ factor: 2, x: -5000, y: 5000 }, 400, 300, 500, 400), {
    factor: 2,
    x: 64 - 800,
    y: 400 - 64,
  });
  // A drawing smaller than 64 px stays wholly visible.
  assert.deepEqual(V.clampPan({ factor: 1, x: -100, y: 900 }, 20, 30, 500, 400), { factor: 1, x: 0, y: 370 });
});

test('wheel deltas pan in pixels, Shift scrolls sideways, and notches zoom in steps', () => {
  assert.deepEqual(V.wheelDelta({ deltaMode: 0, deltaX: 3, deltaY: -4, shiftKey: false }, 600), { dx: 3, dy: -4 });
  assert.deepEqual(V.wheelDelta({ deltaMode: 1, deltaX: 0, deltaY: 3, shiftKey: true }, 600), { dx: 48, dy: 0 });
  assert.deepEqual(V.wheelDelta({ deltaMode: 2, deltaX: 0, deltaY: 1, shiftKey: false }, 600), { dx: 0, dy: 600 });
  // A mouse notch (100) is capped; a pinch step (small deltas) is proportional.
  assert.equal(V.wheelZoom(100), V.wheelZoom(50));
  assert.ok(V.wheelZoom(-4) > 1 && V.wheelZoom(-4) < 1.05);
});

test('fits says whether the whole drawing is in view', () => {
  assert.ok(V.fits({ factor: 0.5, x: 16, y: 141 }, 1000, 500, 532, 532));
  assert.ok(!V.fits({ factor: 2, x: 16, y: 141 }, 1000, 500, 532, 532));
});

test('minimap scales the drawing into its box and marks the part in view', () => {
  // 1000x500 at 2x, panned 300 left: the stage (400x300) shows 150..350 x 0..150.
  const m = V.minimap({ factor: 2, x: -300, y: 0 }, 1000, 500, 400, 300, 120, 80);
  assert.equal(m.scale, 0.12);
  assert.deepEqual([m.width, m.height], [120, 60]);
  assert.deepEqual(m.box, { x: 18, y: 0, w: 24, h: 18 });
  // Off the drawing's edge, the box stops at it.
  assert.equal(V.minimap({ factor: 1, x: 100, y: 0 }, 1000, 500, 400, 300, 120, 80).box.x, 0);
});

test('centreOn puts a canvas point in the middle of the stage', () => {
  const v = V.centreOn({ factor: 2, x: 0, y: 0 }, 250, 100, 400, 300);
  assert.equal(v.x + 250 * 2, 200);
  assert.equal(v.y + 100 * 2, 150);
});

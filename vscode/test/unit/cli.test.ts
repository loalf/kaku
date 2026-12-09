import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  activeTheme,
  errorPlace,
  errorText,
  exportArgs,
  exportName,
  isExportFormat,
  LayerMap,
  lintArgs,
  parseLayers,
  parseLint,
  parseList,
  parseThemes,
  fontCopyArgs,
  fontListArgs,
  fontSampleArgs,
  parseTokenEdit,
  renderArgs,
  tokenEditArgs,
  tokenListArgs,
} from '../../src/cli';
const {
  afterMs,
  arcs,
  routeArcs,
  hotspotAt,
  hotspots,
  keyMatches,
  layerAt,
  layerName,
  layersOnLine,
  layersFrom,
  links,
  noteSummary,
  overlayAt,
  pinned,
  playStep,
  reference,
  screenOf,
  screensOf,
  flowsOf,
  shortId,
  shortPath,
} = require('../../../media/layers.js');

test('render reads stdin and writes a capped PNG to stdout', () => {
  const args = renderArgs({
    fileName: '/d/pot.kaku',
    themes: ['Dark'],
    fontDownload: false,
    scale: 2,
    maxSize: 4000,
    target: 'abc',
  });
  assert.deepEqual(args, [
    '-', '--stdin-filename', '/d/pot.kaku', '--theme', 'Dark', '--no-font-download',
    '-e', '-', '-b', 'none', '-t', 'png', '-s', '2', '--preview=4000', '-n', 'abc',
  ]);
});

test('render writes an SVG with outlined text, at no scale or size, when asked to', () => {
  const args = renderArgs({ fileName: 'a.kaku', themes: [], fontDownload: true, scale: 2, maxSize: 4000, svg: true });
  assert.deepEqual(args.slice(3), ['-e', '-', '-b', 'none', '-t', 'svg', '--outline-text']);
});

test('render asks for the layer map when given a file for it', () => {
  const args = renderArgs({ fileName: 'a.kaku', themes: [], fontDownload: true, scale: 1, maxSize: 800, layersFile: '/tmp/m.json' });
  assert.deepEqual(args.slice(-2), ['--layers', '/tmp/m.json']);
});

test('render looks closer at an area when given one', () => {
  const args = renderArgs({ fileName: 'a.kaku', themes: [], fontDownload: true, scale: 6, maxSize: 4000, crop: '0.000,120.500,300.000x200.000' });
  assert.deepEqual(args.slice(-2), ['--crop', '0.000,120.500,300.000x200.000']);
  assert.ok(!renderArgs({ fileName: 'a.kaku', themes: [], fontDownload: true, scale: 1, maxSize: 800 }).includes('--crop'));
});

const map: LayerMap = {
  x: 0,
  y: 0,
  width: 400,
  height: 200,
  scale: 2,
  layers: [
    { id: 'b', path: 'B', kind: 'board', line: 1, x: 0, y: 0, width: 400, height: 200 },
    { id: 'g', path: 'B/G', kind: 'group', line: 2, x: 10, y: 10, width: 100, height: 100 },
    { id: 'r1', path: 'B/G/R', kind: 'rect', line: 3, x: 10, y: 10, width: 50, height: 50 },
    { id: 'r2', path: 'B/G/R 2', kind: 'rect', line: 3, x: 60, y: 10, width: 50, height: 50 },
    { id: 'l', path: 'B/L', kind: 'path', line: 4, x: 200, y: 50, width: 100, height: 0 },
    { id: 'x', path: 'B/X', kind: 'rect', line: null, x: 300, y: 100, width: 50, height: 50 },
  ],
};

test('layerAt finds the topmost layer with a line', () => {
  assert.equal(layerAt(map, 20, 20)?.id, 'r1');
  assert.equal(layerAt(map, 80, 80)?.id, 'g');
  assert.equal(layerAt(map, 150, 150)?.id, 'b');
  assert.equal(layerAt(map, 320, 120)?.id, 'b', 'layers without a line are skipped');
  assert.equal(layerAt(map, 500, 20), undefined);
});

test('layerAt lets thin lines be hit with some slop', () => {
  assert.equal(layerAt(map, 250, 51)?.id, 'b');
  assert.equal(layerAt(map, 250, 51, 2)?.id, 'l');
});

test('layersOnLine finds every copy a line made', () => {
  assert.deepEqual(layersOnLine(map, 3).map((l: { id: string }) => l.id), ['r1', 'r2']);
});

test('a layer from an imported file is found by where it is written there', () => {
  // Everything imported has the `import` line, 1.
  const m = {
    ...map,
    layers: [
      { id: 'c1', path: 'B/Chip', kind: 'board', line: 1, imported: 'ds.kaku:1', x: 0, y: 0, width: 40, height: 20 },
      { id: 'l1', path: 'B/Chip/Label', kind: 'text', line: 1, imported: 'ds.kaku:2', x: 4, y: 4, width: 30, height: 12 },
      { id: 'l2', path: 'B/Chip/Label', kind: 'text', line: 1, imported: 'ds.kaku:2', x: 4, y: 44, width: 30, height: 12 },
      { id: 'own', path: 'B/Own', kind: 'rect', line: 2, x: 0, y: 80, width: 40, height: 20 },
    ],
  };
  assert.deepEqual(layersFrom(m, 'ds.kaku:2').map((l: { id: string }) => l.id), ['l1', 'l2']);
  assert.deepEqual(layersOnLine(m, 1), [], 'the import line outlines nothing');
  assert.deepEqual(layersOnLine(m, 2).map((l: { id: string }) => l.id), ['own']);
});

test('parseLayers accepts a map and nothing else', () => {
  assert.equal(parseLayers(JSON.stringify(map))?.layers.length, 6);
  assert.equal(parseLayers(''), undefined);
  assert.equal(parseLayers('{"layers":[]}'), undefined);
});

test('lint asks for JSON, without hints when told', () => {
  const args = lintArgs({ fileName: 'a.kaku', themes: [], fontDownload: true, hints: false });
  assert.deepEqual(args, ['lint', '-', '--stdin-filename', 'a.kaku', '--format', 'json', '--no-hints']);
});

test('parseLint reads the report and rejects anything else', () => {
  const r = parseLint(
    '{"compiled":true,"errors":0,"file":"a.kaku","findings":[{"layer":"B/T","level":"warning","line":3,"message":"low contrast"}],"hints":0,"warnings":1}\n',
  );
  assert.equal(r?.findings[0].line, 3);
  assert.equal(r?.findings[0].layer, 'B/T');
  assert.equal(parseLint('a.kaku:3: warning: B/T: low contrast\n1 warning'), undefined);
  assert.equal(parseLint(''), undefined);
});

test('parseList finds pages and their boards', () => {
  const out = [
    'page  p1  Page 1',
    '  board  b1  Cooking pot  (400x400)',
    '  rect   r1  Loose  (10x10)',
    'page  p2  Icons (dark)',
    '  board  b2  A (1)  (24x24)',
  ].join('\n');
  assert.deepEqual(parseList(out), [
    { kind: 'page', id: 'p1', name: 'Page 1' },
    { kind: 'board', id: 'b1', name: 'Cooking pot', page: 'Page 1' },
    { kind: 'page', id: 'p2', name: 'Icons (dark)' },
    { kind: 'board', id: 'b2', name: 'A (1)', page: 'Icons (dark)' },
  ]);
});

test('parseThemes reads bare and quoted names once each', () => {
  const text = 'tokens base\n  color red=#f00\ntheme Light sets=base active\ntheme "Mode/Dark mode" sets=base\ntheme Light sets=base\n  theme NotAtTop sets=x\n';
  assert.deepEqual(parseThemes(text), ['Light', 'Mode/Dark mode']);
});

test('the themes of a --list, imported ones included, read like a drawing', () => {
  const list =
    'page  p1  Page 1\n  board  b1  Home  (400x300)\ntheme  Mode/Light\ntheme  "Mode/Dark blue"  active\n';
  assert.deepEqual(parseList(list), [
    { kind: 'page', id: 'p1', name: 'Page 1' },
    { kind: 'board', id: 'b1', name: 'Home', page: 'Page 1' },
  ]);
  assert.deepEqual(parseThemes(list), ['Mode/Light', 'Mode/Dark blue']);
  assert.equal(activeTheme(list), 'Mode/Dark blue');
});

test('errorText explains a kaku without stdin support', () => {
  const stderr = "error: unexpected argument '--stdin-filename' found\n\nUsage: kaku lint [OPTIONS] <INPUT>\n";
  assert.match(errorText(stderr), /too old/);
});

test('errorText drops font warnings', () => {
  const stderr = "warning: font 'Inter' not found\n/d/a.kaku:3: error: unknown keyword 'blob'\nerror: 1 error in /d/a.kaku\n";
  assert.equal(errorText(stderr), "/d/a.kaku:3: error: unknown keyword 'blob'\nerror: 1 error in /d/a.kaku");
});

test('activeTheme is the one marked active, or the first', () => {
  assert.equal(activeTheme('theme Mode/Light sets=A\ntheme Mode/Dark sets=B\n'), 'Mode/Light');
  assert.equal(activeTheme('theme Light sets=A\ntheme "Dark mode" sets=B active # night\n'), 'Dark mode');
  assert.equal(activeTheme('theme Inactive sets=A\n'), 'Inactive', '"active" inside a word does not count');
  assert.equal(activeTheme('board B 10x10\n'), undefined);
});

test('errorPlace finds the first error and counts them', () => {
  const text = '/x/y/pot.kaku:2: error: unknown keyword \'rectt\'\n/x/y/pot.kaku:9: error: bad size\nerror: 2 errors in /x/y/pot.kaku';
  assert.deepEqual(errorPlace(text), {
    file: 'pot.kaku',
    path: '/x/y/pot.kaku',
    line: 2,
    message: "unknown keyword 'rectt'",
    count: 2,
  });
  assert.equal(errorPlace('kaku was not found'), undefined);
  assert.equal(errorPlace('C:\\d\\a.kaku:4:7: error: oops')?.file, 'a.kaku');
});

test('shortPath keeps the last three names of a layer path', () => {
  assert.equal(shortPath('Hero/Headline'), 'Hero / Headline');
  assert.equal(shortPath('Desktop/Hero/Copy/Headline'), '… / Hero / Copy / Headline');
});

test('export writes a layer as an image at 1x, of the type asked for', () => {
  const common = { fileName: '/d/pot.kaku', themes: ['Dark'], fontDownload: true };
  assert.deepEqual(exportArgs({ ...common, format: 'jpeg', node: 'abc', output: '/d/Lid' }), [
    '-', '--stdin-filename', '/d/pot.kaku', '--theme', 'Dark',
    '-n', 'abc', '-e', '/d/Lid', '-t', 'jpeg', '-s', '1',
  ]);
});

test('export builds the drawing for Penpot or Figma', () => {
  const common = { fileName: 'pot.kaku', themes: [], fontDownload: false };
  assert.deepEqual(exportArgs({ ...common, format: 'penpot', output: '/d/pot.penpot' }), [
    'build', '-', '--stdin-filename', 'pot.kaku', '--no-font-download', '-o', '/d/pot.penpot',
  ]);
  assert.deepEqual(exportArgs({ ...common, format: 'figma', output: '/d/pot.figma.json' }).slice(0, 2), ['figma', '-']);
  assert.ok(isExportFormat('svg'));
  assert.ok(!isExportFormat('pdf'));
  assert.ok(!isExportFormat('toString'));
});

test('exportName keeps a layer name a file can have', () => {
  assert.equal(exportName('Headline', 'png'), 'Headline.png');
  assert.equal(exportName('Button/Primary: big?', 'svg'), 'Button-Primary- big-.svg');
  assert.equal(exportName(' .. ', 'jpg'), 'layer.jpg');
  assert.equal(exportName('pot', 'figma.json'), 'pot.figma.json');
});

test('a reference names the layer by path, kind, place and id', () => {
  const l = { id: '6f3a9b1e-2d4c-4b8a-9e1f-0c7d5a3bc2e1', path: 'Landing/Hero/Headline', kind: 'text', line: 214 };
  assert.equal(
    reference(l, 'landing.kaku'),
    'Landing/Hero/Headline (text) in landing.kaku:214, id 6f3a9b1e-2d4c-4b8a-9e1f-0c7d5a3bc2e1',
  );
  assert.equal(reference({ ...l, line: null }, 'landing.penpot'), 'Landing/Hero/Headline (text) in landing.penpot, id 6f3a9b1e-2d4c-4b8a-9e1f-0c7d5a3bc2e1');
  assert.equal(shortId(l.id), '6f3a…c2e1');
  assert.equal(layerName(l.path), 'Headline');
});

test('layerAt can count layers without a line, for a .penpot file', () => {
  assert.equal(layerAt(map, 320, 120)?.id, 'b');
  assert.equal(layerAt(map, 320, 120, 0, true)?.id, 'x');
});

const go = { kind: 'on', source: 'on click go B', line: 4, trigger: 'click', action: 'go B', target: 'B', targetId: 'b' };
const flowMap = {
  x: 0,
  y: 0,
  width: 500,
  height: 100,
  scale: 1,
  layers: [
    { id: 'a', path: 'A', kind: 'board', line: 1, x: 0, y: 0, width: 100, height: 100 },
    { id: 'btn', path: 'A/Btn', kind: 'rect', line: 2, x: 10, y: 10, width: 20, height: 20, screenId: 'a', notes: [go] },
    {
      id: 'copy',
      path: 'A/Copy',
      kind: 'board',
      line: 3,
      x: 40,
      y: 10,
      width: 20,
      height: 20,
      screenId: 'a',
      notes: [{ kind: 'note', source: 'note "x"', line: 9, text: 'x', inherited: true }],
    },
    { id: 'b', path: 'B', kind: 'board', line: 5, x: 200, y: 0, width: 100, height: 100 },
    { id: 'main', path: 'C/Btn', kind: 'rect', line: 7, x: 400, y: 0, width: 20, height: 20, notes: [go] },
  ],
};

test('pinned leaves out what copies have from their component', () => {
  assert.deepEqual(pinned(flowMap).map((l: { id: string }) => l.id), ['btn', 'main']);
});

test('links lead from screens only, to the boards in the map', () => {
  const found = links(flowMap);
  assert.equal(found.length, 1);
  assert.equal(found[0].from.id, 'btn');
  assert.equal(found[0].to.id, 'b');
  const away = links({ ...flowMap, layers: flowMap.layers.filter((l) => l.id !== 'b') });
  assert.equal(away[0].to, undefined);
});

test('arcs gather the lines from one screen to one board, with a label for what is not a click', () => {
  const row = (id: string, y: number) => ({
    id,
    path: `A/${id}`,
    kind: 'rect',
    line: 2,
    x: 10,
    y,
    width: 20,
    height: 10,
    screenId: 'a',
    notes: [{ ...go, inherited: true }],
  });
  const when = { kind: 'when', source: 'when "offline" go B', line: 3, condition: 'offline', action: 'go B', target: 'B', targetId: 'b' };
  const map = {
    ...flowMap,
    layers: [
      { ...flowMap.layers[0], screenId: 'a', notes: [when] },
      row('r1', 10),
      row('r2', 30),
      row('r3', 50),
      flowMap.layers[3],
    ],
  };
  const found = arcs(map).map((a: { from: { id: string }; to: { id: string }; kind: string; label: string; layers: unknown[] }) => [
    a.from.id,
    a.to.id,
    a.kind,
    a.label,
    a.layers.length,
  ]);
  assert.deepEqual(found, [
    ['a', 'b', 'when', 'when offline', 1],
    ['a', 'b', 'go', '×3', 3],
  ]);
});

test('routeArcs: onward over the screens between, back under them, and nested on a shared side', () => {
  const boxes = new Map([
    ['a', { x: 0, y: 100, w: 100, h: 200 }],
    ['b', { x: 140, y: 100, w: 100, h: 200 }],
    ['c', { x: 280, y: 100, w: 100, h: 200 }],
    ['s', { x: 420, y: 100, w: 100, h: 60 }],
  ]);
  const [next, far, back, sheet] = routeArcs(
    [
      { from: 'a', to: 'b' },
      { from: 'a', to: 'c' },
      { from: 'c', to: 'a' },
      { from: 's', to: 'b' },
    ],
    boxes,
  );
  // Onward: out of the right side, into the left one.
  assert.equal(next.start.x, 100);
  assert.equal(next.end.x, 140);
  assert.equal(far.end.x, 280);
  // The arc to c clears b's header; the one to b, with nothing between, stays low.
  assert.ok(far.mid.y <= 100 - 46, `${far.mid.y}`);
  assert.ok(next.mid.y > 100 - 46, `${next.mid.y}`);
  // On a's right side the longer arc is outside (above) the shorter one.
  assert.ok(far.start.y < next.start.y);
  // Back: from the bottom, under the screens between.
  assert.equal(back.start.y, 300);
  assert.ok(back.mid.y > 300);
  // A short board's arc back runs in a lane under the whole row.
  assert.match(sheet.d, /^M436,160 L436,3\d\d/);
  assert.ok(sheet.mid.y > 300, `${sheet.mid.y}`);
  // Each in a lane of its own.
  assert.notEqual(back.mid.y, sheet.mid.y);
});

/** The corners of a path routeArcs made, as a polyline (a Q's control point is its corner). */
function corners(d: string): { x: number; y: number }[] {
  return [...d.matchAll(/(-?[\d.]+),(-?[\d.]+)/g)].map((m) => ({ x: Number(m[1]), y: Number(m[2]) }));
}

test('routeArcs: to another row along the gaps and the margin, never across a screen', () => {
  // Two rows: a b c over d e, 40 apart across, 140 between the rows.
  const boxes = new Map([
    ['a', { x: 0, y: 0, w: 100, h: 100 }],
    ['b', { x: 140, y: 0, w: 100, h: 100 }],
    ['c', { x: 280, y: 0, w: 100, h: 100 }],
    ['d', { x: 0, y: 240, w: 100, h: 100 }],
    ['e', { x: 140, y: 240, w: 100, h: 60 }],
  ]);
  const list = [
    { from: 'c', to: 'd' },
    { from: 'c', to: 'e' },
    { from: 'e', to: 'a' },
    { from: 'd', to: 'b' },
    { from: 'a', to: 'b' },
    { from: 'a', to: 'c' },
    { from: 'b', to: 'c' },
    { from: 'c', to: 'a' },
  ];
  const routes = routeArcs(list, boxes);
  routes.forEach((route: { d: string }, i: number) => {
    const pts = corners(route.d);
    for (let k = 1; k < pts.length; k++) {
      const [p, q] = [pts[k - 1], pts[k]];
      for (const [id, b] of boxes) {
        const inside =
          Math.max(p.x, q.x) > b.x + 0.5 &&
          Math.min(p.x, q.x) < b.x + b.w - 0.5 &&
          Math.max(p.y, q.y) > b.y + 0.5 &&
          Math.min(p.y, q.y) < b.y + b.h - 0.5;
        assert.ok(!inside, `${list[i].from}→${list[i].to} crosses ${id}: ${route.d}`);
      }
    }
  });
  const [cd, ce, ea, db, ab, ac, bc, ca] = routes;
  // Past the screen next to it, over the row in a lane above the names;
  // to the next one, straight, below the arcs that come down beside it.
  assert.ok(ac.mid.y <= -46, `${ac.mid.y}`);
  assert.ok(bc.start.y > ac.end.y, `${bc.start.y} ${ac.end.y}`);
  // Back under the row in a lane, out of the bottom and into the bottom.
  assert.equal(ca.start.y, 100);
  assert.equal(ca.end.y, 100);
  assert.ok(ca.mid.y > 100 && ca.mid.y < 240 - 46, `${ca.mid.y}`);
  // Down: out of the bottom, into the left side.
  assert.equal(cd.start.y, 100);
  assert.equal(cd.end.x, 0);
  assert.equal(ce.end.x, 140);
  // To the first screen of a row by the margin, left of every screen.
  assert.ok(corners(cd.d).some((p) => p.x < 0));
  assert.ok(corners(ea.d).some((p) => p.x < 0));
  // To another screen of the row below by the gap left of it, not the margin.
  assert.ok(corners(ce.d).every((p) => p.x >= 100));
  // Up: out of the left side.
  assert.equal(ea.start.x, 140);
  assert.equal(db.start.x, 0);
  assert.equal(db.end.x, 140);
  // Two arcs along one gap are in lanes of their own.
  const lane = (d: string) => corners(d).find((p) => p.y > 100 && p.y < 240)!.y;
  assert.notEqual(lane(cd.d), lane(ce.d));
  // To the screen next to it, a straight line across the gap.
  assert.match(ab.d, /^M100,(\S+) L140,\1$/);
});

test('arcs: a click and a key to the same board are one arc', () => {
  const enter = { kind: 'on', source: 'on key=Enter go B', line: 8, trigger: 'key=Enter', action: 'go B', target: 'B', targetId: 'b' };
  const field = { id: 'field', path: 'A/Field', kind: 'rect', line: 8, x: 0, y: 40, width: 20, height: 20, screenId: 'a', notes: [enter] };
  const found = arcs({ ...flowMap, layers: [...flowMap.layers, field] });
  assert.deepEqual(
    found.map((a: { from: { id: string }; to: { id: string }; label: string; layers: unknown[] }) => [a.from.id, a.to.id, a.label, a.layers.length]),
    [['a', 'b', 'click · key Enter', 2]],
  );
});

test('arcs: a component\'s link from three screens or more to one board is shared', () => {
  const screen = (id: string, x: number) => ({ id, path: id.toUpperCase(), kind: 'board', line: 1, x, y: 0, width: 100, height: 100 });
  const cart = { kind: 'on', source: 'on click go Cart', line: 40, trigger: 'click', action: 'go Cart', target: 'Cart', targetId: 'cart' };
  const link = (id: string, on: string, inherited: boolean) => ({
    id,
    path: `${on.toUpperCase()}/Header/Cart`,
    kind: 'rect',
    line: 2,
    x: 0,
    y: 0,
    width: 10,
    height: 10,
    screenId: on,
    notes: [{ ...cart, inherited }],
  });
  const layers = [
    screen('a', 0),
    screen('b', 200),
    screen('c', 400),
    screen('cart', 600),
    link('ha', 'a', true),
    link('hb', 'b', true),
    link('hc', 'c', true),
  ];
  const found = arcs({ ...flowMap, layers });
  assert.deepEqual(
    found.map((a: { from: { id: string }; shared: boolean }) => [a.from.id, a.shared]),
    [
      ['a', true],
      ['b', true],
      ['c', true],
    ],
  );
  // From two screens, or a screen's own line: arcs as before.
  const two = arcs({ ...flowMap, layers: layers.filter((l) => l.id !== 'hc') });
  assert.ok(two.every((a: { shared: boolean }) => !a.shared));
  const own = arcs({ ...flowMap, layers: [...layers.slice(0, 6), link('hc', 'c', false)] });
  assert.deepEqual(
    own.map((a: { shared: boolean }) => a.shared),
    [false, false, false],
  );
  // A screen's own link beside the shared one is an arc of its own.
  const both = arcs({ ...flowMap, layers: [...layers, { ...link('oc', 'c', false), path: 'C/Checkout', line: 50 }] });
  assert.deepEqual(
    both.map((a: { from: { id: string }; shared: boolean; layers: unknown[] }) => [a.from.id, a.shared, a.layers.length]),
    [
      ['a', true, 1],
      ['b', true, 1],
      ['c', true, 1],
      ['c', false, 1],
    ],
  );
});

test('Play finds screens, the screen a layer is on, and its hotspots topmost first', () => {
  assert.deepEqual(screensOf(flowMap).map((l: { id: string }) => l.id), ['a', 'b']);
  assert.deepEqual(flowsOf(flowMap), []);
  const started = { ...flowMap, layers: flowMap.layers.map((l) => (l.id === 'b' ? { ...l, start: 'Checkout' } : l)) };
  assert.deepEqual(
    flowsOf(started).map((f: { name: string; screen: { id: string } }) => [f.name, f.screen.id]),
    [['Checkout', 'b']],
  );
  assert.equal(screenOf(flowMap, flowMap.layers[1]).id, 'a');
  assert.equal(screenOf(flowMap, flowMap.layers[0]).id, 'a');
  assert.equal(screenOf(flowMap, flowMap.layers[4]), undefined);
  const hover = { kind: 'on', source: 'on hover open B', line: 6, trigger: 'hover', action: 'open B', targetId: 'b' };
  const layers = [
    ...flowMap.layers,
    { id: 'over', path: 'A/Over', kind: 'rect', line: 8, x: 0, y: 0, width: 50, height: 50, screenId: 'a', notes: [hover] },
  ];
  const spots = hotspots({ ...flowMap, layers }, 'a');
  assert.deepEqual(spots.map((s: { layer: { id: string } }) => s.layer.id), ['over', 'btn']);
  assert.equal(hotspotAt(spots, 15, 15, ['click']).layer.id, 'btn');
  assert.equal(hotspotAt(spots, 15, 15, ['hover']).layer.id, 'over');
  assert.equal(hotspotAt(spots, 15, 15, ['hover', 'click']).line.trigger, 'hover');
  assert.equal(hotspotAt(spots, 90, 90, ['click']), undefined);
});

test('Play steps: go, open, close and back', () => {
  const start = { screen: 'a', overlays: [], history: [] };
  const open = { action: 'open S', targetId: 's' };
  let s = playStep(start, go);
  assert.deepEqual(s, { screen: 'b', overlays: [], history: ['a'] });
  assert.equal(playStep(s, go), s);
  s = playStep(s, open);
  assert.deepEqual(s.overlays, ['s']);
  assert.deepEqual(playStep(s, { action: 'close' }).overlays, []);
  assert.deepEqual(playStep(s, { action: 'back' }), { screen: 'b', overlays: [], history: ['a'] });
  assert.deepEqual(playStep(playStep(s, go), { action: 'back' }).screen, 'b');
  assert.deepEqual(playStep({ screen: 'b', overlays: [], history: ['a'] }, { action: 'back' }), start);
  assert.equal(playStep(start, { action: 'back' }), start);
  assert.equal(playStep(start, { action: 'url "https://x"' }), start);
  assert.equal(playStep(start, {}), start);
});

test('Play times after= lines, matches keys and places what opens', () => {
  assert.equal(afterMs('after=2s'), 2000);
  assert.equal(afterMs('after=1.5s'), 1500);
  assert.equal(afterMs('after=500ms'), 500);
  assert.equal(afterMs('click'), undefined);
  assert.ok(keyMatches('key=Escape', 'Escape'));
  assert.ok(keyMatches('key=Esc', 'Escape'));
  assert.ok(keyMatches('key=enter', 'Enter'));
  assert.ok(keyMatches('key=Space', ' '));
  assert.ok(keyMatches('key=Left', 'ArrowLeft'));
  assert.ok(!keyMatches('key=Escape', 'Enter'));
  assert.ok(!keyMatches('click', 'Escape'));
  const base = { width: 390, height: 844 };
  assert.deepEqual(overlayAt(base, 390, 844), { x: 0, y: 0 });
  assert.deepEqual(overlayAt(base, 390, 400), { x: 0, y: 444 });
  assert.deepEqual(overlayAt(base, 290, 200), { x: 50, y: 322 });
});

test('noteSummary says what a line does', () => {
  assert.equal(noteSummary(go), 'click · go → B');
  assert.equal(noteSummary({ ...go, text: 'Saves' }), 'click · go → B: Saves');
  assert.equal(noteSummary({ kind: 'when', condition: 'offline', action: 'back' }), 'when offline · back');
  assert.equal(noteSummary({ kind: 'note', text: 'Hi' }), 'Hi');
});

test('tokens: listed as JSON, tried on renders, and an edit read back', () => {
  const o = { fileName: '/w/a.kaku', themes: ['Dark'], fontDownload: false, tokens: ['Base:color.brand=#0F766E'] };
  assert.deepEqual(tokenListArgs(o), [
    'token',
    '-',
    '--stdin-filename',
    '/w/a.kaku',
    '--theme',
    'Dark',
    '--no-font-download',
    '--token',
    'Base:color.brand=#0F766E',
    '--format',
    'json',
  ]);
  const render = renderArgs({ ...o, scale: 2, maxSize: 4000 });
  assert.deepEqual(render.slice(render.indexOf('--token'), render.indexOf('--token') + 2), ['--token', 'Base:color.brand=#0F766E']);
  assert.deepEqual(tokenEditArgs({ fileName: '/w/a.kaku', token: 'Dark:color.bg=#000000' }), [
    'token',
    '-',
    '--stdin-filename',
    '/w/a.kaku',
    '--set',
    'Dark:color.bg=#000000',
    '--format',
    'json',
  ]);
  assert.deepEqual(parseTokenEdit('{"end":25,"file":null,"line":47,"start":24,"text":"7"}'), {
    file: null,
    line: 47,
    start: 24,
    end: 25,
    text: '7',
  });
  assert.equal(parseTokenEdit('{"file":null,"line":0,"start":1,"end":2,"text":""}'), undefined);
  assert.equal(parseTokenEdit('not json'), undefined);
});

test('the font picker asks kaku fonts for the list, a sample and a copy', () => {
  assert.deepEqual(fontListArgs({ fileName: '/w/a.kaku', fontDownload: true }), ['fonts', '-', '--stdin-filename', '/w/a.kaku', '--format', 'json']);
  assert.deepEqual(fontSampleArgs({ fileName: '/w/a.kaku', fontDownload: false, family: 'Plus Jakarta Sans' }), [
    'fonts',
    '-',
    '--stdin-filename',
    '/w/a.kaku',
    '--no-font-download',
    '--sample',
    'Plus Jakarta Sans',
    '-o',
    '-',
  ]);
  assert.deepEqual(fontCopyArgs({ fileName: '/w/a.kaku', fontDownload: true, family: 'Lora' }), ['fonts', '-', '--stdin-filename', '/w/a.kaku', '--copy', 'Lora']);
});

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
  renderArgs,
} from '../../src/cli';
const {
  afterMs,
  arrow,
  crosses,
  hotspotAt,
  hotspots,
  keyMatches,
  layerAt,
  layerName,
  layersOnLine,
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
    '-e', '-', '-t', 'png', '-s', '2', '--preview=4000', '-n', 'abc',
  ]);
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

test('arrow leaves the side that faces its target', () => {
  const right = arrow({ x: 0, y: 0, w: 100, h: 100 }, { x: 200, y: 0, w: 100, h: 100 });
  assert.match(right.d, /^M100,50 /);
  assert.deepEqual(right.end, { x: 200, y: 50 });
  const left = arrow({ x: 200, y: 0, w: 100, h: 100 }, { x: 0, y: 0, w: 100, h: 100 });
  assert.match(left.d, /^M200,50 /);
  const below = arrow({ x: 0, y: 0, w: 100, h: 40 }, { x: 0, y: 200, w: 100, h: 100 });
  assert.match(below.d, /^M50,40 /);
});

test('a lifted arrow arches up, and crosses finds the boards in between', () => {
  const s = { x: 0, y: 100, w: 100, h: 100 };
  const t = { x: 400, y: 100, w: 100, h: 100 };
  const flat = arrow(s, t);
  const arched = arrow(s, t, 120);
  assert.equal(arched.end.x, flat.end.x);
  assert.ok(arched.mid.y < flat.mid.y - 80);
  const between = { x: 200, y: 100, w: 100, h: 100 };
  assert.equal(crosses({ x: 50, y: 150 }, flat.end, [between]), true);
  assert.equal(crosses({ x: 50, y: 150 }, flat.end, [{ x: 200, y: 300, w: 100, h: 100 }]), false);
  assert.equal(crosses({ x: 50, y: 150 }, flat.end, [s, t]), false);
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

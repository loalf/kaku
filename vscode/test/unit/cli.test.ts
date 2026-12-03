import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { activeTheme, errorPlace, errorText, LayerMap, lintArgs, parseLayers, parseLint, parseList, parseThemes, renderArgs } from '../../src/cli';
const { layerAt, layersOnLine, shortPath } = require('../../../media/layers.js');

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
  assert.deepEqual(errorPlace(text), { file: 'pot.kaku', line: 2, message: "unknown keyword 'rectt'", count: 2 });
  assert.equal(errorPlace('kaku was not found'), undefined);
  assert.equal(errorPlace('C:\\d\\a.kaku:4:7: error: oops')?.file, 'a.kaku');
});

test('shortPath keeps the last three names of a layer path', () => {
  assert.equal(shortPath('Hero/Headline'), 'Hero / Headline');
  assert.equal(shortPath('Desktop/Hero/Copy/Headline'), '… / Hero / Copy / Headline');
});

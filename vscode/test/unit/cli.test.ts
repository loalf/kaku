import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { errorText, lintArgs, parseLint, parseList, parseThemes, renderArgs } from '../../src/cli';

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

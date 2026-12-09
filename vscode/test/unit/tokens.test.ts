import * as assert from 'node:assert/strict';
import { test } from 'node:test';
const T = require('../../../media/tokens.js');

/** A list as `kaku token --format json` gives it, cut down. */
const LIST = {
  themes: ['Mode/Light', 'Mode/Dark'],
  shown: ['Mode/Light'],
  types: ['color', 'border-radius', 'spacing', 'font-family', 'typography'],
  tokens: [
    { name: 'space.md', type: 'spacing', class: 'number', value: 16, refs: [], defs: [{ set: 'Base', value: '16', themes: ['Mode/Light', 'Mode/Dark'] }] },
    { name: 'color.brand', type: 'color', class: 'color', value: '#4338CA', refs: [], defs: [{ set: 'Base', value: '#4338CA', themes: ['Mode/Light', 'Mode/Dark'] }] },
    { name: 'color.focus', type: 'color', class: 'color', value: '#4338CA', refs: ['color.brand'], defs: [{ set: 'Base', value: '{color.brand}', themes: ['Mode/Light', 'Mode/Dark'] }] },
    {
      name: 'color.bg',
      type: 'color',
      class: 'color',
      value: '#FFFFFF',
      values: { 'Mode/Light': '#FFFFFF', 'Mode/Dark': '#0B1220' },
      varies: true,
      refs: [],
      defs: [
        { set: 'Dark', value: '#0B1220', themes: ['Mode/Dark'] },
        { set: 'Light', value: '#FFFFFF', themes: ['Mode/Light'] },
      ],
    },
    {
      name: 'type.h',
      type: 'typography',
      class: 'typography',
      value: { font: 'Inter', size: 52, lh: 1.1, weight: '800', ls: -1.2 },
      refs: [],
      defs: [{ set: 'Base', value: { font: 'Inter', size: '52' }, themes: [] }],
    },
  ],
};

test('sections come by type: colour, typography and font family first', () => {
  const s = T.sections(LIST);
  assert.deepEqual(
    s.map((x: { label: string; tokens: unknown[] }) => [x.label, x.tokens.length]),
    [
      ['Colour', 3],
      ['Typography', 1],
      ['Spacing', 1],
    ],
  );
});

test('the filter matches names and values', () => {
  const brand = LIST.tokens[1];
  assert.ok(T.matches(brand, 'brand'));
  assert.ok(T.matches(brand, '#43'));
  assert.ok(!T.matches(brand, 'space'));
  assert.ok(T.matches(LIST.tokens[0], '16'));
});

test('rows show an alias as written, typography in one line', () => {
  assert.equal(T.rowText(LIST.tokens[2], LIST.shown), '{color.brand}');
  assert.equal(T.rowText(LIST.tokens[2], LIST.shown, undefined, '#000000'), '#4338CA');
  assert.equal(T.rowText(LIST.tokens[1], LIST.shown), '#4338CA');
  assert.equal(T.summary(LIST.tokens[2]), '#4338CA');
  assert.equal(T.summary(LIST.tokens[4]), 'Inter 52/1.1 · 800 · −1.2');
  assert.equal(T.summary({ ...LIST.tokens[0], type: 'opacity', value: 0.4 }), '40%');
});

test('the theme note names the theme shown and the one a split swatch shows', () => {
  assert.equal(T.themeNote(LIST), 'Values in Light. A split swatch: Light | Dark.');
  // Two groups: the split is within the group of the other theme.
  const two = { ...LIST, themes: ['Mode/Light', 'Mode/Dark', 'Brand/A', 'Brand/B'], shown: ['Brand/A', 'Mode/Light'] };
  assert.equal(T.themeNote(two), 'Values in A + Light. A split swatch: Light | Dark.');
  assert.equal(T.themeNote({ ...LIST, themes: [], shown: [] }), undefined);
});

test("a token's fields put the theme shown first", () => {
  const f = T.fields(LIST.tokens[3], LIST.shown);
  assert.deepEqual(
    f.map((x: { label: string; def: { set: string } }) => [x.label, x.def.set]),
    [
      ['Light', 'Light'],
      ['Dark', 'Dark'],
    ],
  );
  // Without themes, the set names the field.
  assert.equal(T.fields(LIST.tokens[4], LIST.shown)[0].label, 'Base');
});

test('specs are what kaku --token and --set take', () => {
  assert.equal(T.spec('Dark', 'color.bg', undefined, '#000000'), 'Dark:color.bg=#000000');
  assert.equal(T.spec('Base', 'type.h', 'size', '48'), 'Base:type.h/size=48');
});

test("a token's layers include those of the tokens that refer to it", () => {
  const map = {
    layers: [
      { id: 'a', tokens: ['color.brand'] },
      { id: 'b', tokens: ['color.focus', 'space.md'] },
      { id: 'c', tokens: ['color.bg'] },
      { id: 'd' },
    ],
  };
  assert.deepEqual(
    T.users(map, LIST, 'color.brand').map((l: { id: string }) => l.id),
    ['a', 'b'],
  );
  assert.deepEqual(T.referrers(LIST, 'color.brand'), ['color.focus']);
  assert.deepEqual(T.users(undefined, LIST, 'color.brand'), []);
});

test('a reference counts only in the themes shown', () => {
  // color.text refers to color.brand in Dark only.
  const text = {
    name: 'color.text',
    type: 'color',
    class: 'color',
    value: '#000000',
    refs: ['color.brand'],
    defs: [
      { set: 'Light', value: '#000000', themes: ['Mode/Light'] },
      { set: 'Dark', value: '{color.brand}', themes: ['Mode/Dark'] },
    ],
    usedOn: { Home: 3, Settings: 1 },
  };
  const list = { ...LIST, tokens: [...LIST.tokens.map((t) => ({ ...t, usedOn: t.name === 'color.brand' ? { Home: 2 } : {} })), text] };
  const map = { layers: [{ id: 'a', tokens: ['color.text'] }] };
  assert.deepEqual(T.users(map, list, 'color.brand'), []);
  assert.deepEqual(T.referrers(list, 'color.brand'), ['color.focus']);
  assert.deepEqual(T.usedOnPages(list, 'color.brand'), { Home: 2 });
  const dark = { ...list, shown: ['Mode/Dark'] };
  assert.equal(T.users(map, dark, 'color.brand').length, 1);
  assert.deepEqual(T.usedOnPages(dark, 'color.brand'), { Home: 5, Settings: 1 });
  // Loops are found through any theme.
  assert.ok(T.standsFor(list, 'color.brand', false).has('color.text'));
});

test('contrast pairs a text with the layer painted under it', () => {
  const map = {
    layers: [
      { id: 'page', kind: 'board', x: 0, y: 0, width: 400, height: 400, fillToken: 'color.bg' },
      // A button filled with the brand, an outline only around a field.
      { id: 'button', kind: 'rect', x: 10, y: 10, width: 100, height: 40, fillToken: 'color.brand' },
      { id: 'label', kind: 'text', x: 20, y: 20, width: 40, height: 20, fillToken: 'color.bg' },
      { id: 'field', kind: 'rect', x: 10, y: 100, width: 200, height: 40, tokens: ['color.brand'] },
      { id: 'hint', kind: 'text', x: 20, y: 110, width: 40, height: 20, fillToken: 'color.focus' },
      // A literal fill under a text.
      { id: 'card', kind: 'rect', x: 10, y: 200, width: 200, height: 100, fill: '#FAFAFA' },
      { id: 'title', kind: 'text', x: 20, y: 210, width: 40, height: 20, fillToken: 'color.brand' },
    ],
  };
  const pairs = T.contrastPairs(map, LIST, 'color.brand');
  assert.deepEqual(
    pairs.map((p: { fg: string; bgToken?: string; bgHex?: string; role: string }) => [p.fg, p.bgToken ?? p.bgHex, p.role]),
    [
      ['color.bg', 'color.brand', 'background'],
      // color.focus refers to color.brand: the hint on the page counts for it, not on the outlined field.
      ['color.focus', 'color.bg', 'text'],
      ['color.brand', '#FAFAFA', 'text'],
    ],
  );
  assert.deepEqual(T.contrastPairs(undefined, LIST, 'color.brand'), []);
});

test('colours: hex in and out, HSV round trips, contrast', () => {
  assert.deepEqual(T.parseHex('#abc'), { hex: '#AABBCC', alpha: 1 });
  assert.equal(T.parseHex('#00000080').alpha.toFixed(2), '0.50');
  assert.equal(T.parseHex('#12345'), undefined);
  assert.equal(T.hexWithAlpha('#4338ca', 1), '#4338CA');
  assert.equal(T.hexWithAlpha('#000000', 0.5), '#00000080');
  for (const hex of ['#4338CA', '#0F766E', '#FFFFFF', '#000000', '#E5489B']) {
    const { h, s, v } = T.hexToHsv(hex);
    assert.equal(T.hsvToHex(h, s, v), hex);
  }
  assert.equal(Math.round(T.contrast('#000000', '#FFFFFF')), 21);
  assert.equal(T.contrast('#777777', '#777777'), 1);
});

test('typed numbers: plain, or maths on the value', () => {
  assert.equal(T.typedNumber('24', 16), 24);
  assert.equal(T.typedNumber('-1.2', 0), -1.2);
  assert.equal(T.typedNumber('+4', 16), 20);
  assert.equal(T.typedNumber('*1.5', 16), 24);
  assert.equal(T.typedNumber('/2', 16), 8);
  assert.equal(T.typedNumber('- 2', 16), 14);
  assert.equal(T.typedNumber('{space.md}*2', 16), undefined);
  assert.equal(T.snap(17, false), 16);
  assert.equal(T.snap(17.26, true), 17.3);
});

test('a half-typed value is not tried', () => {
  assert.match(T.quickCheck('color', 'color', '#E6E9F'), /Not a colour/);
  assert.equal(T.quickCheck('color', 'color', '#E6E9F4'), undefined);
  assert.equal(T.quickCheck('color', 'color', '{color.line}'), undefined);
  assert.match(T.quickCheck('color', 'color', '{color.li'), /ends with/);
  assert.equal(T.quickCheck('number', 'spacing', '{space.sm} * 2'), undefined);
  assert.match(T.quickCheck('number', 'spacing', '12px'), /Not a number/);
  assert.equal(T.quickCheck('font-weight', 'font-weight', 'bold'), undefined);
  assert.match(T.quickCheck('font-weight', 'font-weight', '850'), /100 to 900/);
});

/** As `kaku fonts --format json` lists them, cut down. */
const FONTS = {
  folders: [{ dir: '/w/fonts', families: [{ family: 'Caladea', weights: [400, 700] }] }],
  fontsDir: '/w/fonts',
  google: {
    families: [
      { family: 'Inter', category: 'Sans Serif', weights: [100, 400, 900], popularity: 1 },
      { family: 'Lora', category: 'Serif', weights: [400, 700], popularity: 2 },
      { family: 'Caladea', category: 'Serif', weights: [400, 700], popularity: 3 },
      { family: 'Lobster', category: 'Display', weights: [400], popularity: 4 },
    ],
    error: null,
  },
  cached: ['Inter'],
  system: [
    { family: 'DejaVu Sans', weights: [400, 700] },
    { family: 'Inter', weights: [400] },
  ],
};

test('a font comes from where kaku would take it', () => {
  assert.equal(T.fontSource(FONTS, 'caladea'), 'folder');
  assert.equal(T.fontSource(FONTS, 'Lora'), 'google');
  assert.equal(T.fontSource(FONTS, 'DejaVu Sans'), 'system');
  assert.equal(T.fontSource(FONTS, 'Comic Neue'), 'missing');
  assert.equal(T.fontSource(undefined, 'Lora'), undefined);
  // Offline, the cache stands for Google Fonts.
  assert.equal(T.fontSource({ ...FONTS, google: { families: null, error: 'offline' } }, 'Inter'), 'google');
});

test('the picker lists each font once, in kaku order', () => {
  const groups = T.fontGroups(FONTS, ['Inter'], '', 'all');
  assert.deepEqual(
    groups.map((g: { label: string; rows: { family: string }[] }) => [g.label, g.rows.map((r) => r.family)]),
    [
      ['In this drawing', ['Inter']],
      ['Fonts folder · fonts/', ['Caladea']],
      ['Google Fonts · 2', ['Lora', 'Lobster']],
      ['On this computer only', ['DejaVu Sans']],
    ],
  );
  assert.deepEqual(groups[0].rows[0].weights, [100, 400, 900]);
  // A kind filters Google Fonts; a search filters them all.
  const serif = T.fontGroups(FONTS, [], 'o', 'serif');
  assert.deepEqual(
    serif.map((g: { label: string; rows: { family: string }[] }) => [g.label, g.rows.map((r) => r.family)]),
    [['Google Fonts · 1 serif', ['Lora']]],
  );
  assert.equal(T.fontKind('Handwriting'), 'display');
  assert.equal(T.fontCount(FONTS), 5);
});

test('a chip leaves out the start the tokens of its type share', () => {
  assert.equal(T.sharedStart(['color.gray.50', 'color.gray.900', 'color.teal']), 'color.');
  assert.equal(T.sharedStart(['space.sm', 'space.md']), 'space.');
  // A start is never a whole name, and one name shares nothing.
  assert.equal(T.sharedStart(['font', 'font.ui']), '');
  assert.equal(T.sharedStart(['space.md']), '');
  assert.equal(T.chipName(LIST, 'color.brand'), 'brand');
  assert.equal(T.chipName(LIST, 'space.md'), 'space.md');
  assert.equal(T.chipName(LIST, 'not.there'), 'not.there');
  assert.equal(T.chipFormula(LIST, ' {color.brand} * 2 '), '{brand} * 2');
});

test('a written value is a reference, a formula or a value', () => {
  assert.equal(T.valueForm('{color.brand}'), 'ref');
  assert.equal(T.valueForm('{space.md} * 2'), 'formula');
  assert.equal(T.valueForm('16'), 'value');
  assert.equal(T.valueForm('#4338CA'), 'value');
  assert.equal(T.valueForm(16), 'value');
});

test('the dialog says which themes a write reaches', () => {
  assert.equal(T.reach(LIST, { set: 'Base', themes: ['Mode/Light', 'Mode/Dark'] }), 'In the Base set: every theme changes');
  assert.equal(T.reach(LIST, { set: 'Base', themes: [] }), 'In the Base set: every theme changes');
  assert.equal(T.reach(LIST, { set: 'Light', themes: ['Mode/Light'] }), 'In the Light set: Dark keeps its own');
  assert.equal(T.reach({ ...LIST, themes: [] }, { set: 'Base', themes: [] }), 'In the Base set');
});

test('contrast failures go to the text colour and the colour under it', () => {
  const map = {
    layers: [
      { id: 'page', kind: 'board', x: 0, y: 0, width: 400, height: 400, fillToken: 'color.bg' },
      // #4338CA on white is 7.9: it passes. On #B0B0B0 it is 3.6: too little for a small text, enough for a large one.
      { id: 'small', kind: 'text', x: 20, y: 20, width: 40, height: 20, fillToken: 'color.brand' },
      { id: 'big', kind: 'text', x: 20, y: 60, width: 40, height: 20, fillToken: 'color.focus', large: true },
    ],
  };
  const light = (n: string) => LIST.tokens.find((t: { name: string }) => t.name === n)?.value;
  assert.deepEqual(T.contrastFailures(map, LIST, light), {});
  const grey = (n: string) => (n === 'color.bg' ? '#B0B0B0' : light(n));
  const out = T.contrastFailures(map, LIST, grey);
  assert.deepEqual(Object.keys(out).sort(), ['color.bg', 'color.brand']);
  assert.equal(out['color.brand'].needed, 4.5);
  assert.equal(out['color.bg'].fg, 'color.brand');
  assert.deepEqual(T.contrastFailures(undefined, LIST, grey), {});
});

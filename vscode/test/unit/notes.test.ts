import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { entryWords, findScreen, handoffArgs, hoverMarkdown, hoverSubject, md, parseHandoff, tokens } from '../../src/notes';

// `kaku handoff --format json` of:
//
//   page App
//   board Home 390x844 #fff start=Onboarding
//     note "The first screen after sign-in."
//     rect Save 20,700 350x48 #36c
//     on Save click go Detail "Saves the draft"
//     use Button 20,600
//     when "offline" go Offline
//   board Detail 390x844 #eee
//     … on Back click back, on More click open Menu
//   board Menu 390x300 #fff
//     … on Close click close
//   board Offline 390x844 #fcc
//   page Components
//   component Button 120x40 #36c   (State=Default, State=Hover)
//     on hover set State=Hover
//     note "Every button."
const FLOW = `{"file":"flow","flows":[{"name":"Onboarding","start":"Home"}],"pages":[{"name":"App","notes":[],"screens":[{"name":"Home","line":2,"width":390.0,"height":844.0,"start":"Onboarding","entries":[{"layer":"","kind":"note","text":"The first screen after sign-in.","source":"note \\"The first screen after sign-in.\\"","line":3},{"layer":"","kind":"when","condition":"offline","action":"go","target":"Offline","source":"when offline go Offline","line":7},{"layer":"Save","kind":"on","trigger":"click","action":"go","target":"Detail","text":"Saves the draft","source":"on click go Detail \\"Saves the draft\\"","line":5}],"reachedFrom":[],"components":["Button"]},{"name":"Detail","line":8,"width":390.0,"height":844.0,"entries":[{"layer":"Back","kind":"on","trigger":"click","action":"back","source":"on click back","line":10},{"layer":"More","kind":"on","trigger":"click","action":"open","target":"Menu","source":"on click open Menu","line":12}],"reachedFrom":[{"screen":"Home","layer":"Save","kind":"on","trigger":"click","action":"go","target":"Detail","text":"Saves the draft","source":"on click go Detail \\"Saves the draft\\"","line":5}],"components":[]},{"name":"Menu","line":13,"width":390.0,"height":300.0,"entries":[{"layer":"Close","kind":"on","trigger":"click","action":"close","source":"on click close","line":15}],"reachedFrom":[{"screen":"Detail","layer":"More","kind":"on","trigger":"click","action":"open","target":"Menu","source":"on click open Menu","line":12}],"components":[]},{"name":"Offline","line":16,"width":390.0,"height":844.0,"entries":[],"reachedFrom":[{"screen":"Home","layer":"","kind":"when","condition":"offline","action":"go","target":"Offline","source":"when offline go Offline","line":7}],"components":[]}]}],"components":[{"name":"Button","entries":[{"layer":"","kind":"on","trigger":"hover","action":"set","target":"State=Hover","source":"on hover set State=Hover","line":21},{"layer":"","kind":"note","text":"Every button.","source":"note \\"Every button.\\"","line":22}]}],"unreached":[]}`;
const h = parseHandoff(FLOW)!;
const link = (line: number) => `file:///d/flow.kaku#L${line}`;

test('handoff runs on stdin, without downloading fonts, as JSON', () => {
  assert.deepEqual(handoffArgs('/d/flow.kaku'), [
    'handoff',
    '-',
    '--stdin-filename',
    '/d/flow.kaku',
    '--no-font-download',
    '--format',
    'json',
  ]);
  assert.equal(parseHandoff('not json'), undefined);
  assert.equal(parseHandoff('{}'), undefined);
  assert.equal(h.pages[0].screens.length, 4);
});

test('tokens keep quoted strings whole, and stop at a comment', () => {
  assert.deepEqual(
    tokens('  on "Action bar/Añadir" click go "Pack · added" # done').map((t) => t.text),
    ['on', 'Action bar/Añadir', 'click', 'go', 'Pack · added'],
  );
  const t = tokens('use Button name="Main CTA"');
  assert.deepEqual(
    t.map((x) => x.text),
    ['use', 'Button', 'name="Main CTA"'],
  );
  assert.deepEqual([t[1].start, t[1].end], [4, 10]);
  assert.equal(tokens('note "say \\"hi\\""')[1].text, 'say "hi"');
});

test('a hover is over the board an on or when line leads to, a screen, or a component', () => {
  const on = '  on Save click go Detail "Saves the draft"';
  assert.deepEqual(hoverSubject(on, on.indexOf('Detail') + 2), {
    kind: 'target',
    name: 'Detail',
    start: on.indexOf('go'),
    end: on.indexOf('Detail') + 6,
  });
  assert.equal(hoverSubject(on, on.indexOf('Saves')), undefined);
  assert.equal(hoverSubject(on, 3), undefined);
  assert.equal(hoverSubject('  on click open Menu', 18)?.name, 'Menu');
  assert.equal(hoverSubject('  on click back', 12), undefined);
  assert.equal(hoverSubject('  when "offline" go Offline', 22)?.name, 'Offline');
  assert.equal(hoverSubject('  on "click" hover go X', 21)?.name, 'X');
  assert.equal(hoverSubject('board Home 390x844', 7)?.kind, 'screen');
  assert.equal(hoverSubject('  board Card 10x10', 9), undefined);
  assert.equal(hoverSubject('board Home 390x844', 13), undefined);
  assert.equal(hoverSubject('  use Button 20,600', 8)?.kind, 'component');
});

test('targets name a board, or its page too', () => {
  assert.equal(findScreen(h, 'Menu')?.screen.line, 13);
  assert.equal(findScreen(h, 'App/Menu')?.screen.line, 13);
  assert.equal(findScreen(h, 'Other/Menu'), undefined);
  assert.equal(findScreen(h, 'Nowhere'), undefined);
});

test('a screen hover says where it is, its notes, its lines and what leads to it', () => {
  const home = hoverMarkdown(h, { kind: 'screen', name: 'Home', start: 6, end: 10 }, 2, link)!;
  assert.match(home, /^\*\*Home\*\* · screen on page App · 390×844 · \[line 2\]\(file:\/\/\/d\/flow\.kaku#L2\)/);
  assert.match(home, /▶ The flow \*\*Onboarding\*\* starts here\./);
  assert.match(home, /The first screen after sign-in\./);
  assert.match(home, /- \*Save\* · click → go to \*\*Detail\*\*: Saves the draft \(\[line 5\]/);
  assert.match(home, /- when offline → go to \*\*Offline\*\*/);
  const menu = hoverMarkdown(h, { kind: 'target', name: 'Menu', start: 0, end: 1 }, 1, link)!;
  assert.match(menu, /\*\*Reached from\*\*\n- \*\*Detail\*\* · \*More\* · click/);
  assert.match(menu, /- \*Close\* · click → close what is open/);
  // A board no line is about has no hover on its own line, but one that leads to it.
  const lone = { ...h, pages: [{ ...h.pages[0], screens: [{ ...h.pages[0].screens[3], reachedFrom: [] }] }] };
  assert.equal(hoverMarkdown(lone, { kind: 'screen', name: 'Offline', start: 0, end: 1 }, 16, link), undefined);
  assert.match(hoverMarkdown(lone, { kind: 'target', name: 'Offline', start: 0, end: 1 }, 7, link)!, /^\*\*Offline\*\*/);
});

test('a use hover lists the lines the copy has from its component', () => {
  const b = hoverMarkdown(h, { kind: 'component', name: 'Button', start: 0, end: 1 }, 6, link)!;
  assert.match(b, /^\*\*Button\*\* · its copies have these lines/);
  assert.match(b, /- hover → set State=Hover \(\[line 21\]/);
  assert.match(b, /- Every button\. \(\[line 22\]/);
  assert.equal(hoverMarkdown(h, { kind: 'component', name: 'Card', start: 0, end: 1 }, 6, link), undefined);
  assert.equal(hoverMarkdown(h, { kind: 'component', name: 'Lib/Button', start: 0, end: 1 }, 6, link)?.startsWith('**Button**'), true);
});

test('words for lines, and Markdown kept literal', () => {
  assert.equal(entryWords({ layer: '', kind: 'on', trigger: 'key=Escape', action: 'back', source: '', line: 1 }), 'key=Escape → go back');
  assert.equal(entryWords({ layer: '', kind: 'on', trigger: 'click', text: 'Ticks it', source: '', line: 1 }), 'click: Ticks it');
  assert.equal(md('*a* [b]'), '\\*a\\* \\[b\\]');
  assert.equal(md('sign-in, 1.5s. #1'), 'sign-in, 1.5s. #1');
  assert.equal(md('# Not a heading'), '\\# Not a heading');
  assert.equal(md('- not a list'), '\\- not a list');
  assert.equal(md('2. not a list'), '2\\. not a list');
});

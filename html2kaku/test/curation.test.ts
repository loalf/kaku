// Curation without a browser or the API: a small page built by hand, a
// curation file, and a made-up answer from Claude.

import assert from "node:assert/strict";
import { test } from "node:test";
import { build, type BuildInput } from "../src/build.ts";
import { mergeAnswer, request, type Answer } from "../src/curate.ts";
import { emptyCuration, type Curation } from "../src/curation.ts";
import type { PageData, RawNode, TextStyle } from "../src/ir.ts";
import { mergeVariants, type Line } from "../src/variants.ts";

const style = (color: string): TextStyle => ({
  family: "Inter", size: 15, weight: 600, lineHeight: 22, letterSpacing: 0, align: "left",
  italic: false, underline: false, strike: false, transform: "none", color,
});

let ids = 0;
function node(p: Partial<RawNode> & Pick<RawNode, "x" | "y" | "w" | "h">): RawNode {
  return {
    id: `n${ids++}`, tag: "div", name: "div", classes: [], kind: "box", opacity: 1, fills: [], border: null, sides: [],
    radius: null, shadows: [], blur: 0, clip: false, layout: null, children: [], ...p,
  };
}

/** A button: 22px padding, a label; primary ones are filled, ghost ones have a border. */
function button(kind: "primary" | "ghost", x: number, y: number, label: string, w: number): RawNode {
  const primary = kind === "primary";
  const inset: [number, number, number, number] = primary ? [12, 22, 12, 22] : [13, 23, 13, 23];
  return node({
    tag: "a", name: "btn", classes: ["btn", `btn-${kind}`], x, y, w: w + inset[1] + inset[3], h: 22 + inset[0] + inset[2],
    fills: primary ? [{ type: "color", color: "#E4572E" }] : [], border: primary ? null : { color: "#E5E7EB", width: 1, dash: "solid" },
    radius: [999, 999, 999, 999],
    layout: { display: "flex", direction: "row", inset, gap: [0, 0], alignItems: "center", justifyContent: "start", wrap: false },
    children: [
      node({
        tag: "span", name: "label", kind: "text", x: x + inset[3], y: y + inset[0], w, h: 22,
        text: { content: label, style: style(primary ? "#FFFFFF" : "#111827"), lines: 1, wrapWidth: 0 },
      }),
    ],
  });
}

function page(): PageData {
  const actions = node({
    tag: "section", name: "actions", classes: ["actions"], x: 0, y: 0, w: 800, h: 100,
    children: [button("primary", 20, 20, "Start", 50), button("primary", 140, 20, "Join", 40), button("ghost", 260, 20, "Learn more", 90)],
  });
  const footer = node({ tag: "footer", name: "footer", classes: ["footer"], x: 0, y: 100, w: 800, h: 100, children: [button("ghost", 20, 120, "Contact", 70)] });
  const root = node({ tag: "body", name: "body", x: 0, y: 0, w: 800, h: 200, fills: [{ type: "color", color: "#FFFFFF" }], children: [actions, footer] });
  return { url: "https://example.test/", title: "Example", width: 800, height: 200, root, vars: [], warnings: [] };
}

const input = (curation: Curation): BuildInput => ({
  light: page(), dark: null, assets: new Map(), viewport: { width: 800, height: 600 }, infer: true, fontMap: {}, minRepeat: 2, curation,
});

test("variants: what differs goes on the variant line, and any member can be the base", () => {
  const primary: Line[] = [
    { indent: "", parts: ["component", "Btn/Primary", "w=hug", "h=46", "0,0", "{brand}", "r=99", "layout=row", "padding=12,22,12,22"] },
    { indent: "  ", parts: ["text", "label", '"Start"', "{white}", "typo={typo-button}"] },
  ];
  const ghost: Line[] = [
    { indent: "", parts: ["component", "Btn/Ghost", "w=hug", "h=48", "0,100", "none", "r=99", "stroke={line}/1/inner", "layout=row", "padding=13,23,13,23"] },
    { indent: "  ", parts: ["text", "label", '"Learn more"', "{ink}", "typo={typo-button}"] },
  ];
  // Ghost first: Primary has no stroke, which a variant line can't take away, so Primary is the base.
  const merged = mergeVariants("Button", "Kind", [{ value: "Ghost", lines: ghost }, { value: "Primary", lines: primary }], new Set());
  assert.ok(typeof merged !== "string", String(merged));
  assert.deepEqual(
    merged.map((l) => l.indent + l.parts.join(" ")),
    [
      "component Button w=hug h=46 0,0 {brand} r=99 layout=row padding=12,22,12,22",
      '  variant Kind=Ghost none h=48 padding=13,23,13,23 stroke={line}/1/inner label="Learn more" label.color={ink}',
      "  variant Kind=Primary",
      '  text label "Start" {white} typo={typo-button}',
    ],
  );
  const other: Line[] = [primary[0], { indent: "  ", parts: ["rect", "dot", "0,0", "4x4", "{brand}"] }];
  assert.match(String(mergeVariants("Button", "Kind", [{ value: "A", lines: primary }, { value: "B", lines: other }], new Set())), /different shape/);
});

test("curation: renames, variant sets, and the Site page's copies pick the variant", () => {
  const plain = build(input(emptyCuration()));
  const keys = Object.fromEntries(plain.components.list.map((c) => [c.name, c.key]));
  assert.deepEqual(Object.keys(keys).sort(), ["Btn/Ghost", "Btn/Primary"]);
  const cur: Curation = {
    ...emptyCuration(),
    page: "Home",
    board: "HomePage",
    boards: { actions: "Actions" },
    variants: [{ name: "Button", property: "Kind", members: [{ key: keys["Btn/Primary"], value: "Primary" }, { key: keys["Btn/Ghost"], value: "Ghost" }] }],
    tokens: { "color|#E4572E|#E4572E": "color-brand" },
  };
  const curated = build(input(cur));
  assert.deepEqual(curated.notes, []);
  const t = curated.text;
  assert.match(t, /^page Home$/m);
  assert.match(t, /^board HomePage 800x200/m);
  assert.match(t, /^ {2}board Actions /m);
  assert.match(t, /^component Button w=hug h=46 .*\{color-brand\}/m);
  assert.match(t, /^ {2}variant Kind=Primary$/m);
  assert.match(t, /^ {2}variant Kind=Ghost none .*stroke=/m);
  assert.match(t, /^ {4}use Button 260,20 Kind=Ghost name=btn-3$/m);
  assert.match(t, /^ {4}use Button 20,20 Kind=Ghost name=btn label="Contact"$/m);
  assert.doesNotMatch(t, /Btn\//);
});

test("curation: a component left out is drawn as plain shapes", () => {
  const plain = build(input(emptyCuration()));
  const ghost = plain.components.list.find((c) => c.name === "Btn/Ghost")!;
  const cur: Curation = { ...emptyCuration(), components: { [ghost.key]: { name: "Ghost", keep: false } } };
  const t = build(input(cur)).text;
  assert.doesNotMatch(t, /Ghost/);
  assert.match(t, /^ {4}board btn-3 /m);
});

test("curation: Claude's answer is checked before it goes into the file", () => {
  const plain = build(input(emptyCuration()));
  const req = request(plain, emptyCuration(), [800, 200], false, { url: "https://example.test/", title: "Example" });
  assert.equal(req.open.groups.length, 1);
  const [p, g] = req.open.groups[0];
  const notes: string[] = [];
  const answer: Answer = {
    page: "Home",
    board: "Home Page", // a space: not a layer name
    boards: [{ key: "actions", name: "Actions" }, { key: "nowhere", name: "Ghost" }],
    components: [{ key: p.key, name: "Button/Primary", keep: true, note: "the main call to action" }],
    variants: [
      { name: "Button", property: "Kind", members: [{ key: p.key, value: "Primary" }, { key: g.key, value: "Ghost" }] },
      { name: "Again", property: "Kind", members: [{ key: p.key, value: "A" }, { key: g.key, value: "B" }] },
    ],
    tokens: [{ key: "color|#E4572E|#E4572E", name: "color-brand" }, { key: "color|#FFFFFF|#FFFFFF", name: "color-brand" }],
    typography: [],
  };
  const cur = mergeAnswer(emptyCuration(), answer, req.open, plain, false, notes);
  assert.equal(cur.page, "Home");
  assert.equal(cur.board, undefined);
  assert.deepEqual(cur.boards, { actions: "Actions" });
  assert.equal(cur.components[p.key].name, "Button/Primary");
  assert.deepEqual(cur.variants.map((v) => v.name), ["Button"]);
  assert.deepEqual(cur.tokens, { "color|#E4572E|#E4572E": "color-brand" });
  assert.equal(notes.length, 2, notes.join("\n"));
  // Asked again with the file filled in, only what is still open is new.
  const again = request(build(input(cur)), cur, [800, 200], false, { url: "", title: "" });
  assert.deepEqual([...again.open.components], []);
  assert.equal(again.open.groups.length, 0);
});

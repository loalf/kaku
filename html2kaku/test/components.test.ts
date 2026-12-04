// Finding components on pages built by hand: colours and SVGs that differ
// between copies, and boxes inside a component that grow with their text.

import assert from "node:assert/strict";
import { test } from "node:test";
import { build, type BuildInput } from "../src/build.ts";
import { rasterSlots } from "../src/components.ts";
import { emptyCuration } from "../src/curation.ts";
import type { PageData, RawNode, SvgPath, TextStyle } from "../src/ir.ts";

const style = (color = "#111827", size = 14): TextStyle => ({
  family: "Inter", size, weight: 400, lineHeight: 20, letterSpacing: 0, align: "left",
  italic: false, underline: false, strike: false, transform: "none", color,
});

let ids = 0;
function node(p: Partial<RawNode> & Pick<RawNode, "x" | "y" | "w" | "h">): RawNode {
  return {
    id: `n${ids++}`, tag: "div", name: "div", classes: [], kind: "box", opacity: 1, fills: [], border: null, sides: [],
    radius: null, shadows: [], blur: 0, clip: false, layout: null, children: [], ...p,
  };
}

const text = (name: string, x: number, y: number, w: number, content: string, color?: string): RawNode =>
  node({ tag: "span", name, kind: "text", x, y, w, h: 20, text: { content, style: style(color), lines: 1, wrapWidth: 0 } });

const page = (children: RawNode[], h = 400): PageData => ({
  url: "https://example.test/", title: "Example", width: 800, height: h, warnings: [], vars: [],
  root: node({ tag: "body", name: "body", x: 0, y: 0, w: 800, h, fills: [{ type: "color", color: "#FFFFFF" }], children }),
});

const input = (p: PageData, assets = new Map<string, string>()): BuildInput => ({
  light: p, dark: null, assets, viewport: { width: 800, height: 600 }, infer: false, fontMap: {}, minRepeat: 2, curation: emptyCuration(),
});

/** A feed row: a coloured avatar, a name that hugs its text, and a count against the right edge. */
function row(y: number, color: string, name: string, nameW: number, count: string, countW: number): RawNode {
  const label = node({
    tag: "span", name: "count", classes: ["count"], x: 380 - countW - 8, y: y + 10, w: countW + 8, h: 20,
    fills: [{ type: "color", color: "#F3F4F6" }], radius: [4, 4, 4, 4],
    layout: { display: "inline-flex", direction: "row", inset: [0, 4, 0, 4], gap: [0, 0], alignItems: "center", justifyContent: "start", wrap: false },
    children: [text("value", 380 - countW - 4, y + 10, countW, count)],
  });
  return node({
    tag: "li", name: "item", classes: ["item"], x: 0, y, w: 400, h: 40, border: { color: "#E5E7EB", width: 1, dash: "solid" },
    children: [
      node({ tag: "span", name: "avatar", classes: ["avatar"], x: 10, y: y + 8, w: 24, h: 24, fills: [{ type: "color", color }], radius: [12, 12, 12, 12] }),
      node({ tag: "a", name: "who", classes: ["who"], x: 44, y: y + 10, w: nameW, h: 20, children: [text("label", 44, y + 10, nameW, name)] }),
      label,
    ],
  });
}

test("components: copies override a child's colour, and keep a label against the right edge", () => {
  const p = page([row(0, "#7C3AED", "Ana", 30, "3", 8), row(50, "#0891B2", "Bartholomew", 90, "120", 24), row(100, "#16A34A", "Li", 14, "7", 8)]);
  const t = build(input(p)).text;
  assert.match(t, /^component Item 400x40 /m);
  // The count keeps its right edge: a board that places it at the end.
  assert.match(t, /^ {2}board count-anchor 380x20 0,10 none clip=no layout=row justify-content=end\n {4}use Count name=count$/m);
  assert.match(t, /^component Count w=hug h=20 .* layout=row padding=0,4,0,4$/m);
  assert.match(t, /^ {2}use Item 0,50 name=item-2 avatar=#0891B2 who\/label="Bartholomew" count-anchor\/count\/value="120"$/m);
  assert.match(t, /^ {2}use Item 0,100 name=item-3 avatar=#16A34A who\/label="Li" count-anchor\/count\/value="7"$/m);
});

test("components: a link's text colour is its look, not an override", () => {
  const link = (x: number, color: string, label: string) =>
    node({ tag: "a", name: "link", classes: ["link"], x, y: 0, w: 60, h: 20, children: [text("label", x, 0, 60, label, color)] });
  const t = build(input(page([link(0, "#E11D48", "One"), link(100, "#E11D48", "Two"), link(200, "#111827", "Three"), link(300, "#111827", "Four")]))).text;
  assert.equal(t.match(/^component /gm)?.length, 2);
});

test("components: SVGs that differ between copies become images; the same SVG stays paths", () => {
  const path = (d: string, x: number, y: number): SvgPath => ({ d, m: [1, 0, 0, 1, x, y], fill: "#E11D48", stroke: null, strokeWidth: 1, cap: "butt", opacity: 1 });
  const card = (x: number, chart: string, title: string) =>
    node({
      tag: "article", name: "card", classes: ["card"], x, y: 0, w: 180, h: 140, fills: [{ type: "color", color: "#F9FAFB" }],
      children: [
        node({ tag: "svg", name: "chart", kind: "svg", x: x + 10, y: 10, w: 160, h: 80, svg: { paths: [path(chart, x + 10, 10)] } }),
        node({ tag: "svg", name: "icon", kind: "svg", x: x + 10, y: 100, w: 16, h: 16, svg: { paths: [path("M0 0H16V16Z", x + 10, 100)] } }),
        text("title", x + 32, 98, 100, title),
      ],
    });
  const p = page([card(0, "M0 80L40 40L160 0", "Teide"), card(200, "M0 80L80 60L160 20", "Veleta")]);
  assert.equal(rasterSlots(p.root, 2), 2);
  const [a, b] = p.root.children;
  assert.ok("markup" in a.children[0].svg! && "markup" in b.children[0].svg!);
  assert.match((a.children[0].svg as { markup: string }).markup, /^<svg [^>]*viewBox="10 10 160 80"><path d="M0 80L40 40L160 0" transform="matrix\(1 0 0 1 10 10\)"/);
  assert.ok("paths" in a.children[1].svg!);
  const assets = new Map([[`#${a.children[0].id}`, "a.png"], [`#${b.children[0].id}`, "b.png"]]);
  const t = build(input(p, assets)).text;
  assert.match(t, /^ {2}image chart 10,10 160x80 "a.png"$/m);
  assert.match(t, /^ {2}board icon 16x16 /m);
  assert.match(t, /^ {2}use Card 200,0 name=card-2 chart="b.png" title="Veleta"$/m);
});

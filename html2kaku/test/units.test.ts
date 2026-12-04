import assert from "node:assert/strict";
import { test } from "node:test";
import { colorName } from "../src/color.ts";
import { guessLayout } from "../src/components.ts";
import type { CssVar, RawNode } from "../src/ir.ts";
import { normalize, transformPath } from "../src/svgpath.ts";
import { familyWeight, resolveFamily, Tokens } from "../src/tokens.ts";

test("path data: relative commands, implicit line-tos and packed arc flags", () => {
  const segs = normalize("m10 10 5 0v5h-5z");
  assert.deepEqual(segs, [
    { c: "M", p: [10, 10] },
    { c: "L", p: [15, 10] },
    { c: "L", p: [15, 15] },
    { c: "L", p: [10, 15] },
    { c: "Z" },
  ]);
  // "a1 1 0 011 1": flags 0 and 1 written without separators
  const arc = normalize("M0 0a1 1 0 011 1");
  assert.equal(arc[1].c, "C");
  const end = arc[arc.length - 1];
  assert.ok(end.c === "C" && Math.abs(end.p[4] - 1) < 1e-9 && Math.abs(end.p[5] - 1) < 1e-9);
});

test("path data: moved through a viewBox scale and into the board", () => {
  const { d, bounds } = transformPath("M0,0 L24,24", [2, 0, 0, 2, 100, 50], 100, 50);
  assert.equal(d, "M0,0 L48,48");
  assert.deepEqual(bounds, [0, 0, 48, 48]);
});

test("fonts: system families map to real ones, weight-named faces split", () => {
  assert.equal(resolveFamily('-apple-system, "Segoe UI", sans-serif', {}), "Inter");
  assert.equal(resolveFamily('"Geist", sans-serif', {}), "Geist");
  assert.equal(resolveFamily("system-ui", { "system-ui": "Roboto" }), "Roboto");
  assert.equal(resolveFamily("SourceSansProBold", {}), "Source Sans Pro");
  assert.equal(familyWeight("SourceSansProBold", {}), 700);
  assert.equal(familyWeight("Flux-Regular", {}), 400);
  assert.equal(familyWeight("Inter", {}), null);
});

test("colour names", () => {
  assert.equal(colorName("#FFFFFF"), "white");
  assert.equal(colorName("#3B82F6"), "blue-500");
  assert.equal(colorName("#111827"), "gray-900");
  assert.equal(colorName("#0000001A"), "black-a10");
});

const v = (name: string, kind: CssVar["kind"], value: string | number, raw: string | null = null): CssVar => ({ name, kind, value, raw });

test("tokens: aliases, themes, and semantic tokens win over primitives", () => {
  const t = new Tokens({ infer: true, fontMap: {} });
  t.themed = true;
  t.addVars(
    [v("gray-900", "color", "#111827"), v("text", "color", "#111827", "var(--gray-900)"), v("radius-lg", "dimension", 16)],
    [v("gray-900", "color", "#111827"), v("text", "color", "#F3F4F6", "#f3f4f6"), v("radius-lg", "dimension", 16)],
  );
  assert.equal(t.color("#111827", "#F3F4F6"), "{text}");
  assert.equal(t.color("#111827"), "{gray-900}");
  assert.equal(t.radius(16), "{radius-lg}");
  const kaku = t.toKaku().join("\n");
  assert.match(kaku, /tokens Light\n {2}color text=\{gray-900\}/);
  assert.match(kaku, /tokens Dark\n {2}color text="#F3F4F6"/);
  assert.match(kaku, /theme Mode\/Dark sets=Base,Dark/);
});

test("tokens: an alias that loops keeps its value", () => {
  const t = new Tokens({ infer: true, fontMap: {} });
  t.addVars([v("font-sans", "font", "Geist, sans-serif", "var(--font-sans)")], null);
  assert.match(t.toKaku().join("\n"), /font-family font-sans=Geist/);
});

test("tokens: values with no variable get inferred tokens", () => {
  const t = new Tokens({ infer: true, fontMap: {} });
  assert.equal(t.color("#3B82F6"), "{color-blue-500}");
  assert.equal(t.radius(8), "{radius-8}");
  const off = new Tokens({ infer: false, fontMap: {} });
  assert.equal(off.color("#3B82F6"), "#3B82F6");
});

function node(x: number, y: number, w: number, h: number, children: RawNode[] = [], inset: [number, number, number, number] = [0, 0, 0, 0]): RawNode {
  return {
    id: "n", tag: "div", name: "div", classes: [], kind: "box", x, y, w, h, opacity: 1, fills: [], border: null, sides: [],
    radius: null, shadows: [], blur: 0, clip: false, children,
    layout: { display: "flex", direction: "row", inset, gap: [0, 0], alignItems: "center", justifyContent: "start", wrap: false },
  };
}

test("layout inference: a padded row that hugs its content", () => {
  // A button: 22px padding left and right, 12 top and bottom, an icon and a label 8 apart.
  const btn = node(0, 0, 22 + 16 + 8 + 80 + 22, 12 + 20 + 12, [node(22, 14, 16, 16), node(46, 12, 80, 20)], [12, 22, 12, 22]);
  const [g] = guessLayout(btn);
  assert.equal(g.dir, "row");
  assert.equal(g.gap, 8);
  assert.equal(g.align, "center");
  assert.ok(g.hugMain && g.hugCross);
});

test("layout inference: uneven gaps are not a layout", () => {
  const box = node(0, 0, 300, 20, [node(0, 0, 50, 20), node(60, 0, 50, 20), node(200, 0, 50, 20)]);
  assert.equal(guessLayout(box).filter((g) => g.dir === "row").length, 0);
});

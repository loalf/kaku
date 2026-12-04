// Components: subtrees that repeat on the page (cards, buttons, nav items)
// become one component and a copy per place they appear, with overrides for
// what differs (texts, images, colours).
//
// Two subtrees are copies of one component when they have the same
// structure and look (tags, classes, fills, borders, text styles, icons),
// whatever their texts and images say. Below the first box that draws
// something, solid colours may differ too (copies override them). SVGs that
// differ between copies become images first (rasterSlots).
//
// If the copies also have the same geometry, the component keeps its shapes
// at fixed positions. If sizes differ because texts differ, the boxes that
// hold those texts get layouts that hug them, and boxes that keep their
// right edge or centre go in an anchor board; only when the browser's
// geometry shows that the drawing comes out the same in every copy.

import type { RawNode, SvgPath } from "./ir.ts";

export interface LayoutPlan {
  dir: "row" | "column";
  gap: number;
  padding: [number, number, number, number];
  justify: "start" | "center" | "end";
  align: "start" | "center" | "end";
  /** Hug the content along x / y, or keep the master's size. */
  hugW: boolean;
  hugH: boolean;
  /** For each child: how it is sized in the layout. */
  kids: ("auto" | "fill" | "fixed")[];
}

export interface Component {
  name: string;
  /**
   * A key that stays the same while the page's markup does: the tags and
   * classes of the main's subtree, without its looks or sizes (and a hash of
   * its looks when other components have the same markup). Curation files
   * name components by it.
   */
  key: string;
  master: RawNode;
  instances: RawNode[];
  /** The main's own layout, if it has one. */
  layout: LayoutPlan | null;
  /** Layouts of the main and the boxes inside it, where the copies need them. */
  layouts: Map<RawNode, LayoutPlan>;
  /** Shapes inside the main that keep an edge or a centre (see Anchor). */
  anchors: Map<RawNode, Anchor>;
}

export interface ComponentOptions {
  minRepeat: number;
  /** Group copies whatever their SVG paths draw (to find the SVGs that rasterSlots makes images of). */
  svgFree?: boolean;
}

/** Names a shape can't have if it is to be an override target (spec 10.2). */
const RESERVED = new Set(["name", "hide", "repeat", "w", "h", "align-self", "justify-self", "col", "row", "span", "show"]);

/** Makes every name usable as a kaku name and an override target, and unique among its siblings. */
export function tidyNames(root: RawNode): void {
  const walk = (n: RawNode) => {
    const seen = new Map<string, number>();
    for (const c of n.children) {
      let name = c.name.replace(/[^A-Za-z0-9_-]+/g, "-").replace(/^-+|-+$/g, "") || c.tag.replace(/[^a-z0-9]/g, "") || "layer";
      if (!/^[A-Za-z_]/.test(name)) name = `${c.kind}-${name}`;
      if (RESERVED.has(name)) name = `${name}-el`;
      const k = seen.get(name) ?? 0;
      seen.set(name, k + 1);
      c.name = k ? `${name}-${k + 1}` : name;
      walk(c);
    }
  };
  walk(root);
}

function hash(s: string): string {
  let h1 = 0x811c9dc5;
  let h2 = 0x01000193;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    h1 = Math.imul(h1 ^ c, 16777619);
    h2 = Math.imul(h2 ^ c, 2246822519);
  }
  return (h1 >>> 0).toString(36) + (h2 >>> 0).toString(36);
}

const r1 = (n: number) => Math.round(n);

/** A shape's own look, without texts, image sources or geometry. */
function lookOf(n: RawNode, o: Signer): unknown[] {
  const parts: unknown[] = [n.kind, n.tag, n.classes, n.opacity, n.clip, n.blur, n.border, n.sides, n.radius?.map(r1), n.shadows];
  // Inside a component, a shape's one solid colour is an override (`Child=colour`), like a text's colour.
  const solid = n.fills.length === 1 && n.fills[0].type === "color";
  parts.push(o.colours || !solid ? n.fills.map((f) => (f.type === "image" ? "img" : f)) : "solid");
  if (n.layout) parts.push(n.layout.inset);
  if (n.text) {
    const s = n.text.style;
    parts.push([s.family, s.size, s.weight, r1(s.lineHeight), s.letterSpacing, s.align, s.italic, s.underline, s.strike, s.transform, o.colours ? s.color : null]);
  }
  if (n.image) parts.push("raster" in n.image ? "raster" : n.image.fit);
  // A rasterised SVG is an image, which copies override; SVG paths are drawn, so they must match.
  if (n.svg) parts.push("markup" in n.svg ? "raster" : o.svgFree ? "svg" : n.svg.paths.map((p) => [p.d, p.fill, p.stroke, p.strokeWidth]), r1(n.w), r1(n.h));
  return parts;
}

interface Signer {
  colours: boolean;
  svgFree: boolean;
  memo: Map<RawNode, string>;
}

/**
 * Structure and look, without texts, image sources or geometry: a component's
 * copies have the same one. The shape's own colours count, and so do those
 * inside it down to the first box that draws something; below that, solid
 * colours (an avatar's, a tag's) are overrides in the copies.
 */
function looseOf(n: RawNode, free: Signer): string {
  // Through a box that draws nothing (a link around a text), the colours inside are the component's look.
  const kids = invisible(n) ? n.children.map((c) => looseOf(c, free)) : n.children.map((c) => freeOf(c, free));
  return hash(JSON.stringify([lookOf(n, { ...free, colours: true }), kids]));
}

function freeOf(n: RawNode, free: Signer): string {
  const hit = free.memo.get(n);
  if (hit) return hit;
  const h = hash(JSON.stringify([lookOf(n, free), n.children.map((c) => freeOf(c, free))]));
  free.memo.set(n, h);
  return h;
}

/** The loose signature plus geometry: copies with the same one are identical but for texts, images and colours. */
function exactOf(n: RawNode, free: Signer, memo: Map<RawNode, string>, top = true): string {
  const hit = top ? undefined : memo.get(n);
  if (hit) return hit;
  // A text's geometry is recorded by its parent (its size, only where the text doesn't size itself).
  if (n.kind === "text") return top ? looseOf(n, free) : freeOf(n, free);
  const kids = n.children.map((c) => {
    // Texts that size themselves (auto width, or wrapping with auto height) re-measure in a copy.
    const autoWidth = c.kind === "text" && c.text!.wrapWidth === 0;
    const autoHeight = c.kind === "text";
    return [r1(c.x - n.x), r1(c.y - n.y), autoWidth ? 0 : r1(c.w), autoHeight ? 0 : r1(c.h), exactOf(c, free, memo, false)];
  });
  const h = hash(JSON.stringify([top ? looseOf(n, free) : freeOf(n, free), r1(n.w), r1(n.h), kids]));
  if (!top) memo.set(n, h);
  return h;
}

/** Structure and every look, colours and SVG paths included: what tells apart components with the same markup. */
function lookKeyOf(n: RawNode, memo: Map<RawNode, string>): string {
  const hit = memo.get(n);
  if (hit) return hit;
  const parts: unknown[] = [n.kind, n.tag, n.classes, n.opacity, n.clip, n.blur, n.border, n.sides, n.radius?.map(r1), n.shadows];
  parts.push(n.fills.map((f) => (f.type === "image" ? "img" : f)));
  if (n.layout) parts.push(n.layout.inset);
  if (n.text) {
    const s = n.text.style;
    parts.push([s.family, s.size, s.weight, r1(s.lineHeight), s.letterSpacing, s.align, s.italic, s.underline, s.strike, s.transform, s.color]);
  }
  if (n.image) parts.push("raster" in n.image ? "raster" : n.image.fit);
  if (n.svg) parts.push("paths" in n.svg ? n.svg.paths.map((p) => [p.d, p.fill, p.stroke, p.strokeWidth]) : n.svg.markup, r1(n.w), r1(n.h));
  parts.push(n.children.map((c) => lookKeyOf(c, memo)));
  const h = hash(JSON.stringify(parts));
  memo.set(n, h);
  return h;
}

/** Tags, classes and kinds of a subtree: what a component is, whatever it looks like today. */
export function structureOf(n: RawNode): string {
  const walk = (m: RawNode): unknown => [m.kind, m.tag, m.classes, m.children.map(walk)];
  return hash(JSON.stringify(walk(n)));
}

function size(n: RawNode): number {
  return 1 + n.children.reduce((s, c) => s + size(c), 0);
}

const near = (a: number, b: number, tol = 1.5) => Math.abs(a - b) <= tol;

interface Guess {
  dir: "row" | "column";
  gap: number;
  padding: [number, number, number, number];
  justify: "start" | "center" | "end";
  align: "start" | "center" | "end";
  hugMain: boolean;
  hugCross: boolean;
  /** The space the content leaves along the line, and across it. */
  free: number;
  crossFree: number;
}

/** The row or column layout that places a box's children where the browser put them, if there is one. */
export function guessLayout(n: RawNode): Guess[] {
  const kids = n.children;
  const inset = n.layout?.inset ?? [0, 0, 0, 0];
  if (!kids.length) return [];
  const [it, ir, ib, il] = inset;
  const box = { x: n.x + il, y: n.y + it, w: n.w - il - ir, h: n.h - it - ib };
  const out: Guess[] = [];
  const dirs: ("row" | "column")[] = n.layout?.direction === "column" ? ["column", "row"] : ["row", "column"];
  for (const dir of dirs) {
    const pos = (k: RawNode) => (dir === "row" ? k.x : k.y);
    const len = (k: RawNode) => (dir === "row" ? k.w : k.h);
    const cpos = (k: RawNode) => (dir === "row" ? k.y : k.x);
    const clen = (k: RawNode) => (dir === "row" ? k.h : k.w);
    const start = dir === "row" ? box.x : box.y;
    const main = dir === "row" ? box.w : box.h;
    const cstart = dir === "row" ? box.y : box.x;
    const cross = dir === "row" ? box.h : box.w;
    const gaps: number[] = [];
    let ok = true;
    for (let i = 1; i < kids.length; i++) {
      const g = pos(kids[i]) - (pos(kids[i - 1]) + len(kids[i - 1]));
      if (g < -0.5) ok = false;
      gaps.push(g);
    }
    if (!ok) continue;
    if (gaps.length && Math.max(...gaps) - Math.min(...gaps) > 1.5) continue;
    const gap = gaps.length ? [...gaps].sort((a, b) => a - b)[gaps.length >> 1] : 0;
    const content = kids.reduce((s, k) => s + len(k), 0) + gap * gaps.length;
    const free = main - content;
    const lead = pos(kids[0]) - start;
    const justify = near(lead, 0) ? "start" : near(lead, free / 2) ? "center" : near(lead, free) ? "end" : null;
    if (!justify) continue;
    const fits = (a: "start" | "center" | "end") =>
      kids.every((k) => {
        const off = cpos(k) - cstart;
        return a === "start" ? near(off, 0) : a === "center" ? near(off, (cross - clen(k)) / 2) : near(off, cross - clen(k));
      });
    const align = (["start", "center", "end"] as const).find(fits);
    if (!align) continue;
    const biggest = Math.max(...kids.map(clen));
    out.push({
      dir,
      gap: Math.max(0, Math.round(gap)),
      padding: inset.map((v) => Math.round(v)) as [number, number, number, number],
      justify,
      align,
      hugMain: near(free, 0),
      hugCross: near(cross, biggest),
      free,
      crossFree: cross - biggest,
    });
  }
  return out;
}

type Align = "start" | "center" | "end";

/**
 * A shape that keeps its right edge or its centre while its size changes with
 * its text (a label against the right edge), in a board with no layout: it
 * goes in a transparent board with a row layout that places it the same way.
 */
export interface Anchor {
  x: Align;
  y: Align;
  /** The board around it, in page coordinates. */
  box: { x: number; y: number; w: number; h: number };
}

interface Fit {
  hugW: boolean;
  hugH: boolean;
  /** Each copy's size as drawn, which an invisible box that hugs its content can make smaller than the browser's. */
  eff: [number, number][];
  layouts: [RawNode, LayoutPlan][];
  anchors: [RawNode, Anchor][];
}

interface Sig {
  free: Signer;
  exact: Map<RawNode, string>;
}

/**
 * How copies of one shape can be drawn from a single main, if they can: the
 * same everywhere, or with layouts (on it or inside it) that size what holds
 * a text to the text, so that each copy comes out where the browser put it.
 */
function fit(nodes: RawNode[], sig: Sig): Fit | null {
  const n0 = nodes[0];
  const actual = nodes.map((n): [number, number] => [n.w, n.h]);
  if (new Set(nodes.map((n) => exactOf(n, sig.free, sig.exact, false))).size === 1) return { hugW: false, hugH: false, eff: actual, layouts: [], anchors: [] };
  if (n0.kind !== "box" || !n0.children.length) return null;
  const sameW = nodes.every((n) => near(n.w, n0.w, 0.5));
  const sameH = nodes.every((n) => near(n.h, n0.h, 0.5));
  const flex = !!n0.layout && /flex|grid/.test(n0.layout.display);
  const tries = flex ? [layoutFit, absoluteFit] : [absoluteFit, layoutFit];
  for (const t of tries) {
    const r = t(nodes, sameW, sameH, sig);
    if (r) return r;
  }
  return null;
}

/** Children at fixed places in a box of one size; those that grow with a text keep the corner, edge or centre they share. */
function absoluteFit(nodes: RawNode[], sameW: boolean, sameH: boolean, sig: Sig): Fit | null {
  if (!sameW || !sameH) return null;
  const n0 = nodes[0];
  const out: Fit = { hugW: false, hugH: false, eff: nodes.map((n) => [n.w, n.h]), layouts: [], anchors: [] };
  for (let k = 0; k < n0.children.length; k++) {
    const cs = nodes.map((n) => n.children[k]);
    const c0 = cs[0];
    let hugW: boolean;
    let hugH: boolean;
    let sizes = cs.map((c): [number, number] => [c.w, c.h]);
    if (c0.kind === "text") {
      const wraps = cs.some((t) => t.text!.wrapWidth > 0);
      if (wraps && !cs.every((t) => near(t.text!.wrapWidth, c0.text!.wrapWidth, 0.5))) return null;
      hugW = !wraps && !cs.every((t) => near(t.w, c0.w, 0.5));
      hugH = !cs.every((t) => near(t.h, c0.h, 0.5));
    } else {
      const r = fit(cs, sig);
      if (!r) return null;
      out.layouts.push(...r.layouts);
      out.anchors.push(...r.anchors);
      ({ hugW, hugH } = r);
      sizes = r.eff;
    }
    const ax = edge(cs, sizes, nodes, "x", hugW);
    const ay = edge(cs, sizes, nodes, "y", hugH);
    if (!ax || !ay) return null;
    if (ax !== "start" || ay !== "start") out.anchors.push([c0, { x: ax, y: ay, box: anchorBox(c0, n0, ax, ay) }]);
  }
  return out;
}

/** The edge (or centre) of the parent that copies of a child keep the same distance from. */
function edge(cs: RawNode[], sizes: [number, number][], parents: RawNode[], axis: "x" | "y", grows: boolean): Align | null {
  const a = axis === "x" ? 0 : 1;
  const pos = (n: RawNode) => (axis === "x" ? n.x : n.y);
  const same = (f: (i: number) => number) => cs.every((_, i) => near(f(i), f(0), 1));
  if (same((i) => pos(cs[i]) - pos(parents[i]))) return "start";
  if (!grows) return null;
  // A box drawn smaller than the browser's (see Fit.eff) keeps its start: only its actual edges can say where it ends.
  if (cs.some((c, i) => !near(sizes[i][a], a ? c.h : c.w, 0.5))) return null;
  if (same((i) => pos(cs[i]) + sizes[i][a] - pos(parents[i]))) return "end";
  if (same((i) => pos(cs[i]) + sizes[i][a] / 2 - pos(parents[i]))) return "center";
  return null;
}

/** Whether a box draws nothing itself, so that its size can't be seen. */
function invisible(n: RawNode): boolean {
  return !n.fills.length && !n.border && !n.sides.length && !n.shadows.length && !n.blur && !n.clip;
}

function anchorBox(c: RawNode, p: RawNode, ax: Align, ay: Align): Anchor["box"] {
  const span = (cp: number, cl: number, pp: number, pl: number, a: Align): [number, number] => {
    if (a === "start") return [cp, cl];
    if (a === "end") return [pp, cp + cl - pp];
    const mid = cp + cl / 2;
    const half = Math.max(cl / 2, Math.min(mid - pp, pp + pl - mid));
    return [mid - half, half * 2];
  };
  const [x, w] = span(c.x, c.w, p.x, p.w, ax);
  const [y, h] = span(c.y, c.h, p.y, p.h, ay);
  return { x, y, w, h };
}

/** A row or column layout that places every copy's children where the browser put them, hugging where sizes differ. */
function layoutFit(nodes: RawNode[], sameW: boolean, sameH: boolean, sig: Sig): Fit | null {
  const first = nodes[0];
  // The boxes inside first: the same in every copy, or sized to their content by their own layouts.
  const fits = first.children.map((c, k) => (c.kind === "text" ? null : fit(nodes.map((n) => n.children[k]), sig)));
  if (fits.some((f, k) => !f && first.children[k].kind !== "text")) return null;
  // The copies as drawn: with those boxes at the size they will have.
  const drawn = nodes.map((n, i) => ({ ...n, children: n.children.map((c, k) => (fits[k] ? { ...c, w: fits[k]!.eff[i][0], h: fits[k]!.eff[i][1] } : c)) }));
  const guesses = drawn.map(guessLayout);
  const quiet = invisible(first);
  for (const g of guesses[0]) {
    const found = guesses.map((gs) => gs.find((o) => o.dir === g.dir && near(o.gap, g.gap, 1) && o.align === g.align));
    if (found.some((o) => !o)) continue;
    const all = found as Guess[];
    const hugW = !sameW;
    const hugH = !sameH;
    // A box that draws nothing can hug its content where the content starts at its start: what is left over can't be seen.
    const hugsMain = (o: Guess) => o.hugMain || (quiet && o.justify === "start");
    const hugsCross = (o: Guess) => o.hugCross || (quiet && o.align === "start");
    const hugsW = (o: Guess) => (o.dir === "row" ? hugsMain(o) : hugsCross(o));
    const hugsH = (o: Guess) => (o.dir === "row" ? hugsCross(o) : hugsMain(o));
    if (hugW && !all.every(hugsW)) continue;
    if (hugH && !all.every(hugsH)) continue;
    // Along a fixed main axis, the content must sit the same way in every copy.
    const mainHug = g.dir === "row" ? hugW : hugH;
    if (!mainHug && !all.every((o) => o.justify === g.justify || o.hugMain)) continue;
    const kids: LayoutPlan["kids"] = [];
    let ok = true;
    first.children.forEach((c, k) => {
      if (!ok || c.kind !== "text") return void kids.push("fixed");
      const copies = nodes.map((i) => i.children[k]);
      const wraps = copies.some((t) => t.text!.wrapWidth > 0);
      if (!wraps) kids.push("auto");
      // Filling needs a width to fill: a box that hugs its width gives none.
      else if (g.dir === "column" && !hugW && copies.every((t, j) => near(t.w, nodes[j].w - g.padding[1] - g.padding[3], 2))) kids.push("fill");
      else if (copies.every((t) => near(t.text!.wrapWidth, c.text!.wrapWidth, 0.5))) kids.push("fixed");
      else ok = false;
    });
    if (!ok) continue;
    const eff = nodes.map((n, i): [number, number] => {
      const o = all[i];
      const [main, cross] = g.dir === "row" ? [n.w, n.h] : [n.h, n.w];
      const m = (g.dir === "row" ? hugW : hugH) ? main - o.free : main;
      const x = (g.dir === "row" ? hugH : hugW) ? cross - o.crossFree : cross;
      return g.dir === "row" ? [m, x] : [x, m];
    });
    const out: Fit = { hugW, hugH, eff, layouts: [], anchors: [] };
    for (const f of fits) if (f) out.layouts.push(...f.layouts), out.anchors.push(...f.anchors);
    out.layouts.push([first, { dir: g.dir, gap: g.gap, padding: g.padding, justify: mainHug ? "start" : g.justify, align: g.align, hugW, hugH, kids }]);
    return out;
  }
  return null;
}

function pascal(s: string): string {
  return s
    .split(/[-_\s]+/)
    .filter(Boolean)
    .map((w) => w[0].toUpperCase() + w.slice(1))
    .join("");
}

const TAG_NAMES: Record<string, string> = {
  a: "Link", button: "Button", li: "ListItem", article: "Card", nav: "Nav", header: "Header", footer: "Footer",
  section: "Section", input: "Input", select: "Select", textarea: "TextArea", label: "Label", form: "Form", tr: "Row", td: "Cell",
};

/** Finds the components of a page. Returns them, and each copy's (and master's) component. */
export function findComponents(root: RawNode, opts: ComponentOptions): { list: Component[]; of: Map<RawNode, Component> } {
  const free: Signer = { colours: false, svgFree: !!opts.svgFree, memo: new Map() };
  const exact = new Map<RawNode, string>();
  const keys = new Map<RawNode, string>();
  const pageArea = root.w * root.h;
  const groups = new Map<string, RawNode[]>();
  const walk = (n: RawNode, depth: number) => {
    for (const c of n.children) walk(c, depth + 1);
    if (n === root || n.kind !== "box" || !n.children.length) return;
    if (n.w * n.h > pageArea * 0.5) return;
    const key = looseOf(n, free);
    let g = groups.get(key);
    if (!g) groups.set(key, (g = []));
    g.push(n);
  };
  walk(root, 0);

  const of = new Map<RawNode, Component>();
  const list: Component[] = [];
  const names = new Set<string>();
  const sorted = [...groups.values()].filter((g) => g.length >= opts.minRepeat).sort((a, b) => size(a[0]) - size(b[0]));
  for (const group of sorted) {
    // Drop copies nested in other copies of the same group.
    const set = new Set(group);
    const members = group.filter((n) => {
      const within = (m: RawNode, target: RawNode): boolean => m.children.some((c) => c === target || within(c, target));
      return !group.some((o) => o !== n && set.has(o) && within(o, n));
    });
    if (members.length < opts.minRepeat) continue;
    members.sort((a, b) => a.y - b.y || a.x - b.x);
    let instances = members;
    let layouts = new Map<RawNode, LayoutPlan>();
    let anchors = new Map<RawNode, Anchor>();
    const ex = new Set(members.map((m) => exactOf(m, free, exact)));
    if (ex.size > 1) {
      const r = fit(members, { free, exact });
      if (r) {
        layouts = new Map(r.layouts);
        anchors = new Map(r.anchors);
      } else {
        // The biggest set of identical copies, if any.
        const byExact = new Map<string, RawNode[]>();
        for (const m of members) {
          const k = exactOf(m, free, exact);
          byExact.set(k, [...(byExact.get(k) ?? []), m]);
        }
        const best = [...byExact.values()].sort((a, b) => b.length - a.length)[0];
        if (best.length < opts.minRepeat) continue;
        instances = best;
      }
    }
    const m = instances[0];
    let base = m.classes.length ? pascal(m.classes[0]) : TAG_NAMES[m.tag] ?? pascal(m.tag);
    if (!/^[A-Za-z]/.test(base)) base = `C${base}`;
    // A BEM-style modifier names the kind: "btn btn-primary" (or btn--primary) is Btn/Primary.
    const mod = m.classes.slice(1).find((c) => c.startsWith(`${m.classes[0]}-`));
    let name = mod ? `${base}/${pascal(mod.slice(m.classes[0].length).replace(/^-+/, ""))}` : base;
    if (names.has(name) && m.classes[1]) name = `${base}/${pascal(m.classes[1])}`;
    for (let i = 2; names.has(name); i++) name = `${base}/${i}`;
    names.add(name);
    const comp: Component = { name, key: structureOf(m), master: m, instances, layout: layouts.get(m) ?? null, layouts, anchors };
    list.push(comp);
    for (const i of instances) of.set(i, comp);
  }
  // Components with the same markup (links in the header and in the footer)
  // are told apart by their look, not by their order, which a new one on the
  // page would change.
  const byStructure = new Map<string, Component[]>();
  for (const c of list) byStructure.set(c.key, [...(byStructure.get(c.key) ?? []), c]);
  for (const [k, cs] of byStructure) {
    if (cs.length < 2) continue;
    const taken = new Set<string>();
    for (const c of cs) {
      const base = `${k}-${lookKeyOf(c.master, keys).slice(0, 5)}`;
      c.key = base;
      for (let i = 2; taken.has(c.key); i++) c.key = `${base}-${i}`;
      taken.add(c.key);
    }
  }
  return { list, of };
}

/**
 * SVGs that differ between a component's copies (a chart or a flag in each
 * card) can't be overrides as paths, so they become images: their markup is
 * written here, to be rasterised with the other images, and each copy
 * overrides the image. Only in components with a text, so that a row of icon
 * links stays vector. Returns how many SVGs it changed.
 */
export function rasterSlots(root: RawNode, minRepeat: number): number {
  const { list } = findComponents(root, { minRepeat, svgFree: true });
  const hasText = (n: RawNode): boolean => n.kind === "text" || n.children.some(hasText);
  // Paths relative to their SVG's box, so that the same drawing in another place compares equal.
  const drawing = (n: RawNode) =>
    JSON.stringify(
      "paths" in n.svg! ? n.svg.paths.map((p) => [p.d, p.fill, p.stroke, p.strokeWidth, p.cap, p.opacity, p.m.slice(0, 4), r1(p.m[4] - n.x), r1(p.m[5] - n.y)]) : n.svg!.markup,
    );
  let count = 0;
  const walk = (nodes: RawNode[]) => {
    const [m] = nodes;
    if (m.svg) {
      const first = drawing(m);
      if (nodes.some((o) => drawing(o) !== first))
        for (const o of nodes) {
          if (!o.svg || !("paths" in o.svg)) continue;
          o.svg = { markup: pathsMarkup(o) };
          count++;
        }
      return;
    }
    m.children.forEach((_, i) => walk(nodes.map((o) => o.children[i])));
  };
  for (const c of list) if (hasText(c.master)) walk(c.instances);
  return count;
}

const attr = (s: string) => s.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;");

/** An SVG of a node's paths, in page coordinates. */
function pathsMarkup(n: RawNode): string {
  const s = n.svg as { paths: SvgPath[] };
  const paths = s.paths.map(
    (p) =>
      `<path d="${attr(p.d)}" transform="matrix(${p.m.join(" ")})" fill="${attr(p.fill ?? "none")}" stroke="${attr(p.stroke ?? "none")}"` +
      ` stroke-width="${p.strokeWidth}" stroke-linecap="${p.cap}" opacity="${p.opacity}"/>`,
  );
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${n.w}" height="${n.h}" viewBox="${n.x} ${n.y} ${n.w} ${n.h}">${paths.join("")}</svg>`;
}

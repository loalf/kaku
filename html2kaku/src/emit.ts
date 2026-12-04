// Writes the captured page as a .kaku drawing: the tokens, a "Site" page with
// the page as one board (component copies where the page repeats itself),
// and a "Components" page with the components' mains.

import type { Component, LayoutPlan } from "./components.ts";
import type { PageData, Paint, RawNode } from "./ir.ts";
import { matrixScale, transformPath } from "./svgpath.ts";
import { familyWeight, quote, resolveFamily, type Tokens } from "./tokens.ts";
import { mergeVariants, type Line } from "./variants.ts";

/** Components that are versions of one: written as one component with a `variant` line each. */
export interface VariantSet {
  name: string;
  property: string;
  /** The first member is the default variant. */
  members: { comp: Component; value: string }[];
}

export interface EmitResult {
  text: string;
  /** Each component's main as written (for a set, each member's), for finding variant sets. */
  mains: Map<Component, Line[]>;
  /** Variant sets that couldn't be merged, and why; their members stay separate components. */
  failed: { set: VariantSet; reason: string }[];
}

export interface EmitInput {
  light: PageData;
  dark: PageData | null;
  tokens: Tokens;
  components: { list: Component[]; of: Map<RawNode, Component> };
  /** Image URL, or `#id` of a rasterised node, to the file written for it (relative to the .kaku file). */
  assets: Map<string, string>;
  viewport: { width: number; height: number };
  variants?: VariantSet[];
  /** Names for the page and the board the site is drawn on. */
  pageName?: string;
  boardName?: string;
}

const num = (n: number) => {
  const r = Math.round(n * 100) / 100;
  return Object.is(r, -0) ? "0" : String(r);
};
const px = (n: number) => String(Math.round(n));
const len = (n: number) => String(Math.max(1, Math.round(n)));

export function str(s: string): string {
  return `"${s.replace(/\\/g, "\\\\").replace(/"/g, '\\"').replace(/\n/g, "\\n").replace(/\t/g, " ")}"`;
}

/** A layer name, quoted if it has to be. */
function nm(s: string): string {
  return /^[A-Za-z_][A-Za-z0-9_/-]*$/.test(s) ? s : str(s);
}

/** How a shape is placed: at X,Y relative to its board, or by its parent's layout. */
type Place = { abs: true; ox: number; oy: number } | { abs: false; sizing: LayoutPlan["kids"][number] };

export function emit(input: EmitInput): EmitResult {
  const { light, dark, tokens, components, assets } = input;
  const darkById = new Map<string, RawNode>();
  if (dark) {
    const index = (n: RawNode) => {
      darkById.set(n.id, n);
      n.children.forEach(index);
    };
    index(dark.root);
  }
  const darkOf = (n: RawNode) => darkById.get(n.id);
  const col = (l: string, d: string | null | undefined) => tokens.color(l, d ?? l);

  // ----------------------------------------------------------------- looks

  function paint(p: Paint, d: Paint | undefined): string | null {
    if (p.type === "color") return col(p.color, d?.type === "color" ? d.color : undefined);
    if (p.type === "image") return null;
    const ds = d && d.type === p.type ? d.stops : [];
    const stops = p.stops.map((s, i) => col(s, ds[i]));
    if (p.type === "linear") return `linear(${stops.join(",")}${p.angle !== 180 ? `,${num(p.angle)}` : ""})`;
    return `radial(${stops.join(",")})`;
  }

  function fillsOf(n: RawNode): string[] {
    const d = darkOf(n);
    const same = d && d.fills.length === n.fills.length;
    return n.fills.map((f, i) => paint(f, same ? d.fills[i] : undefined)).filter((f): f is string => !!f);
  }

  function looks(n: RawNode): string[] {
    const d = darkOf(n);
    const out: string[] = [];
    if (n.radius) {
      const rs = n.radius.map((r) => tokens.radius(r));
      out.push(`r=${rs.every((r) => r === rs[0]) ? rs[0] : rs.join(",")}`);
    }
    if (n.border) {
      out.push(`stroke=${col(n.border.color, d?.border?.color)}/${num(n.border.width)}/inner`);
      if (n.border.dash !== "solid") out.push(`dash=${n.border.dash}`);
    }
    n.shadows.forEach((s, i) => {
      const dc = d?.shadows[i]?.color;
      if (!s.x && !s.y && !s.blur) {
        // `0 0 0 Npx` is a ring (Tailwind's ring-*, focus outlines): a stroke. `0 0 0 0` draws nothing.
        if (s.spread > 0) out.push(`stroke=${col(s.color, dc)}/${num(s.spread)}/${s.inset ? "inner" : "outer"}`);
        return;
      }
      const c = tokens.color(s.color, dc ?? s.color, false);
      out.push(`${s.inset ? "inner-shadow" : "shadow"}=${num(s.x)},${num(s.y)},${num(s.blur)},${num(s.spread)},${c}`);
    });
    if (n.opacity < 0.995) out.push(`opacity=${num(n.opacity)}`);
    if (n.blur) out.push(`blur=${num(n.blur)}`);
    return out;
  }

  function imageFile(n: RawNode): string | null {
    if (!n.image) return null;
    return ("src" in n.image ? assets.get(n.image.src) : assets.get(`#${n.id}`)) ?? null;
  }

  function bgImage(n: RawNode): string | null {
    const f = n.fills.find((p): p is Extract<Paint, { type: "image" }> => p.type === "image");
    return f ? assets.get(f.src) ?? null : null;
  }

  // ---------------------------------------------------------------- shapes

  let sink: Line[] = [];
  const collect = (f: () => void): Line[] => {
    const saved = sink;
    sink = [];
    try {
      f();
      return sink;
    } finally {
      sink = saved;
    }
  };

  function at(n: RawNode, place: Place): string {
    return place.abs ? `${px(n.x - place.ox)},${px(n.y - place.oy)}` : "";
  }

  function line(indent: string, parts: (string | null | undefined | false)[]): void {
    sink.push({ indent, parts: parts.filter((p): p is string => !!p) });
  }

  function outside(c: RawNode, box: RawNode): boolean {
    return c.x >= box.x + box.w || c.y >= box.y + box.h || c.x + c.w <= box.x || c.y + c.h <= box.y;
  }

  /** The component whose main is being written: its layouts and anchors apply to the shapes inside. */
  let current: Component | null = null;
  const anchorName = (n: RawNode) => `${n.name}-anchor`;

  function children(n: RawNode, indent: string, plan: LayoutPlan | null): void {
    n.children.forEach((c, i) => {
      if (n.clip && outside(c, n)) return;
      const anchor = plan ? undefined : current?.anchors.get(c);
      if (anchor) {
        // A transparent board as big as the room the shape has, placing it at the edge (or centre) it keeps.
        const b = anchor.box;
        line(indent, [
          "board",
          nm(anchorName(c)),
          `${len(b.w)}x${len(b.h)}`,
          `${px(b.x - n.x)},${px(b.y - n.y)}`,
          "none",
          "clip=no",
          "layout=row",
          anchor.y !== "start" ? `align-items=${anchor.y}` : null,
          anchor.x !== "start" ? `justify-content=${anchor.x}` : null,
        ]);
        shape(c, indent + "  ", { abs: false, sizing: c.kind === "text" && c.text!.wrapWidth > 0 ? "fixed" : c.kind === "text" ? "auto" : "fixed" });
        return;
      }
      const place: Place = plan ? { abs: false, sizing: plan.kids[i] } : { abs: true, ox: n.x, oy: n.y };
      shape(c, indent, place);
    });
  }

  function shape(n: RawNode, indent: string, place: Place): void {
    const comp = components.of.get(n);
    if (comp) return copy(n, comp, indent, place);
    switch (n.kind) {
      case "text":
        return text(n, indent, place);
      case "image":
        return image(n, indent, place);
      case "svg":
        return svg(n, indent, place);
      default:
        return box(n, indent, place, current?.layouts.get(n) ?? null);
    }
  }

  function text(n: RawNode, indent: string, place: Place): void {
    const t = n.text!;
    const s = t.style;
    const d = darkOf(n)?.text?.style.color;
    const fixed = place.abs || place.sizing === "fixed";
    const wrapped = fixed ? t.wrapWidth > 0 : place.sizing === "fill";
    const width = fixed ? (t.wrapWidth > 0 ? `w=${Math.ceil(t.wrapWidth)}` : null) : place.sizing === "fill" ? "w=fill" : null;
    const typo = tokens.typography(s, n.tag, t.content);
    const weight = s.weight === 400 ? familyWeight(s.family, tokens.opts.fontMap) ?? 400 : s.weight;
    const font = typo
      ? [`typo=${typo}`]
      : [
          `size=${num(s.size)}`,
          `font=${quote(resolveFamily(s.family, tokens.opts.fontMap))}`,
          weight !== 400 ? `weight=${weight}` : null,
          `lh=${num(s.lineHeight / s.size)}`,
          s.letterSpacing ? `ls=${num(s.letterSpacing)}` : null,
        ];
    line(indent, [
      "text",
      nm(n.name),
      at(n, place),
      width,
      str(t.content),
      s.color ? col(s.color, d) : null,
      ...font,
      wrapped && s.align !== "left" ? `align=${s.align}` : null,
      s.italic && "italic",
      s.underline && "underline",
      s.strike && "strike",
      s.transform !== "none" && s.transform,
      n.opacity < 0.995 ? `opacity=${num(n.opacity)}` : null,
    ]);
  }

  function image(n: RawNode, indent: string, place: Place): void {
    const file = imageFile(n);
    if (!file) return box({ ...n, kind: "box", fills: n.fills.length ? n.fills : [{ type: "color", color: "#e5e7eb" }] }, indent, place, null);
    const fit = n.image && "fit" in n.image && n.image.fit === "stretch" ? "fit=stretch" : null;
    line(indent, ["image", nm(n.name), at(n, place), `${len(n.w)}x${len(n.h)}`, str(file), fit, ...looks(n)]);
  }

  function svg(n: RawNode, indent: string, place: Place): void {
    const s = n.svg!;
    if (!("paths" in s)) return image({ ...n, image: { raster: true } }, indent, place);
    const d = darkOf(n)?.svg;
    const dp = d && "paths" in d ? d.paths : [];
    line(indent, ["board", nm(n.name), `${len(n.w)}x${len(n.h)}`, at(n, place), "none", n.opacity < 0.995 ? `opacity=${num(n.opacity)}` : null]);
    const seen = new Map<string, number>();
    s.paths.forEach((p, i) => {
      const k = seen.get("path") ?? 0;
      seen.set("path", k + 1);
      const { d: pd } = transformPath(p.d, p.m, n.x, n.y);
      if (!pd) return;
      const width = p.strokeWidth * matrixScale(p.m);
      line(indent + "  ", [
        "path",
        k ? `path-${k + 1}` : "path",
        str(pd),
        p.fill ? col(p.fill, dp[i]?.fill) : null,
        p.stroke && width > 0 ? `stroke=${col(p.stroke, dp[i]?.stroke)}/${num(width)}/center` : null,
        p.stroke && p.cap !== "butt" ? `cap=${p.cap}` : null,
        p.opacity < 0.995 ? `opacity=${num(p.opacity)}` : null,
      ]);
    });
  }

  function box(n: RawNode, indent: string, place: Place, plan: LayoutPlan | null, keyword = "board"): void {
    const fills = fillsOf(n);
    const bg = bgImage(n);
    const container = keyword === "component" || n.children.length > 0 || !!bg || n.sides.length > 0;
    const size = plan ? [`w=${plan.hugW ? "hug" : len(n.w)}`, `h=${plan.hugH ? "hug" : len(n.h)}`] : [`${len(n.w)}x${len(n.h)}`];
    if (!container) {
      const fill = fills.length ? fills : n.border ? [] : ["none"];
      line(indent, ["rect", nm(n.name), at(n, place), ...size, ...fill, ...looks(n)]);
      return;
    }
    const layout = plan
      ? [
          `layout=${plan.dir}`,
          plan.gap ? `gap=${tokens.spacing(plan.gap)}` : null,
          plan.padding.some((p) => p) ? `padding=${plan.padding.map((p) => tokens.spacing(p)).join(",")}` : null,
          plan.align !== "start" ? `align-items=${plan.align}` : null,
          plan.justify !== "start" ? `justify-content=${plan.justify}` : null,
        ]
      : [];
    line(indent, [
      keyword,
      nm(keyword === "component" ? componentNameOf(n) : n.name),
      ...size,
      at(n, place),
      ...(fills.length ? fills : ["none"]),
      ...looks(n),
      n.clip ? null : "clip=no",
      ...layout,
    ]);
    const inner = indent + "  ";
    const abs = plan ? "absolute" : null;
    if (bg) line(inner, ["image", "bg-image", "0,0", `${len(n.w)}x${len(n.h)}`, str(bg), abs]);
    children(n, inner, plan);
    const d = darkOf(n);
    n.sides.forEach((s, i) => {
      const c = col(s.color, d?.sides[i]?.color);
      const w = num(s.width);
      const [x, y, sw, sh] =
        s.side === "top" ? [0, 0, len(n.w), w] : s.side === "bottom" ? [0, num(n.h - s.width), len(n.w), w] : s.side === "left" ? [0, 0, w, len(n.h)] : [num(n.w - s.width), 0, w, len(n.h)];
      line(inner, ["rect", `border-${s.side}`, `${x},${y}`, `${sw}x${sh}`, c, abs]);
    });
  }

  const masterNames = new Map<RawNode, string>();
  const componentNameOf = (n: RawNode) => masterNames.get(n) ?? n.name;

  // -------------------------------------------------------------- copies

  function overrides(comp: Component, master: RawNode, copy: RawNode, prefix: string): string[] {
    const outv: string[] = [];
    const join = (name: string) => (prefix ? `${prefix}/${name}` : name);
    const path = (name: string, m?: RawNode) => join(m && comp.anchors.has(m) ? `${anchorName(m)}/${name}` : name);
    const a = bgImage(master);
    const b = bgImage(copy);
    if (b && a !== b) outv.push(`${join("bg-image")}=${str(b)}`);
    // A solid colour (a fill, or a text's colour) as the copy has it, if it differs from the main's.
    const solid = (n: RawNode) => (n.fills.length === 1 && n.fills[0].type === "color" ? n.fills[0].color : null);
    const recolor = (a: string | null | undefined, b: string | null | undefined, db: string | null | undefined) =>
      b && a !== b ? col(b, db) : null;
    master.children.forEach((m, i) => {
      const c = copy.children[i];
      if (!c) return;
      if (m.kind === "text") {
        if (c.text!.content !== m.text!.content) outv.push(`${path(m.name, m)}=${str(c.text!.content)}`);
        const color = recolor(m.text!.style.color, c.text!.style.color, darkOf(c)?.text?.style.color);
        if (color) outv.push(`${path(m.name, m)}.color=${color}`);
      } else if (m.kind === "image" || (m.svg && "markup" in m.svg)) {
        const fa = imageFile({ ...m, image: m.image ?? { raster: true } });
        const fb = imageFile({ ...c, image: c.image ?? { raster: true } });
        if (fb && fa !== fb) outv.push(`${path(m.name, m)}=${str(fb)}`);
      } else {
        const d = darkOf(c);
        const fill = recolor(solid(m), solid(c), d ? solid(d) : null);
        if (fill) outv.push(`${path(m.name, m)}=${fill}`);
        outv.push(...overrides(comp, m, c, path(m.name, m)));
      }
    });
    return outv;
  }

  const setOf = new Map<Component, { set: VariantSet; value: string }>();
  for (const set of input.variants ?? []) for (const m of set.members) setOf.set(m.comp, { set, value: m.value });
  const props = new Set((input.variants ?? []).map((s) => s.property));

  function copy(n: RawNode, comp: Component, indent: string, place: Place): void {
    const v = setOf.get(comp);
    const name = v ? v.set.name : comp.name;
    const last = name.split("/").pop()!;
    line(indent, [
      "use",
      nm(name),
      at(n, place),
      v ? `${v.set.property}=${v.value}` : null,
      n.name !== last ? `name=${nm(n.name)}` : null,
      ...overrides(comp, comp.master, n, ""),
    ]);
  }

  // ----------------------------------------------------------------- pages

  const root = light.root;
  line("", ["page", nm(input.pageName ?? "Site")]);
  const rootFills = fillsOf(root);
  line("", ["board", nm(input.boardName ?? root.name), `${len(root.w)}x${len(root.h)}`, "0,0", ...(rootFills.length ? rootFills : ["white"])]);
  children(root, "  ", null);

  const mains = new Map<Component, Line[]>();
  const failed: EmitResult["failed"] = [];
  if (components.list.length) {
    line("", []);
    line("", ["page", "Components"]);
    let y = 0;
    for (const c of components.list) masterNames.set(c.master, c.name);
    // The main is drawn from the first copy, without the copy itself being a copy.
    const main = (c: Component, at: number) => {
      const m = c.master;
      components.of.delete(m);
      current = c;
      const lines = collect(() => box(m, "", { abs: true, ox: m.x, oy: m.y - at }, c.layout, "component"));
      current = null;
      components.of.set(m, c);
      mains.set(c, lines);
      return lines;
    };
    const order = new Map(components.list.map((c, i) => [c, i]));
    for (const c of components.list) {
      const v = setOf.get(c);
      if (!v) {
        sink.push(...main(c, y));
        y += Math.ceil(c.master.h) + 60;
        continue;
      }
      // A set is written where its last member would be, once all of them are known.
      const last = v.set.members.reduce((a, b) => (order.get(b.comp)! > order.get(a.comp)! ? b : a));
      if (last.comp !== c) continue;
      const members = v.set.members.map((m) => ({ value: m.value, lines: main(m.comp, y) }));
      const merged = mergeVariants(v.set.name, v.set.property, members, props);
      if (typeof merged !== "string") {
        sink.push(...merged);
        y += Math.max(...v.set.members.map((m) => Math.ceil(m.comp.master.h))) + 100;
        continue;
      }
      failed.push({ set: v.set, reason: merged });
      for (const m of v.set.members) {
        masterNames.set(m.comp.master, m.comp.name);
        sink.push(...main(m.comp, y));
        y += Math.ceil(m.comp.master.h) + 60;
      }
    }
  }

  // Typography tokens get their names once every text has asked for one.
  const renames = tokens.nameTypography();
  const rename = (t: string) => t.replace(/\{(typo-[^}]+)\}/g, (all, name) => (renames.has(name) ? `{${renames.get(name)}}` : all));
  const body = sink.map((l) => rename(l.indent + l.parts.join(" ")));
  for (const lines of mains.values()) for (const l of lines) l.parts = l.parts.map(rename);

  const head = [
    `# ${light.title || light.url}`,
    `# Captured from ${light.url} at ${input.viewport.width}x${input.viewport.height} by html2kaku.`,
    `file ${str(light.title || "Site")}`,
    "",
    ...tokens.toKaku(),
    "",
  ];
  return { text: [...head, ...body, ""].join("\n"), mains, failed };
}

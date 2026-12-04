// Variant sets: components that are versions of one thing (a primary and a
// ghost button) become one component with a `variant` line per version.
//
// Each member's main is written as usual, and the members' lines are
// compared one by one. They must have the same shapes with the same names in
// the same places; what differs (fills, colours, sizes, radii, texts, layout
// options) goes on the member's `variant` line. Anything a variant line can't
// say (a shape only one member has, a stroke only one has, a shape in
// another place) means the components stay separate.

/** One line of the drawing, as its parts: `["rect", "bg", "0,0", "10x10", "{bg}", "r=4"]`. */
export interface Line {
  indent: string;
  parts: string[];
}

export interface VariantMember {
  value: string;
  lines: Line[];
}

/** Options with a value to go back to when a member leaves them out. */
const DEFAULTS: Record<string, string> = {
  opacity: "1",
  clip: "yes",
  align: "left",
  r: "0",
  gap: "0",
  padding: "0",
  "align-items": "start",
  "justify-content": "start",
};

const FLAGS = new Set(["italic", "underline", "strike", "uppercase", "lowercase", "capitalize", "absolute", "hidden"]);

/** Options of a `use` line that are about the copy, not overrides of its shapes. */
const USE_OPTIONS = new Set(["name", "w", "h", "hide", "align-self", "justify-self", "col", "row", "span", "absolute"]);

interface Parsed {
  keyword: string;
  name: string;
  /** The layer name: a copy's `name=`, or its component's last part. */
  layer: string;
  xy: string | null;
  strings: string[];
  flags: string[];
  paints: string[];
  opts: Map<string, string>;
}

function parse(l: Line): Parsed {
  const [keyword, name, ...rest] = l.parts;
  const p: Parsed = { keyword, name, layer: name, xy: null, strings: [], flags: [], paints: [], opts: new Map() };
  for (const part of rest) {
    if (part.startsWith('"')) p.strings.push(part);
    else if (/^-?[\d.]+,-?[\d.]+$/.test(part)) p.xy = part;
    else if (/^[\d.]+x[\d.]+$/.test(part)) {
      const [w, h] = part.split("x");
      p.opts.set("w", w);
      p.opts.set("h", h);
    } else if (/^[^"{(]*?=/.test(part)) {
      const i = part.indexOf("=");
      p.opts.set(part.slice(0, i), part.slice(i + 1));
    } else if (FLAGS.has(part)) p.flags.push(part);
    else p.paints.push(part);
  }
  if (keyword === "use") p.layer = p.opts.get("name") ?? name.split("/").pop()!;
  return p;
}

/**
 * Merges the mains of a variant set into one component, or says why it
 * can't. The first member is the component as written; the result is its
 * lines with `variant` lines after the component line. `props` are the
 * variant properties of other sets, which nested copies may pick.
 */
export function mergeVariants(name: string, property: string, members: VariantMember[], props: Set<string>): Line[] | string {
  if (members.length < 2) return "a variant set needs two components";
  // The shapes are written once, as one of the members has them. Not any
  // member will do: a variant line can add a stroke the shapes don't have,
  // but not take one away. The first variant line stays the default.
  let first = "";
  for (let b = 0; b < members.length; b++) {
    const r = mergeOn(b, name, property, members, props);
    if (typeof r !== "string") return r;
    first ||= r;
  }
  return first;
}

function mergeOn(b: number, name: string, property: string, members: VariantMember[], props: Set<string>): Line[] | string {
  const base = members[b];
  const parsed = members.map((m) => m.lines.map(parse));
  const n = base.lines.length;
  for (const m of members) if (m.lines.length !== n) return `${m.value} has ${m.lines.length} lines, ${base.value} has ${n}`;
  // Each line's path below the component, for `Path.option=` targets.
  const paths: string[] = [];
  const stack: { indent: number; name: string }[] = [];
  for (let i = 0; i < n; i++) {
    const depth = base.lines[i].indent.length;
    while (stack.length && stack[stack.length - 1].indent >= depth) stack.pop();
    const own = parsed[b][i].layer;
    paths.push(i === 0 ? "" : [...stack.slice(1).map((s) => s.name), own].join("/"));
    stack.push({ indent: depth, name: own });
  }
  const shapeNames = new Set(parsed[b].slice(1).map((p) => p.layer));
  if (shapeNames.has(property)) return `the property ${property} is also the name of a shape in it`;

  const changes: string[][] = members.map(() => []);
  for (let i = 0; i < n; i++) {
    const a = parsed[b][i];
    for (const [k, other] of members.entries()) {
      if (k === b) continue;
      const o = parsed[k][i];
      const where = i === 0 ? "the component" : paths[i];
      if (base.lines[i].indent !== other.lines[i].indent || a.keyword !== o.keyword || (i > 0 && (a.name !== o.name || a.layer !== o.layer)))
        return `${other.value} has a different shape at ${where} (${o.keyword} ${o.layer}, not ${a.keyword} ${a.layer})`;
      if (i > 0 && a.xy !== o.xy) return `${where} is in another place in ${other.value}`;
      if (a.flags.join() !== o.flags.join()) return `${where} has other flags in ${other.value}`;
      const out = changes[k];
      const target = paths[i];
      // A copy's options are about the copy; everything else on its line overrides its shapes.
      const key = (opt: string) => (i === 0 ? opt : a.keyword === "use" && !USE_OPTIONS.has(opt) && !props.has(opt) ? `${target}/${opt}` : `${target}.${opt}`);
      if (a.strings.join() !== o.strings.join()) {
        if (i === 0 || o.strings.length !== 1) return `${where} has other text in ${other.value}`;
        out.push(`${target}=${o.strings[0]}`);
      }
      if (a.paints.join() !== o.paints.join()) {
        if (i === 0) out.push(...o.paints);
        else if (a.keyword === "text" && o.paints.length === 1) out.push(`${target}.color=${o.paints[0]}`);
        else if (o.paints.length === 1 && a.keyword !== "use") out.push(`${target}=${o.paints[0]}`);
        else return `${where} has other fills in ${other.value}`;
      }
      for (const opt of new Set([...a.opts.keys(), ...o.opts.keys()])) {
        const va = a.opts.get(opt);
        const vo = o.opts.get(opt) ?? DEFAULTS[opt];
        if (va === vo) continue;
        if (opt === "name") return `${where} has another name in ${other.value}`;
        if (vo === undefined) return `${other.value} has no ${opt}= on ${where}`;
        if (a.opts.has(opt) || DEFAULTS[opt] !== vo) out.push(`${key(opt)}=${vo}`);
      }
    }
  }
  const head: Line = { indent: base.lines[0].indent, parts: ["component", name, ...base.lines[0].parts.slice(2)] };
  const inner = base.lines[0].indent + "  ";
  const variantLines: Line[] = members.map((m, k) => ({ indent: inner, parts: ["variant", `${property}=${m.value}`, ...changes[k]] }));
  return [head, ...variantLines, ...base.lines.slice(1)];
}

/** The shapes of a main, without their looks: mains with the same one may merge. */
export function skeleton(lines: Line[]): string {
  return lines
    .slice(1)
    .map((l) => {
      const p = parse(l);
      return `${l.indent}${p.keyword} ${p.keyword === "use" ? `${p.name}:` : ""}${p.layer}${p.xy ? ` @${p.xy}` : ""}`;
    })
    .join("\n");
}

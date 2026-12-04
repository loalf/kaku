// Design tokens: the site's CSS custom properties become token sets (a Base
// set, and Light and Dark sets for what changes with the colour scheme), and
// every colour, radius, font and text style a shape uses is matched to a
// token. Values with no variable get an inferred token, so the drawing is
// linked throughout and `tokens.json` lists everything the page uses.

import { colorName, kakuHex } from "./color.ts";
import type { CssVar, TextStyle } from "./ir.ts";

export type TokenType =
  | "color"
  | "border-radius"
  | "spacing"
  | "sizing"
  | "dimension"
  | "font-size"
  | "letter-spacing"
  | "stroke-width"
  | "font-family"
  | "font-weight"
  | "number"
  | "opacity"
  | "typography";

export interface Typography {
  font: string;
  size: string;
  /** A number or a `{token}`. */
  weight: string;
  /** The weight and size as numbers, for naming. */
  w: number;
  px: number;
  lh: number;
  ls: number;
}

export interface Token {
  name: string;
  type: TokenType;
  /** The value in kaku syntax for each scheme: `#3B82F6`, `8`, `Inter`, `{color-blue-500}`. */
  light: string;
  dark: string;
  /** The resolved value, for matching. */
  lightValue: string;
  darkValue: string;
  source: "css" | "inferred";
  /** The CSS variable, for tokens that come from one. */
  css?: string;
  typography?: Typography;
  /** How many shapes use it. */
  uses: number;
  /** For inferred tokens: what the token stands for (`color|#3B82F6|#3B82F6`), the key curation files name it by. */
  key?: string;
  /** Named by a curation file, so automatic naming leaves it alone. */
  curated?: boolean;
}

export interface TokenOptions {
  /** Make tokens for values that have no CSS variable. */
  infer: boolean;
  /** Generic font families to real ones, e.g. system-ui → Inter. */
  fontMap: Record<string, string>;
  /** Names for inferred tokens, by key (from a curation file). */
  names?: Record<string, string>;
}

const GENERIC_FONTS: Record<string, string> = {
  "system-ui": "Inter",
  "-apple-system": "Inter",
  blinkmacsystemfont: "Inter",
  "ui-sans-serif": "Inter",
  "sans-serif": "Inter",
  "segoe ui": "Inter",
  "helvetica neue": "Inter",
  helvetica: "Inter",
  arial: "Arimo",
  "ui-serif": "Source Serif 4",
  serif: "Source Serif 4",
  georgia: "Gelasio",
  "times new roman": "Tinos",
  "ui-monospace": "JetBrains Mono",
  "sfmono-regular": "JetBrains Mono",
  menlo: "JetBrains Mono",
  monaco: "JetBrains Mono",
  consolas: "JetBrains Mono",
  monospace: "JetBrains Mono",
};

const WEIGHT_WORDS: Record<string, number> = {
  thin: 100, hairline: 100, extralight: 200, ultralight: 200, light: 300, regular: 400, book: 400, normal: 400,
  medium: 500, semibold: 600, demibold: 600, bold: 700, extrabold: 800, ultrabold: 800, black: 900, heavy: 900,
};

/**
 * One family per weight, as older sites declare them ("SourceSansProBold",
 * "Flux-Regular"): the family's real name and the weight in its name.
 */
function splitFace(name: string): { family: string; weight: number | null } {
  if (/\s/.test(name)) return { family: name, weight: null };
  const m = /^(.*?)[-_]?(thin|hairline|extralight|ultralight|light|regular|book|normal|medium|semibold|demibold|bold|extrabold|ultrabold|black|heavy)?(italic|oblique)?$/i.exec(name);
  const base = m && m[1] ? m[1] : name;
  const family = base.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/[-_]+/g, " ").trim();
  return { family: family || name, weight: m?.[2] ? WEIGHT_WORDS[m[2].toLowerCase()] : null };
}

function firstFamily(list: string): string {
  return list.split(",")[0].trim().replace(/^["']|["']$/g, "");
}

/** The family kaku should use for a CSS font-family list: the first one, with system fonts mapped. */
export function resolveFamily(list: string, fontMap: Record<string, string>): string {
  const first = firstFamily(list);
  const key = first.toLowerCase();
  for (const [k, v] of Object.entries(fontMap)) if (k.toLowerCase() === key) return v;
  return GENERIC_FONTS[key] ?? splitFace(first).family;
}

/** The weight a family's name stands for ("SourceSansProBold" is 700), if the name has one and isn't mapped. */
export function familyWeight(list: string, fontMap: Record<string, string>): number | null {
  const first = firstFamily(list);
  if (Object.keys(fontMap).some((k) => k.toLowerCase() === first.toLowerCase()) || GENERIC_FONTS[first.toLowerCase()]) return null;
  return splitFace(first).weight;
}

function typeFor(v: CssVar): TokenType | null {
  const n = v.name.toLowerCase();
  switch (v.kind) {
    case "color":
      return "color";
    case "font":
      return "font-family";
    case "number":
      if (/weight/.test(n)) return "font-weight";
      if (/opacity|alpha/.test(n)) return "opacity";
      if (/leading|line-height/.test(n)) return "number";
      return null;
    case "dimension":
      if (/radius|rounded/.test(n)) return "border-radius";
      if (/tracking|letter-spacing/.test(n)) return "letter-spacing";
      if (/leading|line-height/.test(n)) return "dimension";
      if (/font-size|^text-|^fs-|fontsize|type-size/.test(n)) return "font-size";
      if (/border-width|stroke|ring-width|outline-width/.test(n)) return "stroke-width";
      if (/space|spacing|gap|gutter|padding|margin|inset|offset/.test(n)) return "spacing";
      if (/size|width|height|container|breakpoint|screen/.test(n)) return "sizing";
      return "dimension";
  }
}

const sanitize = (name: string) => name.replace(/[^A-Za-z0-9_-]+/g, "-").replace(/^-+/, "") || "token";
const num = (n: number) => String(Math.round(n * 100) / 100);

export class Tokens {
  readonly list: Token[] = [];
  private byName = new Map<string, Token>();
  private cache = new Map<string, string>();
  readonly opts: TokenOptions;
  /** Whether the page looked different in dark mode. */
  themed = false;

  constructor(opts: TokenOptions) {
    this.opts = opts;
  }

  /** Tokens from the page's CSS variables, read in light mode and (if themed) dark mode. */
  addVars(light: CssVar[], dark: CssVar[] | null): void {
    const darkBy = new Map((dark ?? []).map((v) => [v.name, v]));
    const types = new Map<string, TokenType>();
    for (const v of light) {
      const t = typeFor(v);
      if (t) types.set(v.name, t);
    }
    const alias = (raw: string | null, type: TokenType): string | null => {
      const m = raw ? /^var\(\s*--([\w-]+)\s*(?:,.*)?\)$/s.exec(raw) : null;
      if (!m) return null;
      const t = types.get(m[1]);
      return t === type || (t && type === "border-radius" && t === "dimension") ? `{${sanitize(m[1])}}` : null;
    };
    const show = (v: CssVar, type: TokenType): string => {
      if (type === "color") return kakuHex(String(v.value));
      if (type === "font-family") return resolveFamily(String(v.value), this.opts.fontMap);
      return typeof v.value === "number" ? num(v.value) : String(v.value);
    };
    const added: Token[] = [];
    for (const v of light) {
      const type = types.get(v.name);
      if (!type) continue;
      const d = darkBy.get(v.name) ?? v;
      const lightValue = show(v, type);
      const darkValue = show(d, type);
      added.push(
        this.add({
          name: sanitize(v.name),
          type,
          light: alias(v.raw, type) ?? lightValue,
          dark: alias(d.raw, type) ?? darkValue,
          lightValue,
          darkValue,
          source: "css",
          css: `--${v.name}`,
          uses: 0,
        }),
      );
    }
    // An alias whose chain loops (`--font-sans: var(--font-sans)` in one rule,
    // a value in another) or ends at a different value keeps its value instead.
    for (const mode of ["light", "dark"] as const) {
      const valueKey = mode === "light" ? "lightValue" : "darkValue";
      for (const t of added) {
        const seen = new Set<string>([t.name]);
        let cur = t[mode];
        let ok = true;
        while (cur.startsWith("{")) {
          const target = this.byName.get(cur.slice(1, -1));
          if (!target || seen.has(target.name)) {
            ok = false;
            break;
          }
          seen.add(target.name);
          cur = target[mode];
        }
        if (!ok || (t[mode].startsWith("{") && this.byName.get(t[mode].slice(1, -1))?.[valueKey] !== t[valueKey])) t[mode] = t[valueKey];
      }
    }
  }

  private add(t: Token): Token {
    const curated = t.key ? this.opts.names?.[t.key] : undefined;
    if (curated) {
      t.name = curated;
      t.curated = true;
    }
    let name = t.name;
    for (let i = 2; this.byName.has(name); i++) name = `${t.name}-${i}`;
    t.name = name;
    this.list.push(t);
    this.byName.set(name, t);
    return t;
  }

  /** The best token for a value: semantic (aliasing or themed) CSS tokens first, then other CSS tokens, then inferred ones. */
  private find(type: TokenType[], light: string, dark: string): Token | null {
    const hits = this.list.filter((t) => type.includes(t.type) && t.lightValue === light && t.darkValue === dark);
    if (!hits.length) return null;
    const rank = (t: Token) =>
      (t.source === "css" ? 0 : 4) + (t.light.startsWith("{") || t.light !== t.dark ? 0 : 2) + (/\d/.test(t.name) ? 1 : 0);
    hits.sort((a, b) => rank(a) - rank(b) || a.name.length - b.name.length || a.name.localeCompare(b.name));
    return hits[0];
  }

  private ref(key: string, make: () => string): string {
    const hit = this.cache.get(key);
    if (hit !== undefined) {
      const t = this.byName.get(hit.slice(1, -1));
      if (t) t.uses++;
      return hit;
    }
    const v = make();
    this.cache.set(key, v);
    return v;
  }

  private use(t: Token): string {
    t.uses++;
    return `{${t.name}}`;
  }

  /** A colour for a shape: `{token}` or a literal. */
  color(light: string, dark: string = light, infer = true): string {
    const L = kakuHex(light);
    const D = kakuHex(dark);
    return this.ref(`c|${L}|${D}|${infer}`, () => {
      const t = this.find(["color"], L, D);
      if (t) return this.use(t);
      if (!this.opts.infer || !infer) return L;
      const base = L === D ? colorName(L) : `${colorName(L)}-${colorName(D)}`;
      return this.use(this.add({ name: `color-${base}`, type: "color", light: L, dark: D, lightValue: L, darkValue: D, source: "inferred", uses: 0, key: `color|${L}|${D}` }));
    });
  }

  /** A corner radius: `{token}` or a number. */
  radius(r: number): string {
    const v = num(r);
    return this.ref(`r|${v}`, () => {
      const t = this.find(["border-radius"], v, v);
      if (t) return this.use(t);
      if (!this.opts.infer) return v;
      return this.use(this.add({ name: `radius-${v.replace(".", "_")}`, type: "border-radius", light: v, dark: v, lightValue: v, darkValue: v, source: "inferred", uses: 0, key: `radius|${v}` }));
    });
  }

  /** A gap or padding in a layout: `{token}` or a number (no inferred tokens). */
  spacing(n: number): string {
    const v = num(n);
    if (n === 0) return "0";
    const t = this.find(["spacing"], v, v);
    return t ? this.use(t) : v;
  }

  private fontSize(n: number): string {
    const v = num(n);
    return this.ref(`fs|${v}`, () => {
      const t = this.find(["font-size"], v, v);
      if (t) return this.use(t);
      if (!this.opts.infer) return v;
      return this.use(this.add({ name: `font-size-${v.replace(".", "_")}`, type: "font-size", light: v, dark: v, lightValue: v, darkValue: v, source: "inferred", uses: 0, key: `font-size|${v}` }));
    });
  }

  private fontFamily(family: string): string {
    return this.ref(`ff|${family}`, () => {
      const t = this.find(["font-family"], family, family);
      if (t) return this.use(t);
      if (!this.opts.infer) return family;
      const slug = family.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
      return this.use(this.add({ name: `font-${slug}`, type: "font-family", light: family, dark: family, lightValue: family, darkValue: family, source: "inferred", uses: 0, key: `font-family|${family}` }));
    });
  }

  private fontWeight(w: number): string {
    const v = String(w);
    const t = this.find(["font-weight"], v, v);
    return t ? this.use(t) : v;
  }

  /**
   * A typography token for a text style (font, size, weight, line height,
   * letter spacing), named after the elements that use it most: `typo-h1`,
   * `typo-text-16`, `typo-text-14-bold`. Null when inference is off.
   */
  typography(s: TextStyle, tag: string, sample = ""): string | null {
    if (!this.opts.infer) return null;
    const family = resolveFamily(s.family, this.opts.fontMap);
    const named = familyWeight(s.family, this.opts.fontMap);
    // A face named for its weight ("…Bold") at the normal weight is that weight.
    if (named !== null && s.weight === 400) s = { ...s, weight: named };
    const lh = Math.round((s.lineHeight / s.size) * 100) / 100;
    const key = `ty|${family}|${s.size}|${s.weight}|${lh}|${num(s.letterSpacing)}`;
    const hit = this.cache.get(key);
    if (hit !== undefined) {
      const t = this.byName.get(hit.slice(1, -1))!;
      t.uses++;
      this.tags.get(t)!.push(tag);
      this.keepSample(t, sample);
      return hit;
    }
    const t = this.add({
      name: `typo-${num(s.size).replace(".", "_")}-${s.weight}`,
      type: "typography",
      light: "",
      dark: "",
      lightValue: key,
      darkValue: key,
      source: "inferred",
      uses: 1,
      key,
      typography: {
        font: this.fontFamily(family),
        size: this.fontSize(s.size),
        weight: this.fontWeight(s.weight),
        w: s.weight,
        px: s.size,
        lh,
        ls: s.letterSpacing,
      },
    });
    this.tags.set(t, [tag]);
    this.keepSample(t, sample);
    const ref = `{${t.name}}`;
    this.cache.set(key, ref);
    return ref;
  }

  private tags = new Map<Token, string[]>();
  private samples = new Map<Token, string[]>();

  private keepSample(t: Token, sample: string): void {
    const s = sample.replace(/\*\*/g, "").replace(/\s+/g, " ").trim().slice(0, 60);
    const list = this.samples.get(t) ?? [];
    if (s && list.length < 3 && !list.includes(s)) list.push(s);
    this.samples.set(t, list);
  }

  /** The elements a typography token is used on (`h2` ×3) and a few of its texts, for curation. */
  usage(t: Token): { tags: Record<string, number>; samples: string[] } {
    const tags: Record<string, number> = {};
    for (const g of this.tags.get(t) ?? []) tags[g] = (tags[g] ?? 0) + 1;
    return { tags, samples: this.samples.get(t) ?? [] };
  }

  /**
   * Gives typography tokens their final names, from the tags that use them
   * (`typo-h2`), and returns old name → new name for the references already
   * written. Call once, after every text has asked for its token.
   */
  nameTypography(): Map<string, string> {
    const renames = new Map<string, string>();
    const typos = this.list.filter((t) => t.type === "typography" && !t.curated);
    const taken = new Set(this.list.filter((t) => t.type !== "typography" || t.curated).map((t) => t.name));
    // Biggest first, so h1 goes to the largest heading style.
    typos.sort((a, b) => b.typography!.px - a.typography!.px || b.uses - a.uses);
    for (const t of typos) {
      const tags = this.tags.get(t) ?? [];
      const counts = new Map<string, number>();
      for (const g of tags) counts.set(g, (counts.get(g) ?? 0) + 1);
      const heading = [...counts.entries()].filter(([g]) => /^h[1-6]$/.test(g)).sort((a, b) => b[1] - a[1])[0];
      const w = t.typography!.w;
      const size = num(t.typography!.px).replace(".", "_");
      const base = heading ? `typo-${heading[0]}` : `typo-text-${size}${w >= 600 ? "-bold" : w === 500 ? "-medium" : ""}`;
      let name = base;
      for (let i = 2; taken.has(name); i++) name = `${base}-${i}`;
      taken.add(name);
      if (name !== t.name) {
        renames.set(t.name, name);
        this.byName.delete(t.name);
        t.name = name;
        this.byName.set(name, t);
      }
    }
    return renames;
  }

  /** The `tokens` and `theme` statements. */
  toKaku(): string[] {
    const used = this.list.filter((t) => t.source === "css" || t.uses > 0);
    const out: string[] = [];
    const line = (t: Token, value: string) => {
      if (t.type === "typography") {
        const ty = t.typography!;
        return `  typography ${t.name} font=${quote(ty.font)} size=${ty.size} weight=${ty.weight} lh=${ty.lh}${ty.ls ? ` ls=${num(ty.ls)}` : ""}`;
      }
      const comment = t.css ? ` # ${t.css}` : "";
      return `  ${t.type} ${t.name}=${quote(value)}${comment}`;
    };
    const base = used.filter((t) => !this.themed || t.light === t.dark);
    const themedTokens = this.themed ? used.filter((t) => t.light !== t.dark) : [];
    const order = (ts: Token[]) => [...ts.filter((t) => t.source === "css"), ...ts.filter((t) => t.source !== "css")];
    const block = (set: string, ts: Token[], pick: (t: Token) => string) => {
      if (!ts.length) return;
      out.push(`tokens ${set}`);
      let inferred = false;
      for (const t of order(ts)) {
        if (t.source === "inferred" && !inferred) {
          inferred = true;
          if (ts.some((x) => x.source === "css")) out.push("  # inferred: values the page uses that have no CSS variable");
        }
        out.push(line(t, pick(t)));
      }
    };
    block("Base", base, (t) => t.light);
    if (themedTokens.length) {
      block("Light", themedTokens, (t) => t.light);
      block("Dark", themedTokens, (t) => t.dark);
      out.push(`theme Mode/Light sets=${base.length ? "Base," : ""}Light`);
      out.push(`theme Mode/Dark sets=${base.length ? "Base," : ""}Dark`);
    }
    return out;
  }

  /** The tokens as `tokens.json` (the Tokens Studio / Penpot layout: sets, `$themes`, `$metadata`). */
  toJson(): object {
    const TYPES: Record<TokenType, string> = {
      color: "color",
      "border-radius": "borderRadius",
      spacing: "spacing",
      sizing: "sizing",
      dimension: "dimension",
      "font-size": "fontSizes",
      "letter-spacing": "letterSpacing",
      "stroke-width": "borderWidth",
      "font-family": "fontFamilies",
      "font-weight": "fontWeights",
      number: "number",
      opacity: "opacity",
      typography: "typography",
    };
    const used = this.list.filter((t) => t.source === "css" || t.uses > 0);
    const entry = (t: Token, v: string) => {
      const value =
        t.type === "typography"
          ? {
              fontFamily: t.typography!.font,
              fontSize: t.typography!.size,
              fontWeight: t.typography!.weight,
              lineHeight: String(t.typography!.lh),
              letterSpacing: num(t.typography!.ls),
            }
          : v;
      return {
        $value: value,
        $type: TYPES[t.type],
        $description: t.css ? `CSS ${t.css}` : `inferred; used ${t.uses}×`,
      };
    };
    const sets: Record<string, Record<string, object>> = {};
    const put = (set: string, t: Token, v: string) => ((sets[set] ??= {})[t.name] = entry(t, v));
    for (const t of used) {
      if (!this.themed || t.light === t.dark) put("Base", t, t.light);
      else {
        put("Light", t, t.light);
        put("Dark", t, t.dark);
      }
    }
    const order = ["Base", "Light", "Dark"].filter((s) => sets[s]);
    const ordered = Object.fromEntries(order.map((s) => [s, sets[s]]));
    const themes = this.themed && sets.Light
      ? ["Light", "Dark"].map((m) => ({
          name: m,
          group: "Mode",
          selectedTokenSets: Object.fromEntries(order.filter((s) => s === "Base" || s === m).map((s) => [s, "enabled"])),
        }))
      : [];
    return { ...ordered, $themes: themes, $metadata: { tokenSetOrder: order } };
  }
}

export function quote(v: string): string {
  return /^[^\s"=#]+$/.test(v) ? v : `"${v.replace(/\\/g, "\\\\").replace(/"/g, '\\"')}"`;
}

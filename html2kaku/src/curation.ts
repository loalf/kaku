// Curation files: decisions about a capture that the page itself can't
// give (what to call things, which repeats are components, which components
// are variants of one), kept next to the capture and applied on every run.
//
// They name what they decide about by keys that stay the same while the
// site does: a board by its layer path, a component by its markup's
// structure, an inferred token by its value. A capture of an unchanged page
// with the same curation file gives the same drawing.
//
// `html2kaku --curate` asks Claude to fill in what the file doesn't decide
// yet (see curate.ts); the file can also be written or edited by hand.

import { existsSync } from "node:fs";
import { readFile, writeFile } from "node:fs/promises";
import type { Component } from "./components.ts";
import type { VariantSet } from "./emit.ts";
import type { RawNode } from "./ir.ts";

export interface Curation {
  /** The page the site is drawn on (default `Site`). */
  page?: string;
  /** The board with the whole page (default: the root element's name). */
  board?: string;
  /** Layer path (`main/section-2`) to name. */
  boards: Record<string, string>;
  /** Component key to its name, or `keep: false` to draw its copies as plain shapes. */
  components: Record<string, { name: string; keep: boolean; was?: string; note?: string }>;
  /** Components that are versions of one; the first member is the default. */
  variants: { name: string; property: string; members: { key: string; value: string; was?: string }[] }[];
  /** Inferred token key (`color|#111827|#F3F4F6`) to name. */
  tokens: Record<string, string>;
  /** Typography key (`ty|Inter|16|400|1.5|0`) to name. */
  typography: Record<string, string>;
}

export function emptyCuration(): Curation {
  return { boards: {}, components: {}, variants: [], tokens: {}, typography: {} };
}

export async function loadCuration(file: string): Promise<Curation> {
  if (!existsSync(file)) return emptyCuration();
  const raw = JSON.parse(await readFile(file, "utf8")) as Partial<Curation>;
  return { ...emptyCuration(), ...raw };
}

const sorted = <T>(o: Record<string, T>) => Object.fromEntries(Object.entries(o).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)));

/** Writes the file with its keys in order, so that it diffs well. */
export async function saveCuration(file: string, c: Curation): Promise<void> {
  const out = {
    page: c.page,
    board: c.board,
    boards: sorted(c.boards),
    components: sorted(c.components),
    variants: [...c.variants].sort((a, b) => a.name.localeCompare(b.name)),
    tokens: sorted(c.tokens),
    typography: sorted(c.typography),
  };
  await writeFile(file, JSON.stringify(out, null, 2) + "\n");
}

// ------------------------------------------------------------------ names

/** Names a shape can't have if it is to be an override target. */
const RESERVED = new Set(["name", "hide", "repeat", "w", "h", "align-self", "justify-self", "col", "row", "span", "show"]);

export const valid = {
  layer: (s: string) => /^[A-Za-z_][A-Za-z0-9_-]*$/.test(s) && !RESERVED.has(s),
  component: (s: string) => /^[A-Za-z][A-Za-z0-9_-]*(\/[A-Za-z0-9][A-Za-z0-9_-]*)*$/.test(s),
  token: (s: string) => /^[A-Za-z][A-Za-z0-9_-]*$/.test(s),
  /** A variant property or value: a word kaku won't take for an option or shape. */
  property: (s: string) => /^[A-Z][A-Za-z0-9]*$/.test(s),
  value: (s: string) => /^[A-Za-z0-9][A-Za-z0-9_-]*$/.test(s),
};

/** Each box's layer path below the root: `header/nav`, the key a curation file names boards by. */
export function layerPaths(root: RawNode): Map<RawNode, string> {
  const out = new Map<RawNode, string>();
  const walk = (n: RawNode, prefix: string) => {
    for (const c of n.children) {
      const p = prefix ? `${prefix}/${c.name}` : c.name;
      out.set(c, p);
      walk(c, p);
    }
  };
  walk(root, "");
  return out;
}

/** Renames boards by the curation's layer paths. Returns every node's key (its path before renaming). */
export function applyBoards(root: RawNode, c: Curation, notes: string[]): Map<RawNode, string> {
  const keys = layerPaths(root);
  for (const [node, path] of keys) {
    const name = c.boards[path];
    if (!name) continue;
    if (!valid.layer(name)) {
      notes.push(`board ${path}: ${JSON.stringify(name)} is not a layer name kaku takes; kept ${node.name}`);
      continue;
    }
    node.name = name;
  }
  // Two siblings given the same name: the later ones get -2, -3.
  const walk = (n: RawNode) => {
    const seen = new Map<string, number>();
    for (const ch of n.children) {
      const k = seen.get(ch.name) ?? 0;
      seen.set(ch.name, k + 1);
      if (k) ch.name = `${ch.name}-${k + 1}`;
      walk(ch);
    }
  };
  walk(root);
  return keys;
}

/**
 * Renames and drops components as the curation says, and returns its
 * variant sets (the ones whose members were all found).
 */
export function applyComponents(components: { list: Component[]; of: Map<RawNode, Component> }, c: Curation, notes: string[]): VariantSet[] {
  const drop = new Set(components.list.filter((k) => c.components[k.key]?.keep === false));
  if (drop.size) {
    components.list = components.list.filter((k) => !drop.has(k));
    for (const [n, k] of components.of) if (drop.has(k)) components.of.delete(n);
  }
  const taken = new Set<string>();
  const byKey = new Map(components.list.map((k) => [k.key, k]));
  const sets: VariantSet[] = [];
  const inSet = new Set<Component>();
  for (const v of c.variants) {
    const members = v.members.map((m) => ({ comp: byKey.get(m.key), value: m.value }));
    const missing = v.members.filter((_, i) => !members[i].comp);
    if (missing.length) {
      if (members.filter((m) => m.comp).length) notes.push(`variant set ${v.name}: ${missing.map((m) => m.value).join(", ")} not on this page; set not made`);
      continue;
    }
    const comps = members.map((m) => m.comp!);
    const values = new Set(members.map((m) => m.value));
    if (!valid.component(v.name) || !valid.property(v.property) || values.size !== members.length || ![...values].every(valid.value) || comps.some((k) => inSet.has(k)) || taken.has(v.name)) {
      notes.push(`variant set ${v.name}: invalid (names, values, or a component in two sets); not made`);
      continue;
    }
    for (const k of comps) inSet.add(k);
    taken.add(v.name);
    sets.push({ name: v.name, property: v.property, members: members.map((m) => ({ comp: m.comp!, value: m.value })) });
  }
  // Curated names first, so automatic names that clash with them move aside.
  for (const k of components.list) {
    const want = c.components[k.key]?.name;
    if (!want || inSet.has(k)) continue;
    if (!valid.component(want) || taken.has(want)) {
      notes.push(`component ${k.name}: ${JSON.stringify(want)} is ${taken.has(want) ? "taken" : "not a component name"}; kept ${k.name}`);
      continue;
    }
    k.name = want;
    taken.add(want);
  }
  for (const k of components.list) {
    if (c.components[k.key]?.name === k.name || inSet.has(k)) continue;
    const base = k.name;
    for (let i = 2; taken.has(k.name); i++) k.name = `${base}-${i}`;
    taken.add(k.name);
  }
  return sets;
}

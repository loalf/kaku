// From a capture to the .kaku text: names, tokens, components, variants,
// with a curation file's decisions applied. Works on a copy of the capture,
// so it can run again with other decisions (before and after curation).

import { findComponents, tidyNames, type Component } from "./components.ts";
import { applyBoards, applyComponents, type Curation } from "./curation.ts";
import { emit, type EmitResult, type VariantSet } from "./emit.ts";
import type { PageData, RawNode } from "./ir.ts";
import { Tokens } from "./tokens.ts";

export interface BuildInput {
  light: PageData;
  dark: PageData | null;
  assets: Map<string, string>;
  viewport: { width: number; height: number };
  infer: boolean;
  fontMap: Record<string, string>;
  /** 0 for no components. */
  minRepeat: number;
  curation: Curation;
}

export interface Built {
  text: string;
  root: RawNode;
  tokens: Tokens;
  components: { list: Component[]; of: Map<RawNode, Component> };
  /** Each board's key in a curation file: its layer path before renaming. */
  boardKeys: Map<RawNode, string>;
  sets: VariantSet[];
  result: EmitResult;
  /** What the curation changed or couldn't apply. */
  notes: string[];
}

export function build(input: BuildInput): Built {
  const light = structuredClone(input.light);
  const dark = input.dark ? structuredClone(input.dark) : null;
  tidyNames(light.root);
  const notes: string[] = [];
  const boardKeys = applyBoards(light.root, input.curation, notes);
  const components = input.minRepeat ? findComponents(light.root, { minRepeat: input.minRepeat }) : { list: [], of: new Map() };
  let sets = applyComponents(components, input.curation, notes);

  const once = () => {
    const tokens = new Tokens({ infer: input.infer, fontMap: input.fontMap, names: { ...input.curation.tokens, ...input.curation.typography } });
    tokens.themed = !!dark;
    tokens.addVars(light.vars, dark?.vars ?? null);
    const result = emit({
      light,
      dark,
      tokens,
      components,
      assets: input.assets,
      viewport: input.viewport,
      variants: sets,
      pageName: input.curation.page,
      boardName: input.curation.board,
    });
    return { tokens, result };
  };
  let { tokens, result } = once();
  if (result.failed.length) {
    // Copies on the Site page were written for the sets; write the page again without the ones that failed.
    for (const f of result.failed) notes.push(`variant set ${f.set.name} not made: ${f.reason}`);
    const bad = new Set(result.failed.map((f) => f.set));
    sets = sets.filter((s) => !bad.has(s));
    ({ tokens, result } = once());
  }
  return { text: result.text, root: light.root, tokens, components, boardKeys, sets, result, notes };
}

// The curation step: asks Claude to name what the capture named after
// markup (boards, components, inferred tokens, text styles), to say which
// repeats are real components, and which components are variants of one.
//
// Claude sees the page and each component as pictures, with a summary of
// the drawing, and answers in a fixed JSON shape. Its answer only fills in
// the curation file (curation.ts); the drawing is then written from that
// file, so it is reviewed, kept in git and applied the same way every run,
// and Claude is asked again only about what is new on the page.

import Anthropic, { betaRefusalFallbackMiddleware } from "@anthropic-ai/sdk";
import { AnthropicBedrock } from "@anthropic-ai/bedrock-sdk";
import { betaZodOutputFormat } from "@anthropic-ai/sdk/helpers/beta/zod";
import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { BrowserContext } from "playwright-core";
import { z } from "zod";
import type { Built } from "./build.ts";
import { crops, type Rect } from "./capture.ts";
import type { Component } from "./components.ts";
import { valid, type Curation } from "./curation.ts";
import type { RawNode } from "./ir.ts";
import { mergeVariants, skeleton, type Line } from "./variants.ts";

export interface CurateOptions {
  connection: Connection;
  model: string;
  effort: "low" | "medium" | "high" | "xhigh" | "max";
  /** Ask about everything again, not only what the curation file doesn't decide yet. */
  again: boolean;
  /** Write the request (the summary and pictures) into this directory instead of sending it. */
  dryRun?: string;
}

const Answer = z.object({
  page: z.string().describe("Name for the page the site is drawn on, e.g. Home, Pricing"),
  board: z.string().describe("Layer name for the board that holds the whole page"),
  boards: z.array(z.object({ key: z.string(), name: z.string() })).describe("A name for each board marked new"),
  components: z
    .array(z.object({ key: z.string(), name: z.string(), keep: z.boolean(), note: z.string().describe("A few words: what it is, or why it isn't a component") }))
    .describe("A decision for each component marked new"),
  variants: z
    .array(
      z.object({
        name: z.string(),
        property: z.string(),
        members: z.array(z.object({ key: z.string(), value: z.string() })).describe("The default variant first"),
      }),
    )
    .describe("Variant sets, each from one candidate group (all of it or part of it)"),
  tokens: z.array(z.object({ key: z.string(), name: z.string() })).describe("A name for each inferred token marked new"),
  typography: z.array(z.object({ key: z.string(), name: z.string() })).describe("A name for each text style marked new"),
});
export type Answer = z.infer<typeof Answer>;

const SYSTEM = `You curate drawings that html2kaku captured from live websites. The drawings go into Figma and Penpot, where designers compare them with their designs and copy components and tokens from them, so they have to read like a design file a person made, not like the page's markup.

You get the page as pictures, a picture of each component, and a summary of the drawing: its boards (frames), its components (subtrees that repeat on the page), its inferred tokens (values the page uses with no CSS variable) and its text styles. Items marked "new": true need a decision; the others are decided already and show the names in use, so new names should fit with them.

Decide:
- page: a short page name (Home, Pricing, Docs).
- board: the layer name for the board with the whole page (HomePage).
- boards: a layer name for each new board, from what it is on the page (Header, Hero, FeatureGrid, PricingTable, Footer, NavLinks). Layer names are letters, digits, - and _, starting with a letter, no spaces; PascalCase. Keep a good existing name as it is. Names of siblings should differ.
- components: for each new component, a name and whether to keep it. Names are PascalCase, with / to group (Button, Nav/Link, Card/Feature, Badge). Keep it (keep: true) when it is a reusable piece of UI: buttons, cards, nav items, badges, list items, inputs, avatars. Drop it (keep: false) when the repeat is incidental: a layout wrapper, a spacer, two unrelated boxes that happen to match, a fragment that only makes sense inside a bigger component.
- variants: candidate groups list components whose shapes are the same and differ only in what a variant can change (colours, sizes, radii, texts); "differences" shows what each member changes against the first. Make a set when the members are versions of one thing (a primary and a ghost button; a small and a large card); a group of unrelated components that happen to share a shape is not a set. A set has a component name, one property (Kind, Size, State, Tone, Emphasis; PascalCase, one word) and a value per member (Primary, Ghost; PascalCase, no spaces). Put the default (the most common, or the plain one) first. Use only components from one candidate group per set; you may leave members out.
- tokens: a name for each new inferred token, by its role on the page, not its value: color-text-muted, color-surface-raised, color-brand, color-border-subtle, radius-card, radius-pill, font-size-lead, font-heading. Keep the type prefix (color-, radius-, font-size-, font-). Follow the naming style of the page's own CSS tokens when it has one. Letters, digits, - and _ only; no name the page's CSS tokens already have.
- typography: a name for each new text style, by its role: typo-display, typo-heading-1, typo-heading-2, typo-body, typo-body-small, typo-label, typo-caption, typo-nav, typo-button, typo-code. Same rules as tokens.

Answer for every item marked new, also where the current name is already right (give it back unchanged). Names must be unique within their kind.`;

// ------------------------------------------------------------- summary

function textsIn(n: RawNode, max: number): string[] {
  const out: string[] = [];
  const walk = (m: RawNode) => {
    if (out.length >= max) return;
    if (m.text) out.push(m.text.content.replace(/\*\*/g, "").replace(/\s+/g, " ").trim().slice(0, 60));
    m.children.forEach(walk);
  };
  walk(n);
  return out.filter(Boolean);
}

function outlineOf(n: RawNode, depth: number, of: Map<RawNode, Component>): string {
  if (of.has(n)) return `use ${of.get(n)!.name}`;
  const own = `${n.kind === "text" ? "text" : n.kind === "image" ? "image" : n.kind === "svg" ? "icon" : n.tag} ${n.name}`;
  if (!n.children.length || depth <= 0) return own;
  return `${own} [${n.children.slice(0, 8).map((c) => outlineOf(c, depth - 1, of)).join(", ")}${n.children.length > 8 ? ", …" : ""}]`;
}

const box = (n: RawNode, root: RawNode) => [n.x - root.x, n.y - root.y, n.w, n.h].map(Math.round);

/** Components that could be one component with variants: same shapes, and the differences a variant line can make. */
export function variantCandidates(mains: Map<Component, Line[]>, exclude: Set<Component>): { members: Component[]; differences: string[] }[] {
  const groups = new Map<string, Component[]>();
  for (const [c, lines] of mains) {
    if (exclude.has(c)) continue;
    const k = skeleton(lines);
    groups.set(k, [...(groups.get(k) ?? []), c]);
  }
  const out: { members: Component[]; differences: string[] }[] = [];
  for (const g of groups.values()) {
    if (g.length < 2) continue;
    // The biggest set that merges, adding members one at a time. A member
    // that differs only in its texts and images isn't a variant: it is the
    // same component with other content.
    let members = [g[0]];
    let merged: Line[] | null = null;
    for (const c of g.slice(1)) {
      const next = [...members, c];
      const r = mergeVariants("Set", "Kind", next.map((m, i) => ({ value: `V${i}`, lines: mains.get(m)! })), new Set());
      if (typeof r === "string") continue;
      const lines = r.filter((l) => l.parts[0] === "variant").map((l) => l.parts.slice(2));
      if (lines.some((parts) => parts.length > 0 && parts.every((p) => /^[^=]*="/.test(p)))) continue;
      members = next;
      merged = r;
    }
    if (!merged) continue;
    const differences = merged
      .filter((l) => l.parts[0] === "variant")
      .slice(1)
      .map((l, i) => `${members[i + 1].key}: ${l.parts.slice(2).join(" ") || "(no differences)"}`);
    out.push({ members, differences });
  }
  return out;
}

function pngSize(png: Buffer): [number, number] {
  return [png.readUInt32BE(16), png.readUInt32BE(20)];
}

export interface Request {
  summary: object;
  pictures: { label: string; rect: Rect; maxSide: number }[];
  /** What the answer may decide: the keys marked new, and the candidate groups. */
  open: { boards: Set<string>; components: Set<string>; tokens: Set<string>; typography: Set<string>; groups: Component[][] };
}

/** What to ask about, and the pictures to show: `shot` is the screenshot's size. */
export function request(built: Built, cur: Curation, shot: [number, number], again: boolean, page: { url: string; title: string }): Request {
  const root = built.root;
  const of = built.components.of;
  const open: Request["open"] = { boards: new Set(), components: new Set(), tokens: new Set(), typography: new Set(), groups: [] };

  // Boards, top down, stopping at component copies.
  const boards: object[] = [];
  const queue: [RawNode, number][] = root.children.map((c) => [c, 1]);
  while (queue.length && boards.length < 250) {
    const [n, depth] = queue.shift()!;
    if (of.has(n) || n.kind !== "box" || !n.children.length) continue;
    const key = built.boardKeys.get(n)!;
    const isNew = again || !cur.boards[key];
    if (isNew) open.boards.add(key);
    boards.push({ key, name: n.name, new: isNew, tag: n.tag, classes: n.classes.slice(0, 3), box: box(n, root), texts: textsIn(n, 2), contents: outlineOf(n, 1, of) });
    if (depth < 6) for (const c of n.children) queue.push([c, depth + 1]);
  }

  const inSet = new Set(built.sets.flatMap((s) => s.members.map((m) => m.comp)));
  const components = built.components.list.map((c) => {
    const isNew = again || (!cur.components[c.key] && !inSet.has(c));
    if (isNew) open.components.add(c.key);
    return {
      key: c.key,
      name: c.name,
      new: isNew,
      copies: c.instances.length,
      tag: c.master.tag,
      classes: c.master.classes.slice(0, 4),
      size: [Math.round(c.master.w), Math.round(c.master.h)],
      contents: outlineOf({ ...c.master, name: c.name }, 3, new Map()),
      texts: c.instances.slice(0, 4).map((i) => textsIn(i, 3).join(" · ")).filter(Boolean),
    };
  });
  const candidates = variantCandidates(built.result.mains, inSet);
  open.groups = candidates.map((g) => g.members);
  const variantSets = built.sets.map((s) => ({ name: s.name, property: s.property, members: s.members.map((m) => ({ key: m.comp.key, value: m.value })) }));

  const tokens = built.tokens.list
    .filter((t) => t.source === "inferred" && t.uses > 0 && t.type !== "typography" && t.key)
    .map((t) => {
      const isNew = again || !cur.tokens[t.key!];
      if (isNew) open.tokens.add(t.key!);
      return { key: t.key, name: t.name, new: isNew, type: t.type, value: t.light === t.dark ? t.light : { light: t.light, dark: t.dark }, uses: t.uses };
    });
  const typography = built.tokens.list
    .filter((t) => t.type === "typography" && t.uses > 0 && t.key)
    .map((t) => {
      const isNew = again || !cur.typography[t.key!];
      if (isNew) open.typography.add(t.key!);
      const ty = t.typography!;
      return { key: t.key, name: t.name, new: isNew, font: ty.font, size: ty.px, weight: ty.w, lineHeight: ty.lh, uses: t.uses, ...built.tokens.usage(t) };
    });
  const cssTokens = built.tokens.list
    .filter((t) => t.source === "css")
    .slice(0, 200)
    .map((t) => `${t.name} (${t.type}) = ${t.light}`);

  // Pictures: the page in tiles from the top, then one per component.
  const [pw, ph] = shot;
  const tileH = Math.round(pw * 1.25);
  const pictures: Request["pictures"] = [];
  for (let y = 0, i = 1; y < ph && i <= 4; y += tileH, i++) pictures.push({ label: `The page, part ${i} (from y=${y})`, rect: { x: 0, y, w: pw, h: Math.min(tileH, ph - y) }, maxSide: 1400 });
  for (const c of built.components.list.slice(0, 40)) {
    const [x, y, w, h] = box(c.master, root);
    pictures.push({ label: `Component ${c.key} (${c.name}), one of its ${c.instances.length} copies`, rect: { x: x - 8, y: y - 8, w: w + 16, h: h + 16 }, maxSide: 600 });
  }

  const summary = {
    page: { ...page, size: [Math.round(root.w), Math.round(root.h)], pageName: cur.page ?? "Site", boardName: cur.board ?? root.name, shownToBottom: ph <= tileH * 4 },
    boards,
    components,
    variantSets,
    variantCandidates: candidates.map((g) => ({ members: g.members.map((m) => m.key), differences: g.differences })),
    tokens,
    typography,
    cssTokens,
  };
  return { summary, pictures, open };
}

// --------------------------------------------------------------- asking

/** Where the requests go: Claude in Amazon Bedrock (`bedrock-runtime`), or the Claude API. */
export type Provider = "bedrock" | "claude";

/** On Bedrock, global inference profiles: they work from any region and send each request where there is capacity. */
export const MODELS: Record<Provider, { model: string; fallback: string }> = {
  bedrock: { model: "global.anthropic.claude-opus-5-5", fallback: "global.anthropic.claude-opus-4-8" },
  claude: { model: "claude-opus-5-5", fallback: "claude-opus-4-8" },
};

export interface Connection {
  provider: Provider;
  /** AWS region and named profile, for Bedrock; the environment's otherwise (and us-east-1). */
  region?: string;
  profile?: string;
}

async function ask(c: Connection, model: string, effort: CurateOptions["effort"], content: Anthropic.Beta.BetaContentBlockParam[]): Promise<Answer> {
  const params = {
    model,
    max_tokens: 32000,
    thinking: { type: "adaptive" as const },
    output_config: { effort, format: betaZodOutputFormat(Answer) },
    system: SYSTEM,
    messages: [{ role: "user" as const, content }],
  };
  const region = c.region ?? process.env.AWS_REGION ?? process.env.AWS_DEFAULT_REGION ?? "us-east-1";
  const where = c.provider === "bedrock" ? `Claude in Amazon Bedrock (${region})` : "the Claude API";
  // A named profile signs with that profile's keys, even when AWS_BEARER_TOKEN_BEDROCK is set.
  if (c.provider === "bedrock" && c.profile) process.env.AWS_PROFILE = c.profile;
  try {
    // A model that declines hands the request to another one. The Claude API
    // does that on the server; Bedrock doesn't, so the SDK does it there.
    const stream =
      c.provider === "bedrock"
        ? new AnthropicBedrock({
            awsRegion: region,
            ...(c.profile ? { apiKey: null } : {}),
            middleware: [betaRefusalFallbackMiddleware([{ model: MODELS.bedrock.fallback }])],
          }).beta.messages.stream(params)
        : new Anthropic().beta.messages.stream({ ...params, betas: ["server-side-fallback-2026-07-01"], fallbacks: "default" });
    const msg = await stream.finalMessage();
    if (msg.stop_reason === "refusal") throw new Error(`Claude declined to curate this page${msg.stop_details?.explanation ? `: ${msg.stop_details.explanation}` : ""}`);
    if (msg.stop_reason === "max_tokens") throw new Error("Claude's answer was cut off (max_tokens); try --selector to curate part of the page");
    if (!msg.parsed_output) throw new Error("Claude's answer didn't match the expected shape");
    return msg.parsed_output;
  } catch (e) {
    if (c.provider === "bedrock") {
      const cause = (e as Error).cause as Error | undefined;
      if (e instanceof Anthropic.AuthenticationError || (e as Error).name === "CredentialsProviderError" || cause?.name === "CredentialsProviderError")
        throw new Error(
          "no AWS credentials for Bedrock: set AWS_BEARER_TOKEN_BEDROCK, pass --aws-profile, or sign in with `aws sso login`. " +
            "A token in Claude Code's settings.json (env) is only set inside Claude Code: export it, or put it in .env.local",
        );
      if (e instanceof Anthropic.PermissionDeniedError)
        throw new Error(
          `${where} refused access to ${model} (${e.message}). The caller needs bedrock:InvokeModelWithResponseStream on the ` +
            "inference profile and its models (and bedrock:CallWithBearerToken with a bearer token); the account's first call to a model also needs " +
            "the aws-marketplace:Subscribe, Unsubscribe and ViewSubscriptions permissions and a payment method",
        );
      if (e instanceof Anthropic.NotFoundError)
        throw new Error(
          `${where} says ${model} doesn't exist (${e.message}). Check the model ID: on Bedrock it is an inference profile ` +
            "(global.anthropic.…, or us., eu., apac. for one geography), and not every region serves every profile",
        );
    } else if (e instanceof Anthropic.AuthenticationError) throw new Error("no Claude API credentials: run `ant auth login`, or set ANTHROPIC_API_KEY");
    if (e instanceof Anthropic.RateLimitError) throw new Error(`${where} is rate limiting these requests; try again in a minute`);
    if (e instanceof Anthropic.APIError) throw new Error(`${where}: error ${e.status}: ${e.message}`);
    throw e;
  }
}

/** Takes what the answer may decide into the curation file, leaving out names kaku won't take. */
export function mergeAnswer(cur: Curation, a: Answer, open: Request["open"], built: Built, again: boolean, notes: string[]): Curation {
  const next: Curation = structuredClone(cur);
  if ((again || !next.page) && a.page.trim() && a.page.length <= 40) next.page = a.page.trim();
  if ((again || !next.board) && valid.layer(a.board)) next.board = a.board;
  for (const b of a.boards) {
    if (!open.boards.has(b.key)) continue;
    if (valid.layer(b.name)) next.boards[b.key] = b.name;
    else notes.push(`board ${b.key}: ${JSON.stringify(b.name)} is not a layer name`);
  }
  const byKey = new Map(built.components.list.map((c) => [c.key, c]));
  for (const c of a.components) {
    if (!open.components.has(c.key) || !byKey.has(c.key)) continue;
    if (!valid.component(c.name)) {
      notes.push(`component ${c.key}: ${JSON.stringify(c.name)} is not a component name`);
      continue;
    }
    next.components[c.key] = { name: c.name, keep: c.keep, was: byKey.get(c.key)!.name, note: c.note };
  }
  const setMember = new Set(next.variants.flatMap((v) => v.members.map((m) => m.key)));
  for (const v of a.variants) {
    const group = open.groups.find((g) => v.members.every((m) => g.some((c) => c.key === m.key)));
    const values = new Set(v.members.map((m) => m.value));
    const problem = !group
      ? "its members aren't from one candidate group"
      : v.members.length < 2
        ? "it has one member"
        : !valid.component(v.name) || !valid.property(v.property) || ![...values].every(valid.value) || values.size !== v.members.length
          ? "a name, property or value kaku won't take"
          : v.members.some((m) => setMember.has(m.key) || next.components[m.key]?.keep === false)
            ? "a member is in another set or isn't kept"
            : next.variants.some((o) => o.name === v.name)
              ? "the name is taken"
              : null;
    if (problem) {
      notes.push(`variant set ${v.name}: not made, ${problem}`);
      continue;
    }
    for (const m of v.members) setMember.add(m.key);
    next.variants.push({ name: v.name, property: v.property, members: v.members.map((m) => ({ key: m.key, value: m.value, was: byKey.get(m.key)?.name })) });
  }
  const css = new Set(built.tokens.list.filter((t) => t.source === "css").map((t) => t.name));
  const taken = new Set([...css, ...Object.values(next.tokens), ...Object.values(next.typography)]);
  const name = (kind: "tokens" | "typography", key: string, n: string) => {
    if (!(kind === "tokens" ? open.tokens : open.typography).has(key)) return;
    const own = next[kind][key];
    if (own === n) return;
    if (!valid.token(n) || taken.has(n)) {
      notes.push(`token ${key}: ${JSON.stringify(n)} is ${taken.has(n) ? "taken" : "not a token name"}`);
      return;
    }
    if (own) taken.delete(own);
    next[kind][key] = n;
    taken.add(n);
  };
  for (const t of a.tokens) name("tokens", t.key, t.name);
  for (const t of a.typography) name("typography", t.key, t.name);
  return next;
}

/**
 * Asks Claude about what the curation file doesn't decide yet and returns
 * the file with its answers, or null when there was nothing to ask.
 */
export async function curate(
  built: Built,
  cur: Curation,
  screenshot: Buffer,
  context: BrowserContext,
  page: { url: string; title: string },
  o: CurateOptions,
  notes: string[],
  log: (s: string) => void,
): Promise<Curation | null> {
  const req = request(built, cur, pngSize(screenshot), o.again, page);
  const { open } = req;
  const count = open.boards.size + open.components.size + open.tokens.size + open.typography.size + open.groups.length;
  const pageOpen = o.again || !cur.page || !cur.board;
  if (!count && !pageOpen) {
    log("curation: nothing new to decide\n");
    return null;
  }
  log(
    `curation: ${o.dryRun ? "a request" : `asking ${o.model}`} about ${open.boards.size} boards, ${open.components.size} components, ` +
      `${open.groups.length} variant candidates, ${open.tokens.size + open.typography.size} tokens...\n`,
  );
  const shots = await crops(context, screenshot, req.pictures.map((p) => ({ ...p.rect, max: p.maxSide })));
  const content: Anthropic.Beta.BetaContentBlockParam[] = [];
  req.pictures.forEach((p, i) => {
    content.push({ type: "text", text: p.label });
    content.push({ type: "image", source: { type: "base64", media_type: "image/png", data: shots[i].toString("base64") } });
  });
  content.push({ type: "text", text: `The drawing, summarised:\n\n${JSON.stringify(req.summary, null, 1)}` });
  if (o.dryRun) {
    await mkdir(o.dryRun, { recursive: true });
    await writeFile(join(o.dryRun, "system.txt"), SYSTEM + "\n");
    await writeFile(join(o.dryRun, "summary.json"), JSON.stringify(req.summary, null, 1) + "\n");
    await writeFile(join(o.dryRun, "schema.json"), JSON.stringify(z.toJSONSchema(Answer), null, 1) + "\n");
    for (const [i, p] of req.pictures.entries()) await writeFile(join(o.dryRun, `${String(i + 1).padStart(2, "0")}-${p.label.replace(/[^A-Za-z0-9]+/g, "-").slice(0, 60)}.png`), shots[i]);
    log(`curation: wrote the request to ${o.dryRun} (${req.pictures.length} pictures), sent nothing\n`);
    return null;
  }
  const answer = await ask(o.connection, o.model, o.effort, content);
  return mergeAnswer(cur, answer, open, built, o.again, notes);
}

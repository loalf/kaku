#!/usr/bin/env node
// html2kaku: capture a web page as a .kaku drawing.

import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, rm, writeFile } from "node:fs/promises";
import { basename, dirname, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { build, type BuildInput } from "./build.ts";
import { capture, saveAssets, toUrl, type CaptureOptions } from "./capture.ts";
import { curate, MODELS, type CurateOptions, type Provider } from "./curate.ts";
import { rasterSlots } from "./components.ts";
import { emptyCuration, loadCuration, saveCuration } from "./curation.ts";
import type { RawNode } from "./ir.ts";

const HELP = `Usage: html2kaku <url|file.html> [options]

Captures a web page as a .kaku drawing: one board with the page's layers,
components for what repeats, and design tokens from its CSS variables
(Light and Dark themes when the page has a dark mode).

Writes, next to the output file (default: ./<page>.kaku):
  <name>.kaku          the drawing
  <name>-assets/       the images it uses
  <name>.tokens.json   the tokens (Tokens Studio / Penpot format)
  <name>.report.json   components, token use and warnings
  <name>.site.png      a screenshot of the page, to compare with a render

and reads <name>.curation.json, if there is one: names for boards,
components and tokens, which repeats are components, and variant sets.
--curate asks Claude to fill it in.

Options:
  -o, --out FILE        the .kaku file to write
  --width N             viewport width in px (default 1440)
  --height N            viewport height in px (default 900)
  --selector CSS        capture only this element
  --hide CSS            leave out what matches (repeatable): cookie banners, chat widgets
  --dark MODE           how the page goes dark: media (default; prefers-color-scheme),
                        class:NAME (a class on <html>), attr:NAME=VALUE, or none
  --min-repeat N        copies a subtree needs to become a component (default 2)
  --no-components       don't look for components
  --no-infer            only tokens from CSS variables; other values stay literal
  --font-map FROM=TO    use font TO for CSS family FROM (repeatable), e.g. system-ui=Inter
  --wait MS             wait this long after loading (default 0)
  --timeout MS          page load timeout (default 60000)
  --chrome PATH         a Chrome or Chromium binary (default: the installed Google Chrome)
  --lint                run \`kaku lint\` on the result

Curation:
  --curate              ask Claude to decide what the curation file doesn't yet
                        (names, components, variants), save it, and apply it
  --curate-again        ask about everything again, not only what is new
  --curation FILE       the curation file (default: <name>.curation.json)
  --no-curation         ignore the curation file
  --provider P          where to send the request: bedrock (Claude in Amazon Bedrock,
                        the default) or claude (the Claude API)
  --region R            the AWS region for Bedrock (default: AWS_REGION, AWS_DEFAULT_REGION, us-east-1)
  --aws-profile NAME    the AWS profile for Bedrock (default: the AWS credential chain)
  --model ID            the model (default ${MODELS.bedrock.model} on Bedrock,
                        ${MODELS.claude.model} on the Claude API)
  --effort LEVEL        low, medium (default), high, xhigh or max
  --dry-run             with --curate: write what would be sent to Claude (summary,
                        pictures) into <name>.curation-request/ instead of sending it
  --verify              check that the curation leaves the page looking the same
                        (renders it with and without, with kaku); on with --curate
  --debug               also write <name>.ir.json, the tree captured from the page
  -h, --help            show this help

Environment variables (AWS_BEARER_TOKEN_BEDROCK, AWS_REGION, ANTHROPIC_API_KEY...)
can also go in a .env.local file in the current directory.
`;

function count(n: RawNode, f: (n: RawNode) => boolean): number {
  return (f(n) ? 1 : 0) + n.children.reduce((s, c) => s + count(c, f), 0);
}

const rel = (p: string) => (p.startsWith(process.cwd() + "/") ? p.slice(process.cwd().length + 1) : p);

/**
 * Renders the Site page with and without the curation and compares them:
 * names and variant sets shouldn't change a pixel. Null when kaku can't run.
 */
async function verify(out: string, plain: string): Promise<boolean | null> {
  const dir = dirname(out);
  const base = basename(out).replace(/\.kaku$/, "");
  // Next to the drawing, so that the images' paths work.
  const a = join(dir, `.${base}.plain.kaku`);
  const pa = join(dir, `.${base}.plain.png`);
  const pb = join(dir, `.${base}.curated.png`);
  try {
    await writeFile(a, plain);
    const r1 = spawnSync("kaku", [a, "-e", pa], { encoding: "utf8" });
    if (r1.error) {
      process.stderr.write(`verify: can't run kaku (${r1.error.message})\n`);
      return null;
    }
    const r2 = spawnSync("kaku", [out, "-e", pb, `--diff=${pa}`], { encoding: "utf8" });
    const said = (r2.stdout + r2.stderr).trim();
    if (r1.status !== 0 || r2.status !== 0) {
      process.stderr.write(`verify: kaku failed:\n${r1.stderr}${said}\n`);
      return false;
    }
    if (/no change/.test(said)) {
      process.stderr.write("verify: the curated drawing renders the same as the plain one\n");
      return true;
    }
    process.stderr.write(`verify: the curation changes how the page looks:\n${said}\n`);
    return false;
  } finally {
    await Promise.all([a, pa, pb, pb.replace(/\.png$/, ".diff.png")].map((f) => rm(f, { force: true })));
  }
}

async function main(): Promise<number> {
  // Credentials and settings kept out of the shell (AWS_BEARER_TOKEN_BEDROCK, AWS_REGION, ANTHROPIC_API_KEY).
  // Variables already set in the environment win over the file.
  if (existsSync(".env.local")) process.loadEnvFile(".env.local");
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      out: { type: "string", short: "o" },
      width: { type: "string", default: "1440" },
      height: { type: "string", default: "900" },
      selector: { type: "string" },
      hide: { type: "string", multiple: true, default: [] },
      dark: { type: "string", default: "media" },
      "min-repeat": { type: "string", default: "2" },
      "no-components": { type: "boolean", default: false },
      "no-infer": { type: "boolean", default: false },
      "font-map": { type: "string", multiple: true, default: [] },
      wait: { type: "string", default: "0" },
      timeout: { type: "string", default: "60000" },
      chrome: { type: "string" },
      lint: { type: "boolean", default: false },
      curate: { type: "boolean", default: false },
      "curate-again": { type: "boolean", default: false },
      curation: { type: "string" },
      "no-curation": { type: "boolean", default: false },
      provider: { type: "string", default: "bedrock" },
      region: { type: "string" },
      "aws-profile": { type: "string" },
      model: { type: "string" },
      effort: { type: "string", default: "medium" },
      verify: { type: "boolean", default: false },
      "dry-run": { type: "boolean", default: false },
      debug: { type: "boolean", default: false },
      help: { type: "boolean", short: "h", default: false },
    },
  });
  if (values.help || positionals.length !== 1) {
    process.stdout.write(HELP);
    return values.help ? 0 : 2;
  }
  const dark = values.dark!;
  if (!/^(media|none|class:[\w-]+|attr:[\w-]+(=.*)?)$/.test(dark)) throw new Error(`--dark: expected media, class:NAME, attr:NAME=VALUE or none, not ${dark}`);
  const int = (name: string, v: string) => {
    const n = Number(v);
    if (!Number.isInteger(n) || n < 0) throw new Error(`--${name}: expected a whole number, not ${v}`);
    return n;
  };
  const fontMap: Record<string, string> = {};
  for (const m of values["font-map"]!) {
    const [from, to] = m.split("=");
    if (!from || !to) throw new Error(`--font-map: expected FROM=TO, not ${m}`);
    fontMap[from.trim()] = to.trim();
  }
  const effort = values.effort as CurateOptions["effort"];
  if (!["low", "medium", "high", "xhigh", "max"].includes(effort)) throw new Error(`--effort: expected low, medium, high, xhigh or max, not ${effort}`);
  const curating = values.curate || values["curate-again"];
  const provider = values.provider as Provider;
  if (provider !== "bedrock" && provider !== "claude") throw new Error(`--provider: expected bedrock or claude, not ${provider}`);
  const region = values.region ?? process.env.AWS_REGION ?? process.env.AWS_DEFAULT_REGION;
  if (curating && values["no-curation"]) throw new Error("--curate and --no-curation don't go together");
  const opts: CaptureOptions = {
    width: int("width", values.width!),
    height: int("height", values.height!),
    selector: values.selector ?? null,
    hide: values.hide!,
    dark,
    wait: int("wait", values.wait!),
    timeout: int("timeout", values.timeout!),
    chrome: values.chrome ?? null,
  };

  const url = toUrl(positionals[0]);
  process.stderr.write(`capturing ${url} at ${opts.width}x${opts.height}...\n`);
  const session = await capture(url, opts);
  try {
    const { light, dark: darkData } = session.capture;
    const slug = (light.title || new URL(url).hostname || "page").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 60) || "page";
    const out = resolve(values.out ?? `${slug}.kaku`);
    const dir = dirname(out);
    const base = basename(out).replace(/\.kaku$/, "");
    await mkdir(dir, { recursive: true });
    const warnings = [...light.warnings];

    if (values.debug) await writeFile(join(dir, `${base}.ir.json`), JSON.stringify({ light, dark: darkData }, null, 1) + "\n");
    const minRepeat = values["no-components"] ? 0 : Math.max(2, int("min-repeat", values["min-repeat"]!));
    // SVGs that differ between a component's copies become images, rasterised with the others.
    if (minRepeat) rasterSlots(light.root, minRepeat);
    const assets = await saveAssets(light.root, join(dir, `${base}-assets`), `${base}-assets`, session.context, session.page, warnings);

    const curationFile = resolve(values.curation ?? join(dir, `${base}.curation.json`));
    let curation = values["no-curation"] ? emptyCuration() : await loadCuration(curationFile);
    const input: BuildInput = {
      light,
      dark: darkData,
      assets,
      viewport: { width: opts.width, height: opts.height },
      infer: !values["no-infer"],
      fontMap,
      minRepeat,
      curation,
    };
    let built = build(input);
    const curationNotes: string[] = [];
    if (curating) {
      const next = await curate(
        built,
        curation,
        session.capture.screenshot,
        session.context,
        { url: light.url, title: light.title },
        {
          connection: { provider, region, profile: values["aws-profile"] },
          model: values.model ?? MODELS[provider].model,
          effort,
          again: values["curate-again"]!,
          dryRun: values["dry-run"] ? join(dir, `${base}.curation-request`) : undefined,
        },
        curationNotes,
        (s) => process.stderr.write(s),
      );
      if (next) {
        curation = next;
        await saveCuration(curationFile, curation);
        process.stderr.write(`curation: wrote ${rel(curationFile)}\n`);
        built = build({ ...input, curation });
      }
    }
    curationNotes.push(...built.notes);
    const { tokens, components } = built;
    await writeFile(out, built.text);
    await writeFile(join(dir, `${base}.tokens.json`), JSON.stringify(tokens.toJson(), null, 2) + "\n");
    await writeFile(join(dir, `${base}.site.png`), session.capture.screenshot);
    if (session.capture.darkScreenshot) await writeFile(join(dir, `${base}.site-dark.png`), session.capture.darkScreenshot);

    const used = tokens.list.filter((t) => t.uses > 0);
    const report = {
      url: light.url,
      title: light.title,
      viewport: { width: opts.width, height: opts.height },
      page: { width: light.width, height: light.height },
      themed: !!darkData,
      layers: count(light.root, () => true) - 1,
      components: components.list.map((c) => ({
        name: c.name,
        key: c.key,
        copies: c.instances.length,
        size: [Math.round(c.master.w), Math.round(c.master.h)],
        layout: c.layout ? `${c.layout.dir}, ${c.layout.hugW ? "hug" : "fixed"} width, ${c.layout.hugH ? "hug" : "fixed"} height` : "fixed",
      })),
      tokens: {
        fromCss: tokens.list.filter((t) => t.source === "css").length,
        fromCssUsed: used.filter((t) => t.source === "css").length,
        inferred: used.filter((t) => t.source === "inferred").length,
        inferredColors: used.filter((t) => t.source === "inferred" && t.type === "color").map((t) => ({ name: t.name, light: t.light, dark: t.dark, uses: t.uses })),
      },
      curation: existsSync(curationFile) && !values["no-curation"]
        ? {
            file: rel(curationFile),
            variantSets: built.sets.map((s) => ({ name: s.name, property: s.property, values: s.members.map((m) => m.value) })),
            dropped: Object.values(curation.components).filter((c) => !c.keep).length,
            notes: curationNotes,
          }
        : null,
      warnings,
    };
    await writeFile(join(dir, `${base}.report.json`), JSON.stringify(report, null, 2) + "\n");

    process.stderr.write(
      `wrote ${rel(out)}: ${report.layers} layers, ${components.list.length} components, ` +
        `${report.tokens.fromCss} tokens from CSS variables (${report.tokens.fromCssUsed} used), ${report.tokens.inferred} inferred` +
        `${darkData ? ", light and dark themes" : ""}\n`,
    );
    for (const w of warnings) process.stderr.write(`warning: ${w}\n`);
    for (const n of curationNotes) process.stderr.write(`curation: ${n}\n`);

    if ((values.verify || curating) && report.curation) {
      const same = await verify(out, build({ ...input, curation: emptyCuration() }).text);
      if (same === false) return 1;
    }

    if (values.lint) {
      const r = spawnSync("kaku", ["lint", "--no-hints", out], { stdio: "inherit" });
      if (r.error) process.stderr.write(`can't run kaku lint: ${r.error.message}\n`);
      else if (r.status !== 0) return 1;
    }
    return 0;
  } finally {
    await session.close();
  }
}

main().then(
  (code) => process.exit(code),
  (e: Error) => {
    process.stderr.write(`html2kaku: ${e.message}\n`);
    process.exit(1);
  },
);

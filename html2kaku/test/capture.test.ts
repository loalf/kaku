// End to end: capture the fixture page in Chrome and check the drawing.
// Skipped when Chrome can't be started (set CHROME to a binary to use another).

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";

const cli = join(import.meta.dirname, "..", "src", "cli.ts");
const fixture = join(import.meta.dirname, "fixtures", "landing.html");
const dir = mkdtempSync(join(tmpdir(), "html2kaku-"));
const chromeArgs = process.env.CHROME ? ["--chrome", process.env.CHROME] : [];

let chrome = true;
before(async () => {
  try {
    const b = await chromium.launch(process.env.CHROME ? { executablePath: process.env.CHROME } : { channel: "chrome" });
    await b.close();
  } catch {
    chrome = false;
  }
});
after(() => rmSync(dir, { recursive: true, force: true }));

function run(out: string, ...args: string[]): string {
  const r = spawnSync(process.execPath, [cli, fixture, "-o", out, ...chromeArgs, ...args], { encoding: "utf8", timeout: 120_000 });
  assert.equal(r.status, 0, r.stderr);
  return readFileSync(out, "utf8");
}

test("captures the landing page: tokens, themes, components, copies", (t) => {
  if (!chrome) return t.skip("Chrome is not available");
  const kaku = run(join(dir, "landing.kaku"));
  // CSS variables, with their aliases, and the dark scheme as a theme
  assert.match(kaku, /^ {2}color surface=\{gray-50\} # --surface$/m);
  assert.match(kaku, /^tokens Dark\n(?: {2}.*\n)* {2}color surface="#151D2E"/m);
  assert.match(kaku, /^theme Mode\/Dark sets=Base,Dark$/m);
  // Repeated parts become components, used with overrides
  for (const c of ["Card", "Btn/Primary", "Pill", "Icon", "Link"]) assert.match(kaku, new RegExp(`^component ${c} `, "m"), c);
  assert.match(kaku, /^component Btn\/Primary w=hug h=49 .*layout=row padding=12,22,12,22/m);
  assert.match(kaku, /use Card \d+,\d+ name=card-2 h3="Recipe box"/);
  assert.match(kaku, /use Pill \d+,\d+ name=pill-3 label="Under 30 minutes"/);
  // Pills link to the radius token as written in CSS (9999px), not a clamped value
  assert.match(kaku, /^component Pill .*r=\{radius-full\}/m);
  // The visually hidden span is left out
  assert.doesNotMatch(kaku, /"Hidden"/);
  const tokens = JSON.parse(readFileSync(join(dir, "landing.tokens.json"), "utf8"));
  assert.deepEqual(tokens.$metadata.tokenSetOrder, ["Base", "Light", "Dark"]);
  assert.equal(tokens.Dark.bg.$value, "#0B1220");
});

test("the same page gives the same drawing", (t) => {
  if (!chrome) return t.skip("Chrome is not available");
  assert.equal(run(join(dir, "a.kaku")).replace(/a-assets/g, "x"), run(join(dir, "b.kaku")).replace(/b-assets/g, "x"));
});

test("the drawing has no lint errors", (t) => {
  if (!chrome) return t.skip("Chrome is not available");
  const out = join(dir, "lint.kaku");
  run(out);
  const r = spawnSync("kaku", ["lint", "--no-hints", out], { encoding: "utf8" });
  if (r.error) return t.skip("kaku is not on the PATH");
  assert.match(r.stdout + r.stderr, /\b0 errors\b/, r.stdout + r.stderr);
});

test("a curation file renames and merges variants, and the page looks the same", (t) => {
  if (!chrome) return t.skip("Chrome is not available");
  const out = join(dir, "curated.kaku");
  run(out);
  const report = JSON.parse(readFileSync(join(dir, "curated.report.json"), "utf8"));
  const key = (name: string) => report.components.find((c: { name: string }) => c.name === name).key;
  const curation = {
    page: "Home",
    boards: { hero: "Hero" },
    components: { [key("Card")]: { name: "Card/Feature", keep: true }, [key("Icon")]: { name: "Icon", keep: false } },
    variants: [{ name: "Button", property: "Kind", members: [{ key: key("Btn/Primary"), value: "Primary" }, { key: key("Btn/Ghost"), value: "Ghost" }] }],
    tokens: { "color|#FFFFFF|#FFFFFF": "color-on-brand" },
  };
  writeFileSync(join(dir, "curated.curation.json"), JSON.stringify(curation));
  const verify = spawnSync("kaku", ["--version"], { encoding: "utf8" }).error ? [] : ["--verify"];
  const kaku = run(out, ...verify);
  assert.match(kaku, /^page Home$/m);
  assert.match(kaku, /^ {2}board Hero /m);
  assert.match(kaku, /^component Card\/Feature /m);
  assert.doesNotMatch(kaku, /^component Icon /m);
  assert.match(kaku, /^component Button .*\n {2}variant Kind=Primary\n {2}variant Kind=Ghost none /m);
  assert.match(kaku, /use Button \d+,\d+ Kind=Ghost name=btn label="Contact us"/);
  assert.match(kaku, /color color-on-brand="#FFFFFF"/);
});

// Opens the page in Chrome (through Playwright), captures it once in light
// mode and once in dark mode, and fetches the images it shows.

import { createHash } from "node:crypto";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { existsSync } from "node:fs";
import { chromium, type Browser, type BrowserContext, type Page } from "playwright-core";
import type { PageData, RawNode } from "./ir.ts";
import { extractPage, materializePseudo, restorePseudo } from "./page.ts";

export interface CaptureOptions {
  width: number;
  height: number;
  selector: string | null;
  /** Selectors of things to leave out (cookie banners, chat widgets). */
  hide: string[];
  /**
   * How the site switches to dark mode: `media` (prefers-color-scheme),
   * `class:NAME` (a class on <html>), `attr:NAME=VALUE` (an attribute on
   * <html>), or `none`.
   */
  dark: string;
  /** Extra time to wait after loading, in ms. */
  wait: number;
  timeout: number;
  chrome: string | null;
}

export interface Capture {
  light: PageData;
  dark: PageData | null;
  screenshot: Buffer;
  darkScreenshot: Buffer | null;
}

export function toUrl(target: string): string {
  if (/^[a-z][a-z0-9+.-]*:/i.test(target)) return target;
  if (existsSync(target)) return pathToFileURL(target).href;
  return `https://${target}`;
}

async function launch(o: CaptureOptions): Promise<Browser> {
  try {
    return await chromium.launch(o.chrome ? { executablePath: o.chrome } : { channel: "chrome" });
  } catch (e) {
    throw new Error(
      `couldn't start Chrome (${(e as Error).message.split("\n")[0]}). Install Google Chrome, or pass --chrome PATH to a Chrome or Chromium binary.`,
    );
  }
}

async function settle(page: Page, o: CaptureOptions): Promise<void> {
  await page.waitForLoadState("networkidle", { timeout: 10_000 }).catch(() => {});
  // Load lazy images: make them eager and scroll through the page.
  await page.evaluate(async () => {
    for (const img of Array.from(document.images)) img.loading = "eager";
    const step = Math.max(200, window.innerHeight * 0.8);
    for (let y = 0; y < document.documentElement.scrollHeight; y += step) {
      window.scrollTo(0, y);
      await new Promise((r) => setTimeout(r, 60));
    }
    window.scrollTo(0, 0);
  });
  await page.waitForLoadState("networkidle", { timeout: 10_000 }).catch(() => {});
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  await page.evaluate(() =>
    Promise.all(
      Array.from(document.images)
        .filter((i) => !i.complete)
        .map((i) => new Promise((r) => ((i.onload = r), (i.onerror = r), setTimeout(r, 5000)))),
    ),
  );
  if (o.wait) await page.waitForTimeout(o.wait);
}

async function setDark(page: Page, mode: string, on: boolean): Promise<void> {
  if (mode === "media") await page.emulateMedia({ colorScheme: on ? "dark" : "light" });
  else if (mode.startsWith("class:")) {
    await page.evaluate(([cls, add]) => document.documentElement.classList.toggle(cls, add), [mode.slice(6), on] as const);
  } else if (mode.startsWith("attr:")) {
    const [name, value = "dark"] = mode.slice(5).split("=");
    await page.evaluate(
      ([n, v, add]) => (add ? document.documentElement.setAttribute(n, v) : document.documentElement.removeAttribute(n)),
      [name, value, on] as const,
    );
  }
  await page.waitForTimeout(250); // transitions are reduced, but give scripts a moment
}

async function shoot(page: Page, selector: string | null): Promise<Buffer> {
  if (selector) return page.locator(selector).first().screenshot({ animations: "disabled" });
  return page.screenshot({ fullPage: true, animations: "disabled" });
}

/** Whether two captures differ in any colour. */
function sameColors(a: RawNode, b: RawNode | undefined): boolean {
  if (!b) return true;
  const key = (n: RawNode) => JSON.stringify([n.fills, n.border, n.sides, n.text?.style.color, n.svg && "paths" in n.svg ? n.svg.paths.map((p) => [p.fill, p.stroke]) : null]);
  if (key(a) !== key(b)) return false;
  const byId = new Map(b.children.map((c) => [c.id, c]));
  return a.children.every((c) => sameColors(c, byId.get(c.id)));
}

export async function capture(url: string, o: CaptureOptions): Promise<{ capture: Capture; context: BrowserContext; page: Page; close: () => Promise<void> }> {
  const browser = await launch(o);
  const context = await browser.newContext({
    viewport: { width: o.width, height: o.height },
    deviceScaleFactor: 1,
    colorScheme: "light",
    reducedMotion: "reduce",
  });
  const page = await context.newPage();
  await page.goto(url, { waitUntil: "load", timeout: o.timeout });
  await settle(page, o);
  if (o.hide.length) await page.addStyleTag({ content: o.hide.map((s) => `${s} { display: none !important; }`).join("\n") });
  await page.addStyleTag({ content: "*, *::before, *::after { transition: none !important; animation: none !important; caret-color: transparent !important; }" });
  await page.evaluate(() => window.scrollTo(0, 0));

  const opts = { selector: o.selector };
  // The screenshot shows the page as it is; the extractor sees its pseudo-elements as elements.
  const extract = async () => {
    await page.evaluate(materializePseudo);
    try {
      return await page.evaluate(extractPage, opts);
    } finally {
      await page.evaluate(restorePseudo);
    }
  };
  const screenshot = await shoot(page, o.selector);
  const light = await extract();
  let dark: PageData | null = null;
  let darkScreenshot: Buffer | null = null;
  if (o.dark !== "none") {
    await setDark(page, o.dark, true);
    const d = await extract();
    const varsDiffer = JSON.stringify(d.vars) !== JSON.stringify(light.vars);
    if (varsDiffer || !sameColors(light.root, d.root)) {
      dark = d;
      darkScreenshot = await shoot(page, o.selector);
    }
    await setDark(page, o.dark, false);
  }
  return {
    capture: { light, dark, screenshot, darkScreenshot },
    context,
    page,
    close: () => browser.close(),
  };
}

// ----------------------------------------------------------------- assets

function kindOf(b: Buffer): "png" | "jpg" | "webp" | null {
  if (b.length > 8 && b[0] === 0x89 && b[1] === 0x50 && b[2] === 0x4e && b[3] === 0x47) return "png";
  if (b.length > 3 && b[0] === 0xff && b[1] === 0xd8 && b[2] === 0xff) return "jpg";
  if (b.length > 12 && b.toString("ascii", 0, 4) === "RIFF" && b.toString("ascii", 8, 12) === "WEBP") return "webp";
  return null;
}

/** Turns any image the browser can show (SVG, GIF, AVIF...) into a PNG, drawn by the page. */
async function toPng(page: Page, data: Buffer, mime: string, w: number, h: number): Promise<Buffer | null> {
  const url = `data:${mime};base64,${data.toString("base64")}`;
  const b64 = await page.evaluate(
    async ([src, w, h]) => {
      const img = new Image();
      img.src = src;
      try {
        await img.decode();
      } catch {
        return null;
      }
      const scale = 2;
      const cw = Math.max(1, Math.round((w || img.naturalWidth || 64) * scale));
      const ch = Math.max(1, Math.round((h || img.naturalHeight || 64) * scale));
      const c = document.createElement("canvas");
      c.width = cw;
      c.height = ch;
      c.getContext("2d")!.drawImage(img, 0, 0, cw, ch);
      return c.toDataURL("image/png").split(",")[1];
    },
    [url, w, h] as const,
  );
  return b64 ? Buffer.from(b64, "base64") : null;
}

/**
 * Writes the images the drawing needs into `dir` and returns, for each image
 * URL and each rasterised node (`#id`), its file relative to the .kaku file.
 * Files are named by their content, so capturing an unchanged page again
 * gives the same names.
 */
export async function saveAssets(
  root: RawNode,
  dir: string,
  rel: string,
  context: BrowserContext,
  page: Page,
  warnings: string[],
): Promise<Map<string, string>> {
  const out = new Map<string, string>();
  const want = new Map<string, RawNode>(); // url → first node that shows it
  const rasters: RawNode[] = [];
  const walk = (n: RawNode) => {
    if (n.image && "src" in n.image && !want.has(n.image.src)) want.set(n.image.src, n);
    if (n.image && "raster" in n.image) rasters.push(n);
    if (n.svg && "markup" in n.svg) rasters.push(n);
    for (const f of n.fills) if (f.type === "image" && !want.has(f.src)) want.set(f.src, n);
    n.children.forEach(walk);
  };
  walk(root);
  if (!want.size && !rasters.length) return out;
  await mkdir(dir, { recursive: true });
  const save = async (key: string, data: Buffer, ext: string) => {
    const name = `${createHash("sha1").update(data).digest("hex").slice(0, 12)}.${ext}`;
    await writeFile(join(dir, name), data);
    out.set(key, `${rel}/${name}`);
  };
  for (const [src, node] of want) {
    try {
      let data: Buffer;
      let mime = "";
      if (src.startsWith("data:")) {
        const m = /^data:([^;,]*)(;base64)?,(.*)$/s.exec(src);
        if (!m) continue;
        mime = m[1];
        data = m[2] ? Buffer.from(m[3], "base64") : Buffer.from(decodeURIComponent(m[3]));
      } else if (src.startsWith("file:")) {
        data = await readFile(fileURLToPath(src));
        mime = src.endsWith(".svg") ? "image/svg+xml" : "";
      } else {
        const res = await context.request.get(src, { timeout: 20_000 });
        if (!res.ok()) {
          warnings.push(`image ${src}: HTTP ${res.status()}`);
          continue;
        }
        data = await res.body();
        mime = res.headers()["content-type"] ?? "";
      }
      const kind = kindOf(data);
      if (kind) await save(src, data, kind);
      else {
        const png = await toPng(page, data, mime || (src.endsWith(".svg") ? "image/svg+xml" : "image/png"), node.w, node.h);
        if (png) await save(src, png, "png");
        else warnings.push(`image ${src}: can't decode it`);
      }
    } catch (e) {
      warnings.push(`image ${src}: ${(e as Error).message.split("\n")[0]}`);
    }
  }
  for (const n of rasters) {
    try {
      let png: Buffer | null;
      if (n.svg && "markup" in n.svg) png = await toPng(page, Buffer.from(n.svg.markup), "image/svg+xml", n.w, n.h);
      else png = await page.locator(`[data-h2k="${n.id}"]`).first().screenshot({ animations: "disabled" });
      if (png) await save(`#${n.id}`, png, "png");
    } catch (e) {
      warnings.push(`${n.tag} ${n.name}: can't rasterise it (${(e as Error).message.split("\n")[0]})`);
    }
  }
  return out;
}

// -------------------------------------------------------------- pictures

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/**
 * Cuts areas out of a screenshot, each scaled down to at most `max` pixels
 * on its longer side: the pictures the curation step shows the model.
 */
export async function crops(context: BrowserContext, png: Buffer, rects: (Rect & { max: number })[]): Promise<Buffer[]> {
  if (!rects.length) return [];
  const page = await context.newPage();
  try {
    const out = await page.evaluate(
      async ([src, rects]) => {
        const img = new Image();
        img.src = src;
        await img.decode();
        return rects.map((r) => {
          const x = Math.max(0, Math.floor(r.x));
          const y = Math.max(0, Math.floor(r.y));
          const w = Math.max(1, Math.min(img.naturalWidth - x, Math.ceil(r.w)));
          const h = Math.max(1, Math.min(img.naturalHeight - y, Math.ceil(r.h)));
          const s = Math.min(1, r.max / Math.max(w, h));
          const c = document.createElement("canvas");
          c.width = Math.max(1, Math.round(w * s));
          c.height = Math.max(1, Math.round(h * s));
          c.getContext("2d")!.drawImage(img, x, y, w, h, 0, 0, c.width, c.height);
          return c.toDataURL("image/png").split(",")[1];
        });
      },
      [`data:image/png;base64,${png.toString("base64")}`, rects] as const,
    );
    return out.map((b) => Buffer.from(b, "base64"));
  } finally {
    await page.close();
  }
}

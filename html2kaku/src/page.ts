// The part that runs in the browser. Playwright sends `extractPage` to the
// page as source text, so it must not use anything from outside its own body
// (only `import type`, which is erased).

import type {
  Border,
  BorderSide,
  CssVar,
  Layout,
  PageData,
  Paint,
  RawNode,
  Shadow,
  SvgPath,
  TextStyle,
} from "./ir.ts";

export interface ExtractOptions {
  /** Capture only the first element this CSS selector matches. */
  selector: string | null;
}

export function extractPage(opts: ExtractOptions): PageData {
  const warnings: string[] = [];
  const sx = window.scrollX;
  const sy = window.scrollY;
  const px = (s: string | null | undefined): number => parseFloat(s ?? "") || 0;

  // ---------------------------------------------------------------- colours

  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 1;
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  const colorCache = new Map<string, string | null>();
  const hex2 = (n: number) =>
    Math.round(Math.max(0, Math.min(255, n)))
      .toString(16)
      .padStart(2, "0");
  const alphaOf = (s: string | undefined): number =>
    s === undefined ? 1 : s.endsWith("%") ? parseFloat(s) / 100 : parseFloat(s);
  const pack = (r: number, g: number, b: number, a: number): string =>
    "#" + hex2(r) + hex2(g) + hex2(b) + (a >= 0.999 ? "" : hex2(a * 255));

  /** Any CSS colour as `#rrggbb[aa]`; null for none or fully transparent (unless `keepClear`). */
  function color(c: string | null | undefined, keepClear = false): string | null {
    if (!c) return null;
    c = c.trim();
    if (c === "" || c === "none" || /^(currentcolor|inherit|initial|unset|revert)$/i.test(c)) return null;
    const key = c + (keepClear ? "|k" : "");
    const hit = colorCache.get(key);
    if (hit !== undefined) return hit;
    let out: string | null = null;
    let a = 1;
    const m = /^rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:\s*[,/]\s*([\d.]+%?))?\s*\)$/.exec(c);
    if (m) {
      a = alphaOf(m[4]);
      out = pack(+m[1], +m[2], +m[3], a);
    } else if (c === "transparent") {
      a = 0;
      out = "#00000000";
    } else if (CSS.supports("color", c)) {
      // Other colour spaces (oklch, lab, color()...): a canvas converts to sRGB.
      const am = /\/\s*([\d.]+%?)\s*\)$/.exec(c);
      let opaque = c;
      if (am) {
        a = alphaOf(am[1]);
        opaque = c.replace(/\/\s*[\d.]+%?\s*\)$/, ")");
      }
      ctx.clearRect(0, 0, 1, 1);
      ctx.fillStyle = "#000";
      ctx.fillStyle = opaque;
      ctx.fillRect(0, 0, 1, 1);
      const d = ctx.getImageData(0, 0, 1, 1).data;
      a *= d[3] / 255;
      out = pack(d[0], d[1], d[2], a);
    }
    if (out && a <= 0.001 && !keepClear) out = null;
    colorCache.set(key, out);
    return out;
  }

  function withAlpha(c: string | null, a: number): string | null {
    if (!c || a >= 0.999) return c;
    const base = c.length === 9 ? parseInt(c.slice(7), 16) / 255 : 1;
    const total = base * a;
    if (total <= 0.001) return null;
    return c.slice(0, 7) + (total >= 0.999 ? "" : hex2(total * 255));
  }

  /** Split at commas that aren't inside parentheses. */
  function splitTop(s: string): string[] {
    const out: string[] = [];
    let depth = 0;
    let start = 0;
    for (let i = 0; i < s.length; i++) {
      const ch = s[i];
      if (ch === "(") depth++;
      else if (ch === ")") depth--;
      else if (ch === "," && depth === 0) {
        out.push(s.slice(start, i).trim());
        start = i + 1;
      }
    }
    out.push(s.slice(start).trim());
    return out.filter((p) => p !== "");
  }

  const COLOR_RE = /^((?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color|color-mix)\(.*?\)|#[0-9a-f]{3,8}\b|[a-z]+\b)/i;

  function stopColor(part: string): string | null | undefined {
    const m = COLOR_RE.exec(part.trim());
    if (!m || !CSS.supports("color", m[1])) return undefined; // not a stop
    return color(m[1], true);
  }

  function angleOf(s: string): number | null {
    const m = /^(-?[\d.]+)(deg|turn|rad|grad)$/.exec(s);
    if (m) {
      const v = parseFloat(m[1]);
      return m[2] === "deg" ? v : m[2] === "turn" ? v * 360 : m[2] === "rad" ? (v * 180) / Math.PI : v * 0.9;
    }
    const to = /^to\s+(.*)$/.exec(s);
    if (!to) return null;
    const dir = to[1].replace(/\s+in\s+.*$/, "").trim().split(/\s+/).sort().join(" ");
    const table: Record<string, number> = {
      top: 0, right: 90, bottom: 180, left: 270,
      "right top": 45, "bottom right": 135, "bottom left": 225, "left top": 315,
    };
    return table[dir] ?? 180;
  }

  function gradientStops(parts: string[]): string[] {
    const stops: string[] = [];
    for (const p of parts) {
      const c = stopColor(p);
      if (c) stops.push(c);
    }
    // CSS fades to `transparent` in premultiplied colour; elsewhere a clear stop
    // would bring in its own RGB (grey bands), so it takes its neighbour's.
    const clear = (c: string) => c.length === 9 && c.endsWith("00");
    return stops.map((c, i) => {
      if (!clear(c)) return c;
      const near = stops.slice(i + 1).find((o) => !clear(o)) ?? [...stops.slice(0, i)].reverse().find((o) => !clear(o));
      return near ? near.slice(0, 7) + "00" : c;
    });
  }

  function parseBgLayer(layer: string): Paint | null {
    let m = /^url\(\s*["']?(.*?)["']?\s*\)$/s.exec(layer);
    if (m) return { type: "image", src: new URL(m[1], document.baseURI).href };
    m = /^(?:repeating-)?linear-gradient\((.*)\)$/s.exec(layer);
    if (m) {
      const parts = splitTop(m[1]);
      let angle = 180;
      if (parts.length && stopColor(parts[0]) === undefined) {
        const a = angleOf(parts[0].replace(/\s+in\s+\S+(\s+\S+)?$/, "").trim());
        if (a !== null) angle = a;
        parts.shift();
      }
      const stops = gradientStops(parts);
      if (!stops.length) return null;
      if (stops.length === 1) return { type: "color", color: stops[0] };
      return { type: "linear", angle: Math.round(angle * 100) / 100, stops };
    }
    m = /^(?:repeating-)?radial-gradient\((.*)\)$/s.exec(layer);
    if (m) {
      const parts = splitTop(m[1]);
      if (parts.length && stopColor(parts[0]) === undefined) parts.shift();
      const stops = gradientStops(parts);
      if (!stops.length) return null;
      if (stops.length === 1) return { type: "color", color: stops[0] };
      return { type: "radial", stops };
    }
    return null;
  }

  function parseShadows(v: string, current: string): Shadow[] {
    if (!v || v === "none") return [];
    const out: Shadow[] = [];
    for (const part of splitTop(v)) {
      let s = part;
      const inset = /\binset\b/.test(s);
      s = s.replace(/\binset\b/, "").trim();
      const cm = /((?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\([^)]*\)|#[0-9a-f]{3,8}\b)/i.exec(s);
      const c = cm ? color(cm[1]) : color(current);
      if (!c) continue;
      const nums = (cm ? s.replace(cm[1], "") : s).trim().split(/\s+/).map(px);
      out.push({ x: nums[0] ?? 0, y: nums[1] ?? 0, blur: nums[2] ?? 0, spread: nums[3] ?? 0, color: c, inset });
    }
    return out;
  }

  // ------------------------------------------------------------------ names

  const UTILITY =
    /[:[\]/!.]|^-?(p|px|py|pt|pb|pl|pr|ps|pe|m|mx|my|mt|mb|ml|mr|ms|me|w|h|min-w|min-h|max-w|max-h|size|gap|gap-x|gap-y|space-x|space-y|flex|grid|grid-cols|grid-rows|col|col-span|row|row-span|items|justify|content|self|place|text|font|leading|tracking|bg|from|via|to|border|rounded|shadow|ring|outline|opacity|z|top|left|right|bottom|inset|overflow|object|aspect|cursor|select|transition|duration|ease|delay|animate|transform|translate|scale|rotate|skew|origin|fill|stroke|sr|block|inline|inline-block|inline-flex|hidden|static|fixed|absolute|relative|sticky|truncate|underline|uppercase|lowercase|capitalize|italic|antialiased|whitespace|break|list|divide|order|basis|grow|shrink|decoration|align|visible|invisible|pointer-events|backdrop|blur|drop-shadow|line-clamp|tabular-nums|d|g|fs|fw|lh|mw|mh|vw|vh)(-|$)/;

  function meaningfulClasses(el: Element): string[] {
    const out: string[] = [];
    for (const c of Array.from(el.classList)) {
      const mod = /^[A-Za-z][\w-]*?_([A-Za-z][\w-]*?)__[\w-]{4,}$/.exec(c); // CSS modules
      if (mod) {
        out.push(mod[1]);
        continue;
      }
      if (/^(css|sc|jsx|svelte|astro|emotion|chakra|data-v)-/.test(c)) continue;
      if (/^[a-z]{0,3}-?[0-9a-f]{5,}$/i.test(c) || /\d{3,}/.test(c)) continue;
      if (UTILITY.test(c)) continue;
      out.push(c);
    }
    return out;
  }

  const slug = (s: string): string =>
    s.trim().replace(/[^A-Za-z0-9_-]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 40);

  function nameOf(el: Element, classes: string[]): string {
    const tag = el.tagName.toLowerCase();
    const generated = /_R_|^(radix|base-ui|headlessui|react-aria|mui|mantine|chakra|ember|ext-gen)-|\d{3,}|[0-9a-f]{8}/i.test(el.id);
    if (el.id && !generated && /^[A-Za-z][\w-]*$/.test(el.id) && el.id.length <= 40) return el.id;
    if (classes.length) {
      const s = slug(classes[0]);
      if (s) return s;
    }
    const aria = el.getAttribute("aria-label");
    if (aria && aria.length <= 30) {
      const s = slug(aria);
      if (s) return s;
    }
    return tag;
  }

  let next: number = (window as unknown as { __h2kNext?: number }).__h2kNext ?? 0;
  function idOf(el: Element): string {
    let id = el.getAttribute("data-h2k");
    if (!id) {
      id = "n" + next++;
      el.setAttribute("data-h2k", id);
    }
    return id;
  }

  // ------------------------------------------------------------------ boxes

  function boxOf(cs: CSSStyleDeclaration, w: number, h: number) {
    const fills: Paint[] = [];
    const clipText = cs.getPropertyValue("-webkit-background-clip") === "text" || cs.backgroundClip === "text";
    const bg = color(cs.backgroundColor);
    if (bg) fills.push({ type: "color", color: bg });
    if (cs.backgroundImage && cs.backgroundImage !== "none") {
      for (const layer of splitTop(cs.backgroundImage).reverse()) {
        const p = parseBgLayer(layer);
        if (p) fills.push(p);
      }
    }
    const sides = (["top", "right", "bottom", "left"] as const).map((side) => ({
      side,
      width: px(cs.getPropertyValue(`border-${side}-width`)),
      style: cs.getPropertyValue(`border-${side}-style`),
      color: color(cs.getPropertyValue(`border-${side}-color`)),
    }));
    const vis = sides.filter((b) => b.width > 0 && b.style !== "none" && b.style !== "hidden" && b.color);
    const dashOf = (s: string): Border["dash"] => (s === "dashed" ? "dashed" : s === "dotted" ? "dotted" : "solid");
    let border: Border | null = null;
    const sideList: BorderSide[] = [];
    if (
      vis.length === 4 &&
      vis.every((b) => b.width === vis[0].width && b.color === vis[0].color && b.style === vis[0].style)
    ) {
      border = { color: vis[0].color!, width: vis[0].width, dash: dashOf(vis[0].style) };
    } else {
      for (const b of vis) sideList.push({ side: b.side, color: b.color!, width: b.width, dash: dashOf(b.style) });
    }
    const radii = (["top-left", "top-right", "bottom-right", "bottom-left"] as const).map((c) => {
      const first = cs.getPropertyValue(`border-${c}-radius`).split(" ")[0];
      // Kept as written (9999px pills stay 9999, to match a radius token); kaku clamps it as CSS does.
      const v = first.endsWith("%") ? (Math.min(w, h) * parseFloat(first)) / 100 : px(first);
      return Math.round(v * 100) / 100;
    }) as [number, number, number, number];
    const blur = /blur\(([\d.]+)px\)/.exec(cs.filter);
    return {
      fills: clipText ? [] : fills,
      border,
      sides: sideList,
      radius: radii.some((r) => r > 0) ? radii : null,
      shadows: parseShadows(cs.boxShadow, cs.color),
      blur: blur ? parseFloat(blur[1]) : 0,
    };
  }

  function layoutOf(cs: CSSStyleDeclaration): Layout {
    return {
      display: cs.display,
      direction: cs.flexDirection.startsWith("column") ? "column" : "row",
      inset: [
        px(cs.borderTopWidth) + px(cs.paddingTop),
        px(cs.borderRightWidth) + px(cs.paddingRight),
        px(cs.borderBottomWidth) + px(cs.paddingBottom),
        px(cs.borderLeftWidth) + px(cs.paddingLeft),
      ],
      gap: [px(cs.rowGap), px(cs.columnGap)],
      alignItems: cs.alignItems,
      justifyContent: cs.justifyContent,
      wrap: cs.flexWrap === "wrap",
    };
  }

  // ------------------------------------------------------------------ texts

  function textStyle(cs: CSSStyleDeclaration): TextStyle {
    const ta = cs.textAlign;
    const rtl = cs.direction === "rtl";
    const align: TextStyle["align"] =
      ta === "center" || ta === "-webkit-center"
        ? "center"
        : ta === "justify"
          ? "justify"
          : ta === "right" || (ta === "end" && !rtl) || (ta === "start" && rtl)
            ? "right"
            : "left";
    const deco = cs.textDecorationLine;
    const tt = cs.textTransform;
    let c = color(cs.color);
    const clipText = cs.getPropertyValue("-webkit-background-clip") === "text" || cs.backgroundClip === "text";
    if (clipText || cs.getPropertyValue("-webkit-text-fill-color") !== cs.color) {
      const fill = color(cs.getPropertyValue("-webkit-text-fill-color"));
      if (fill) c = fill;
      else if (clipText) {
        const p = cs.backgroundImage !== "none" ? parseBgLayer(splitTop(cs.backgroundImage)[0]) : null;
        c = p && p.type !== "image" ? (p.type === "color" ? p.color : p.stops[0]) : color(cs.backgroundColor) ?? c;
      }
    }
    return {
      family: cs.fontFamily,
      size: px(cs.fontSize),
      weight: parseFloat(cs.fontWeight) || 400,
      lineHeight: cs.lineHeight === "normal" ? NaN : px(cs.lineHeight),
      letterSpacing: cs.letterSpacing === "normal" ? 0 : px(cs.letterSpacing),
      align,
      italic: cs.fontStyle !== "normal",
      underline: deco.includes("underline"),
      strike: deco.includes("line-through"),
      transform: tt === "uppercase" ? "upper" : tt === "lowercase" ? "lower" : tt === "capitalize" ? "capitalize" : "none",
      color: c,
    };
  }

  const REPLACED = new Set([
    "img", "svg", "input", "button", "select", "textarea", "video", "canvas", "iframe", "picture", "object", "embed", "audio",
  ]);

  function hasBox(cs: CSSStyleDeclaration): boolean {
    return !!color(cs.backgroundColor) || cs.backgroundImage !== "none" || px(cs.borderTopWidth) > 0 || cs.boxShadow !== "none";
  }

  /** An inline element made only of text and other such elements: part of a text run. */
  function isInlineText(el: Element): boolean {
    if (REPLACED.has(el.tagName.toLowerCase()) || el.shadowRoot) return false;
    const cs = getComputedStyle(el);
    if (cs.display !== "inline") return false;
    if (cs.position === "absolute" || cs.position === "fixed") return false;
    for (const c of Array.from(el.children)) {
      if (c.tagName === "BR") continue;
      if (getComputedStyle(c).display === "none") continue;
      if (!isInlineText(c)) return false;
    }
    return true;
  }

  /** The children to walk, with open shadow roots and slots flattened. */
  function composedChildren(el: Element): Node[] {
    if (el.shadowRoot) return Array.from(el.shadowRoot.childNodes);
    if (el.tagName === "SLOT") {
      const assigned = (el as HTMLSlotElement).assignedNodes({ flatten: true });
      return assigned.length ? assigned : Array.from(el.childNodes);
    }
    return Array.from(el.childNodes);
  }

  function runText(nodes: Node[], baseWeight: number, ws: string): string {
    const pre = ws.startsWith("pre") || ws === "break-spaces";
    let s = "";
    const walk = (n: Node, bold: boolean) => {
      if (n.nodeType === Node.TEXT_NODE) {
        const t = (n as Text).data;
        s += pre ? t : t.replace(/[ \t\n\r\f]+/g, " ");
        return;
      }
      if (n.nodeType !== Node.ELEMENT_NODE) return;
      const e = n as Element;
      if (e.tagName === "BR") {
        s += "\n";
        return;
      }
      const ecs = getComputedStyle(e);
      if (ecs.display === "none") return;
      const b = !bold && (parseFloat(ecs.fontWeight) || 400) >= 600 && baseWeight < 600;
      if (b) s += "\u0001";
      for (const c of composedChildren(e)) walk(c, bold || b);
      if (b) s += "\u0002";
    };
    for (const n of nodes) walk(n, false);
    s = s.replace(/[\uE000-\uF8FF]/g, ""); // stray icon-font glyphs would come out as boxes
    if (!pre) s = s.replace(/ {2,}/g, " ").replace(/ *\n */g, "\n").trim();
    s = s
      .replace(/\u0001(\s+)/g, "$1\u0001")
      .replace(/(\s+)\u0002/g, "\u0002$1")
      .replace(/\u0001\u0002/g, "")
      .replace(/\*\*/g, "* *")
      .replace(/[\u0001\u0002]/g, "**");
    return s;
  }

  /** The line boxes of the text in a run (whitespace-only text left out). */
  function textRects(nodes: Node[]): DOMRect[] {
    const out: DOMRect[] = [];
    const range = document.createRange();
    const walk = (n: Node) => {
      if (n.nodeType === Node.TEXT_NODE) {
        if (!(n as Text).data.trim()) return;
        range.selectNodeContents(n);
        for (const r of Array.from(range.getClientRects())) if (r.width > 0.5 && r.height > 0.5) out.push(r);
        return;
      }
      if (n.nodeType === Node.ELEMENT_NODE) for (const c of composedChildren(n as Element)) walk(c);
    };
    nodes.forEach(walk);
    return out;
  }

  /** Background rectangles of inline elements in a run (<mark>, <code>, inline badges). */
  function runDecorations(nodes: Node[], baseId: string): RawNode[] {
    const out: RawNode[] = [];
    let k = 0;
    const walk = (n: Node) => {
      if (n.nodeType !== Node.ELEMENT_NODE) return;
      const e = n as Element;
      const cs = getComputedStyle(e);
      if (cs.display === "none") return;
      if (hasBox(cs) && cs.visibility === "visible") {
        for (const r of Array.from(e.getClientRects())) {
          if (r.width < 1 || r.height < 1) continue;
          const b = boxOf(cs, r.width, r.height);
          out.push({
            ...blank(`${baseId}.d${k++}`, e.tagName.toLowerCase(), slug(nameOf(e, meaningfulClasses(e))) || "mark", meaningfulClasses(e)),
            kind: "box",
            x: r.left + sx,
            y: r.top + sy,
            w: r.width,
            h: r.height,
            ...b,
          });
        }
      }
      for (const c of composedChildren(e)) walk(c);
    };
    nodes.forEach(walk);
    return out;
  }

  /** Icon-font glyphs: private-use characters, or text in an icon font (ligature icons). */
  function isIcon(content: string, family: string): boolean {
    if (/^[\s\uE000-\uF8FF\u{F0000}-\u{FFFFD}]+$/u.test(content) && content.trim()) return true;
    return /icon|awesome|material symbols|glyph|fontello|ionicons|feather|remixicon|dashicons|lucide|phosphor/i.test(family.split(",")[0]);
  }

  /** Draws text with the page's font into a PNG (data URL), for icon fonts kaku won't have. */
  function glyphPng(content: string, cs: CSSStyleDeclaration, w: number, h: number): string | null {
    const scale = 2;
    const c = document.createElement("canvas");
    c.width = Math.max(1, Math.ceil(w * scale));
    c.height = Math.max(1, Math.ceil(h * scale));
    const g = c.getContext("2d");
    if (!g) return null;
    g.scale(scale, scale);
    g.font = `${cs.fontStyle} ${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
    g.fillStyle = cs.color;
    if ("letterSpacing" in g) (g as CanvasRenderingContext2D & { letterSpacing: string }).letterSpacing = cs.letterSpacing === "normal" ? "0px" : cs.letterSpacing;
    const m = g.measureText(content);
    // The range's box is the font's content area: its top is the font ascent above the baseline.
    g.fillText(content.trim(), 0, m.fontBoundingBoxAscent + (h - m.fontBoundingBoxAscent - m.fontBoundingBoxDescent) / 2);
    return c.toDataURL("image/png");
  }

  const BLOCKISH = /^(block|list-item|flow-root|inline-block|table-cell|table-caption)$/;

  /** The inline element all of a run's text is in (a link that is a whole line), if there is one. */
  function soleElement(nodes: Node[]): Element | null {
    const texty = nodes.filter((n) => (n.textContent ?? "").trim());
    if (texty.length !== 1 || texty[0].nodeType !== Node.ELEMENT_NODE) return null;
    let e = texty[0] as Element;
    for (;;) {
      const inner = Array.from(e.childNodes).filter((n) => (n.textContent ?? "").trim());
      if (inner.length !== 1 || inner[0].nodeType !== Node.ELEMENT_NODE) return e;
      e = inner[0] as Element;
    }
  }

  function textNode(parent: Element, pcs: CSSStyleDeclaration, nodes: Node[], id: string, name: string): RawNode | null {
    if (pcs.visibility !== "visible") return null;
    const sole = soleElement(nodes);
    const style = textStyle(sole ? getComputedStyle(sole) : pcs);
    if (!style.color) return null;
    const raw = nodes.map((n) => n.textContent ?? "").join("");
    const icon = isIcon(raw, pcs.fontFamily);
    const content = icon ? raw.trim() : runText(nodes, style.weight, pcs.whiteSpace);
    if (!content.replace(/\*\*/g, "").trim()) return null;
    const rects = textRects(nodes);
    if (!rects.length) return null;
    rects.sort((a, b) => a.top - b.top || a.left - b.left);
    // Group the rectangles into lines.
    const lines: DOMRect[][] = [];
    for (const r of rects) {
      const line = lines[lines.length - 1];
      if (line && r.top < line[0].top + line[0].height * 0.5) line.push(r);
      else lines.push([r]);
    }
    const first = lines[0];
    const fTop = Math.min(...first.map((r) => r.top));
    const fBottom = Math.max(...first.map((r) => r.bottom));
    const contentH = fBottom - fTop;
    const lh = Number.isNaN(style.lineHeight) ? contentH : style.lineHeight;
    style.lineHeight = lh;
    const top = fTop - (lh - contentH) / 2;
    const left = Math.min(...rects.map((r) => r.left));
    const right = Math.max(...rects.map((r) => r.right));
    if (icon) {
      const top = Math.min(...rects.map((r) => r.top));
      const bottom = Math.max(...rects.map((r) => r.bottom));
      const src = glyphPng(content, pcs, right - left, bottom - top);
      if (src) {
        return {
          ...blank(id, parent.tagName.toLowerCase(), name === "text" ? "icon" : name, []),
          kind: "image",
          x: left + sx,
          y: top + sy,
          w: right - left,
          h: bottom - top,
          image: { src, fit: "stretch" },
        };
      }
    }
    let x = left;
    let w = right - left;
    let wrapWidth = 0;
    const balanced = /balance|pretty/.test(pcs.getPropertyValue("text-wrap") + pcs.getPropertyValue("text-wrap-style"));
    if (lines.length > 1) {
      if (balanced) {
        // Wrapped at its widest line, with some slack for fonts that measure a little wider elsewhere.
        const pr = parent.getBoundingClientRect();
        const room = (parent as HTMLElement).clientWidth - px(pcs.paddingLeft) - px(pcs.paddingRight) || Infinity;
        w = Math.min(room, Math.ceil((right - left) * 1.03) + 1);
        x = style.align === "center" ? (left + right) / 2 - w / 2 : style.align === "right" ? right - w : left;
        x = Math.max(x, pr.left + px(pcs.borderLeftWidth) + px(pcs.paddingLeft));
      } else if (BLOCKISH.test(pcs.display) && !(parent instanceof SVGElement)) {
        const pr = parent.getBoundingClientRect();
        x = pr.left + px(pcs.borderLeftWidth) + px(pcs.paddingLeft);
        w = (parent as HTMLElement).clientWidth - px(pcs.paddingLeft) - px(pcs.paddingRight);
        if (!(w > 0)) {
          x = left;
          w = right - left;
        }
      }
      wrapWidth = w;
    }
    return {
      ...blank(id, parent.tagName.toLowerCase(), name, []),
      kind: "text",
      x: x + sx,
      y: top + sy,
      w,
      h: lh * lines.length,
      text: { content, style, lines: lines.length, wrapWidth },
    };
  }

  // ------------------------------------------------------------------- svgs

  function shapeD(s: Element): string | null {
    const tag = s.tagName.toLowerCase();
    const len = (a: SVGAnimatedLength) => a.baseVal.value;
    if (tag === "path") {
      const css = getComputedStyle(s).getPropertyValue("d");
      const m = /^path\("(.*)"\)$/s.exec(css);
      return m ? m[1] : s.getAttribute("d");
    }
    if (tag === "rect") {
      const r = s as SVGRectElement;
      const x = len(r.x), y = len(r.y), w = len(r.width), h = len(r.height);
      if (w <= 0 || h <= 0) return null;
      let rx = r.rx.baseVal.value, ry = r.ry.baseVal.value;
      if (!r.hasAttribute("rx") && !getComputedStyle(s).rx.endsWith("px")) rx = ry;
      if (!r.hasAttribute("ry") && !getComputedStyle(s).ry.endsWith("px")) ry = rx;
      rx = Math.min(rx, w / 2);
      ry = Math.min(ry, h / 2);
      if (rx <= 0 || ry <= 0) return `M${x},${y}H${x + w}V${y + h}H${x}Z`;
      return (
        `M${x + rx},${y}H${x + w - rx}A${rx},${ry} 0 0 1 ${x + w},${y + ry}V${y + h - ry}` +
        `A${rx},${ry} 0 0 1 ${x + w - rx},${y + h}H${x + rx}A${rx},${ry} 0 0 1 ${x},${y + h - ry}` +
        `V${y + ry}A${rx},${ry} 0 0 1 ${x + rx},${y}Z`
      );
    }
    if (tag === "circle" || tag === "ellipse") {
      const e = s as SVGCircleElement & SVGEllipseElement;
      const cx = len(e.cx), cy = len(e.cy);
      const rx = tag === "circle" ? len(e.r) : len(e.rx);
      const ry = tag === "circle" ? len(e.r) : len(e.ry);
      if (rx <= 0 || ry <= 0) return null;
      return `M${cx - rx},${cy}A${rx},${ry} 0 1 0 ${cx + rx},${cy}A${rx},${ry} 0 1 0 ${cx - rx},${cy}Z`;
    }
    if (tag === "line") {
      const l = s as SVGLineElement;
      return `M${len(l.x1)},${len(l.y1)}L${len(l.x2)},${len(l.y2)}`;
    }
    if (tag === "polyline" || tag === "polygon") {
      const pts = Array.from((s as SVGPolygonElement).points);
      if (pts.length < 2) return null;
      return "M" + pts.map((p) => `${p.x},${p.y}`).join("L") + (tag === "polygon" ? "Z" : "");
    }
    return null;
  }

  function svgMarkup(svg: SVGSVGElement, w: number, h: number): string {
    const NS = "http://www.w3.org/2000/svg";
    const clone = svg.cloneNode(true) as SVGSVGElement;
    const src = [svg, ...Array.from(svg.querySelectorAll("*"))];
    const dst = [clone, ...Array.from(clone.querySelectorAll("*"))];
    src.forEach((e, i) => {
      const c = getComputedStyle(e);
      const keep = ["fill", "stroke", "stroke-width", "opacity", "fill-opacity", "stroke-opacity", "stroke-linecap", "stroke-linejoin", "fill-rule", "color"];
      dst[i].setAttribute("style", keep.map((k) => `${k}:${c.getPropertyValue(k)}`).join(";") + (c.display === "none" ? ";display:none" : ""));
    });
    clone.setAttribute("xmlns", NS);
    clone.setAttribute("width", String(w));
    clone.setAttribute("height", String(h));
    // <use href="#icon"> points into the page: copy what it points at.
    for (const u of Array.from(clone.querySelectorAll("use"))) {
      const href = u.getAttribute("href") ?? u.getAttribute("xlink:href") ?? "";
      if (!href.startsWith("#")) continue;
      const target = document.getElementById(href.slice(1));
      if (!target) continue;
      const box = document.createElementNS(NS, "svg");
      for (const a of ["x", "y", "width", "height"]) if (u.hasAttribute(a)) box.setAttribute(a, u.getAttribute(a)!);
      if (target.tagName.toLowerCase() === "symbol") {
        if (target.getAttribute("viewBox")) box.setAttribute("viewBox", target.getAttribute("viewBox")!);
        for (const c of Array.from(target.childNodes)) box.appendChild(c.cloneNode(true));
      } else box.appendChild(target.cloneNode(true));
      box.setAttribute("style", u.getAttribute("style") ?? "");
      u.replaceWith(box);
    }
    // Gradients and clip paths defined elsewhere in the page.
    const defs = document.createElementNS(NS, "defs");
    const text = new XMLSerializer().serializeToString(clone);
    for (const m of text.matchAll(/url\(\s*["']?#([^"')]+)["']?\s*\)/g)) {
      if (clone.querySelector(`[id="${CSS.escape(m[1])}"]`)) continue;
      const el = document.getElementById(m[1]);
      if (el) defs.appendChild(el.cloneNode(true));
    }
    if (defs.childNodes.length) clone.insertBefore(defs, clone.firstChild);
    return new XMLSerializer().serializeToString(clone);
  }

  function svgNode(svg: SVGSVGElement, base: RawNode): RawNode {
    const shapes = Array.from(svg.querySelectorAll("path,rect,circle,ellipse,line,polyline,polygon")).filter(
      (s) => !s.closest("defs,clipPath,mask,symbol,pattern,marker"),
    );
    const complex =
      svg.querySelector("use,image,text,foreignObject,pattern,mask,filter,linearGradient,radialGradient") ||
      svg.querySelector("[clip-path],[mask],[filter]");
    if (!complex && shapes.length > 0 && shapes.length <= 300) {
      const paths: SvgPath[] = [];
      let ok = true;
      for (const s of shapes) {
        const scs = getComputedStyle(s);
        if (scs.display === "none" || scs.visibility !== "visible") continue;
        if (scs.fill.startsWith("url(") || scs.stroke.startsWith("url(")) {
          ok = false;
          break;
        }
        const d = shapeD(s);
        const m = (s as SVGGraphicsElement).getScreenCTM();
        if (!d || !m) continue;
        let opacity = 1;
        for (let e: Element | null = s; e && e !== svg; e = e.parentElement) opacity *= parseFloat(getComputedStyle(e).opacity);
        const fill = scs.fill === "none" ? null : withAlpha(color(scs.fill), parseFloat(scs.fillOpacity));
        const stroke = scs.stroke === "none" ? null : withAlpha(color(scs.stroke), parseFloat(scs.strokeOpacity));
        if (!fill && !stroke) continue;
        paths.push({
          d,
          m: [m.a, m.b, m.c, m.d, m.e + sx, m.f + sy],
          fill,
          stroke,
          strokeWidth: px(scs.strokeWidth),
          cap: (scs.strokeLinecap as SvgPath["cap"]) || "butt",
          opacity,
        });
      }
      if (ok) return { ...base, kind: "svg", svg: { paths } };
    }
    return { ...base, kind: "svg", svg: { markup: svgMarkup(svg, base.w, base.h) } };
  }

  // ------------------------------------------------------------------- tree

  function blank(id: string, tag: string, name: string, classes: string[]): RawNode {
    return {
      id, tag, name, classes, kind: "box", x: 0, y: 0, w: 0, h: 0, opacity: 1,
      fills: [], border: null, sides: [], radius: null, shadows: [], blur: 0, clip: false, layout: null, children: [],
    };
  }

  const SKIP = new Set(["script", "style", "noscript", "template", "head", "meta", "link", "title", "base"]);
  const LANDMARK = new Set(["header", "nav", "main", "footer", "section", "article", "aside", "form", "ul", "ol", "table", "button", "a", "dialog", "li"]);

  /** Visually hidden (the sr-only pattern). */
  function srOnly(cs: CSSStyleDeclaration, r: DOMRect): boolean {
    if (r.width <= 1 && r.height <= 1 && cs.overflow !== "visible") return true;
    if (/rect\(0(px)?,? 0(px)?,? 0(px)?,? 0(px)?\)/.test(cs.clip)) return true;
    return cs.clipPath === "inset(50%)";
  }

  /** Paint order among siblings (a simplified CSS stacking order). */
  function zKey(cs: CSSStyleDeclaration): number {
    if (cs.position === "static") return 0;
    const z = parseInt(cs.zIndex, 10);
    if (Number.isNaN(z) || z === 0) return 1;
    return z < 0 ? -1e6 + z : 1 + z;
  }

  function formText(el: Element, cs: CSSStyleDeclaration, r: DOMRect): RawNode | null {
    const tag = el.tagName.toLowerCase();
    let value = "";
    let ph = false;
    if (tag === "select") value = (el as HTMLSelectElement).selectedOptions[0]?.text ?? "";
    else {
      const input = el as HTMLInputElement;
      if (["checkbox", "radio", "range", "color", "file", "hidden", "image"].includes(input.type)) return null;
      value = input.value;
      if (!value && input.placeholder) {
        value = input.placeholder;
        ph = true;
      }
    }
    value = value.replace(/\s+/g, " ").trim();
    if (!value) return null;
    const style = textStyle(cs);
    if (ph) style.color = color(getComputedStyle(el, "::placeholder").color) ?? style.color;
    const size = style.size;
    const lh = Number.isNaN(style.lineHeight) ? size * 1.2 : style.lineHeight;
    style.lineHeight = lh;
    const left = r.left + px(cs.borderLeftWidth) + px(cs.paddingLeft);
    const inner = r.width - px(cs.borderLeftWidth) - px(cs.paddingLeft) - px(cs.borderRightWidth) - px(cs.paddingRight);
    const top = tag === "textarea" ? r.top + px(cs.borderTopWidth) + px(cs.paddingTop) : r.top + r.height / 2 - lh / 2;
    const isButton = ["submit", "button", "reset"].includes((el as HTMLInputElement).type);
    if (isButton) style.align = "center";
    return {
      ...blank(idOf(el) + ".t0", tag, ph ? "placeholder" : "value", []),
      kind: "text",
      x: left + sx,
      y: top + sy,
      w: inner,
      h: lh,
      text: { content: value.replace(/\*\*/g, "* *"), style, lines: 1, wrapWidth: style.align === "left" && tag !== "textarea" ? 0 : inner },
    };
  }

  function contentOf(el: Element, cs: CSSStyleDeclaration, parentName: string): RawNode[] {
    const id = idOf(el);
    const out: { n: RawNode; k: number }[] = [];
    let run: Node[] = [];
    let runs = 0;
    const kids = composedChildren(el);
    const onlyText = kids.every(
      (c) =>
        c.nodeType !== Node.ELEMENT_NODE ||
        (c as Element).tagName === "BR" ||
        (isInlineText(c as Element) && !isIcon(c.textContent ?? "", getComputedStyle(c as Element).fontFamily)),
    );
    const flush = () => {
      if (!run.length) return;
      const tid = `${id}.t${runs++}`;
      for (const d of runDecorations(run, tid)) out.push({ n: d, k: 0 });
      const t = textNode(el, cs, run, tid, onlyText ? parentName : "text");
      if (t) out.push({ n: t, k: 0 });
      run = [];
    };
    for (const child of kids) {
      if (child.nodeType === Node.TEXT_NODE) {
        run.push(child);
        continue;
      }
      if (child.nodeType !== Node.ELEMENT_NODE) continue;
      const c = child as Element;
      // An icon-font glyph inside a line of text is drawn on its own, as an image.
      const icon = isInlineText(c) && isIcon(c.textContent ?? "", getComputedStyle(c).fontFamily);
      if (c.tagName === "BR" || (isInlineText(c) && !icon)) {
        run.push(c);
        continue;
      }
      flush();
      if (SKIP.has(c.tagName.toLowerCase())) continue;
      const k = zKey(getComputedStyle(c));
      for (const n of visit(c)) out.push({ n, k });
    }
    flush();
    return out
      .map((o, i) => ({ ...o, i }))
      .sort((a, b) => a.k - b.k || a.i - b.i)
      .map((o) => o.n);
  }

  function visit(el: Element): RawNode[] {
    const tag = el.tagName.toLowerCase();
    if (SKIP.has(tag) || el.hasAttribute("data-h2k-skip")) return [];
    const cs = getComputedStyle(el);
    if (cs.display === "none") return [];
    if (cs.display === "contents") return contentOf(el, cs, nameOf(el, meaningfulClasses(el)));
    const opacity = parseFloat(cs.opacity);
    if (opacity < 0.01) return [];
    const r = el.getBoundingClientRect();
    if (srOnly(cs, r)) return [];
    const classes = meaningfulClasses(el);
    const base: RawNode = {
      ...blank(idOf(el), tag, nameOf(el, classes), classes),
      x: r.left + sx,
      y: r.top + sy,
      w: r.width,
      h: r.height,
      opacity,
    };
    const visible = cs.visibility === "visible";
    const sized = r.width >= 0.5 && r.height >= 0.5;
    if (tag === "svg") return visible && sized ? [svgNode(el as SVGSVGElement, base)] : [];
    if (tag === "img") {
      const img = el as HTMLImageElement;
      const src = img.currentSrc || img.src;
      if (!visible || !sized || !src) return [];
      const b = boxOf(cs, r.width, r.height);
      let { x, y, w, h } = base;
      let fit: "cover" | "stretch" = "cover";
      const nw = img.naturalWidth;
      const nh = img.naturalHeight;
      const of = cs.objectFit;
      if (of === "fill" || !nw || !nh) fit = "stretch";
      else if (of === "contain" || of === "scale-down") {
        let s = Math.min(w / nw, h / nh);
        if (of === "scale-down") s = Math.min(1, s);
        x += (w - nw * s) / 2;
        y += (h - nh * s) / 2;
        w = nw * s;
        h = nh * s;
        fit = "stretch";
      }
      return [{ ...base, ...b, fills: [], x, y, w, h, kind: "image", image: { src, fit } }];
    }
    if (["canvas", "video", "iframe", "object", "embed"].includes(tag)) {
      return visible && sized ? [{ ...base, kind: "image", image: { raster: true } }] : [];
    }
    const box = visible ? boxOf(cs, r.width, r.height) : null;
    if (box) Object.assign(base, box);
    const drawn = !!box && (box.fills.length > 0 || !!box.border || box.sides.length > 0 || box.shadows.length > 0);
    const clip = /hidden|clip|auto|scroll/.test(cs.overflowX + " " + cs.overflowY);
    const children: RawNode[] =
      tag === "input" || tag === "select" || tag === "textarea"
        ? [formText(el, cs, r)].filter((n): n is RawNode => !!n)
        : contentOf(el, cs, base.name);
    if (!sized) return clip ? [] : children;
    if (!drawn && opacity >= 0.99) {
      if (children.length === 0) return [];
      if (children.length === 1 && !LANDMARK.has(tag) && !(clip && overflows(children[0], base))) return children;
    }
    // A box's only text is its label.
    if (drawn && children.length === 1 && children[0].kind === "text" && children[0].name === base.name) {
      children[0].name = "label";
    }
    return [{ ...base, kind: "box", clip, layout: layoutOf(cs), children }];
  }

  function overflows(n: RawNode, box: RawNode): boolean {
    return n.x < box.x - 0.5 || n.y < box.y - 0.5 || n.x + n.w > box.x + box.w + 0.5 || n.y + n.h > box.y + box.h + 0.5;
  }

  // ------------------------------------------------------------- variables

  function readVars(): CssVar[] {
    const de = document.documentElement;
    const body = document.body;
    const names = new Set<string>();
    const raw = new Map<string, string>();
    const bcs = getComputedStyle(body);
    for (let i = 0; i < bcs.length; i++) if (bcs[i].startsWith("--")) names.add(bcs[i]);
    const walk = (rules: CSSRuleList) => {
      for (const r of Array.from(rules)) {
        if (r instanceof CSSStyleRule) {
          let applies = false;
          try {
            applies = de.matches(r.selectorText) || body.matches(r.selectorText);
          } catch {
            applies = false;
          }
          if (applies) {
            for (let i = 0; i < r.style.length; i++) {
              const p = r.style[i];
              if (p.startsWith("--")) {
                names.add(p);
                raw.set(p, r.style.getPropertyValue(p).trim());
              }
            }
          }
          if (r.cssRules?.length) walk(r.cssRules);
        } else if (r instanceof CSSMediaRule) {
          if (matchMedia(r.media.mediaText).matches) walk(r.cssRules);
        } else if (r instanceof CSSSupportsRule) {
          if (CSS.supports(r.conditionText)) walk(r.cssRules);
        } else if ("cssRules" in r && (r as CSSGroupingRule).cssRules) {
          walk((r as CSSGroupingRule).cssRules);
        }
      }
    };
    const sheets = [...Array.from(document.styleSheets), ...Array.from(document.adoptedStyleSheets ?? [])];
    for (const sheet of sheets) {
      try {
        walk(sheet.cssRules);
      } catch {
        // Font services' sheets only hold @font-face rules.
        if (!/fonts\.googleapis\.com|use\.typekit\.net|fonts\.bunny\.net|fast\.fonts\.net/.test(sheet.href ?? "")) {
          warnings.push(`can't read stylesheet ${sheet.href ?? "(inline)"} (cross-origin): variables declared there keep their values, not their aliases`);
        }
      }
    }
    const probe = document.createElement("div");
    probe.style.cssText = "position:absolute;visibility:hidden;pointer-events:none;width:0;height:0";
    body.appendChild(probe);
    const out: CssVar[] = [];
    for (const p of [...names].sort()) {
      if (/^--(tw|un|wp--preset--duotone)-/.test(p)) continue;
      const v = bcs.getPropertyValue(p).trim();
      if (!v) continue;
      const r = raw.get(p) ?? null;
      let kind: CssVar["kind"];
      let value: string | number;
      if (/^-?[\d.]+$/.test(v)) {
        kind = "number";
        value = parseFloat(v);
      } else if (CSS.supports("color", v) && !/^(inherit|initial|unset|revert|currentcolor)$/i.test(v)) {
        const c = color(v, true);
        if (!c) continue;
        kind = "color";
        value = c;
      } else if (/^-?[\d.]+(deg)?\s+-?[\d.]+%\s+-?[\d.]+%(\s*\/\s*[\d.]+%?)?$/.test(v)) {
        const c = color(`hsl(${v})`, true); // shadcn-style "222 47% 11%"
        if (!c) continue;
        kind = "color";
        value = c;
      } else if (CSS.supports("margin-left", v) && !v.includes("%") && /\d/.test(v)) {
        probe.style.marginLeft = v;
        const n = parseFloat(getComputedStyle(probe).marginLeft);
        if (!Number.isFinite(n)) continue;
        kind = "dimension";
        value = Math.round(n * 100) / 100;
      } else if (/font|family|sans|serif|mono/i.test(p) && CSS.supports("font-family", v)) {
        kind = "font";
        value = v;
      } else continue;
      out.push({ name: p.slice(2), raw: r, kind, value });
    }
    probe.remove();
    return out;
  }

  // ------------------------------------------------------------------- root

  const de = document.documentElement;
  const width = de.clientWidth;
  const height = Math.max(de.scrollHeight, document.body.scrollHeight);
  let root: RawNode;
  if (opts.selector) {
    const el = document.querySelector(opts.selector);
    if (!el) throw new Error(`nothing on the page matches ${opts.selector}`);
    const nodes = visit(el);
    const r = el.getBoundingClientRect();
    if (nodes.length === 1 && nodes[0].kind === "box" && nodes[0].id === idOf(el)) root = nodes[0];
    else {
      root = { ...blank(idOf(el), el.tagName.toLowerCase(), nameOf(el, meaningfulClasses(el)), []), x: r.left + sx, y: r.top + sy, w: r.width, h: r.height, children: nodes };
    }
    root.clip = true;
  } else {
    const body = document.body;
    const bcs = getComputedStyle(body);
    const bg = color(getComputedStyle(de).backgroundColor) ?? color(bcs.backgroundColor) ?? "#ffffff";
    root = {
      ...blank(idOf(body), "body", slug(document.title) || "page", []),
      w: width,
      h: height,
      fills: [{ type: "color", color: bg }],
      clip: true,
      children: contentOf(body, bcs, "body"),
    };
  }
  (window as unknown as { __h2kNext?: number }).__h2kNext = next;

  return { url: location.href, title: document.title, width, height, root, vars: readVars(), warnings };
}

/**
 * Turns ::before and ::after into real elements with the same computed style,
 * so the extractor sees their boxes and text (icons, bullets, decorative
 * bars). `restorePseudo` puts the page back. Content made of strings, attr()
 * and quotes is copied; url() and counters are left as they are.
 */
export function materializePseudo(): number {
  const unescape = (s: string) =>
    s.replace(/\\([0-9a-fA-F]{1,6})\s?/g, (_, h: string) => String.fromCodePoint(parseInt(h, 16))).replace(/\\(.)/g, "$1");
  const parse = (c: string, el: Element): string | null => {
    let out = "";
    let rest = c.trim();
    while (rest) {
      let m = /^"((?:[^"\\]|\\.)*)"\s*/.exec(rest) ?? /^'((?:[^'\\]|\\.)*)'\s*/.exec(rest);
      if (m) out += unescape(m[1]);
      else if ((m = /^attr\(\s*([\w-]+)\s*\)\s*/.exec(rest))) out += el.getAttribute(m[1]) ?? "";
      else if ((m = /^(open-quote|close-quote|no-open-quote|no-close-quote)\s*/.exec(rest))) out += m[1] === "open-quote" ? "\u201c" : m[1] === "close-quote" ? "\u201d" : "";
      else return null;
      rest = rest.slice(m[0].length);
    }
    return out;
  };
  const NO_PSEUDO = /^(img|input|select|textarea|br|hr|svg|video|canvas|iframe|audio|object|embed|option)$/i;
  let k = 0;
  for (const el of Array.from(document.body.querySelectorAll("*"))) {
    if (NO_PSEUDO.test(el.tagName) || (el instanceof SVGElement && el.tagName.toLowerCase() !== "svg")) continue;
    for (const which of ["::before", "::after"] as const) {
      const cs = getComputedStyle(el, which);
      if (!cs.content || cs.content === "none" || cs.content === "normal" || cs.display === "none") continue;
      const text = parse(cs.content, el);
      if (text === null) continue;
      const span = document.createElement("h2k-pseudo");
      let css = "";
      for (let i = 0; i < cs.length; i++) {
        const p = cs[i];
        if (p === "content") continue;
        css += `${p}:${cs.getPropertyValue(p)};`;
      }
      span.style.cssText = css;
      span.textContent = text;
      span.setAttribute("data-h2k", `p${k++}`);
      if (which === "::before") el.insertBefore(span, el.firstChild);
      else el.appendChild(span);
      el.setAttribute(which === "::before" ? "data-h2k-nobefore" : "data-h2k-noafter", "");
    }
  }
  const style = document.createElement("style");
  style.id = "h2k-pseudo-style";
  style.textContent = "[data-h2k-nobefore]::before{content:none!important}[data-h2k-noafter]::after{content:none!important}";
  document.head.appendChild(style);
  return k;
}

export function restorePseudo(): void {
  for (const e of Array.from(document.querySelectorAll("h2k-pseudo"))) e.remove();
  for (const e of Array.from(document.querySelectorAll("[data-h2k-nobefore],[data-h2k-noafter]"))) {
    e.removeAttribute("data-h2k-nobefore");
    e.removeAttribute("data-h2k-noafter");
  }
  document.getElementById("h2k-pseudo-style")?.remove();
}

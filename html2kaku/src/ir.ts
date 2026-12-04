// What the in-page extractor (page.ts) returns: a tree of the boxes, texts,
// images and icons the browser drew, in document coordinates (CSS pixels,
// origin at the top-left of the page). Colours are `#rrggbb` or `#rrggbbaa`.

export type Paint =
  | { type: "color"; color: string }
  | { type: "linear"; angle: number; stops: string[] }
  | { type: "radial"; stops: string[] }
  | { type: "image"; src: string };

export interface Shadow {
  x: number;
  y: number;
  blur: number;
  spread: number;
  color: string;
  inset: boolean;
}

export interface Border {
  color: string;
  width: number;
  dash: "solid" | "dashed" | "dotted";
}

/** One side of a border that isn't the same all round. */
export interface BorderSide extends Border {
  side: "top" | "right" | "bottom" | "left";
}

export interface TextStyle {
  /** The CSS font-family list, as computed. */
  family: string;
  size: number;
  weight: number;
  /** Line height in px. */
  lineHeight: number;
  /** Letter spacing in px. */
  letterSpacing: number;
  align: "left" | "center" | "right" | "justify";
  italic: boolean;
  underline: boolean;
  strike: boolean;
  transform: "none" | "upper" | "lower" | "capitalize";
  color: string | null;
}

export interface SvgPath {
  /** Path data in the shape's own user units. */
  d: string;
  /** User units to document coordinates: [a, b, c, d, e, f]. */
  m: [number, number, number, number, number, number];
  fill: string | null;
  stroke: string | null;
  strokeWidth: number;
  cap: "butt" | "round" | "square";
  opacity: number;
}

export interface Layout {
  display: string;
  direction: "row" | "column";
  /** Border plus padding: top, right, bottom, left. */
  inset: [number, number, number, number];
  gap: [number, number];
  alignItems: string;
  justifyContent: string;
  wrap: boolean;
}

export interface RawNode {
  /** Stable within a capture: `n12`, or `n12.t0` for the first text run of n12. */
  id: string;
  tag: string;
  /** A layer name worked out from the element (aria-label, id, class, tag). */
  name: string;
  /** The element's meaningful classes (utility classes left out). */
  classes: string[];
  kind: "box" | "text" | "image" | "svg";
  x: number;
  y: number;
  w: number;
  h: number;
  opacity: number;
  // box
  fills: Paint[];
  border: Border | null;
  sides: BorderSide[];
  radius: [number, number, number, number] | null;
  shadows: Shadow[];
  blur: number;
  clip: boolean;
  layout: Layout | null;
  children: RawNode[];
  // text
  text?: { content: string; style: TextStyle; lines: number; wrapWidth: number };
  // image: a URL to download, or `raster` for an element to screenshot
  image?: { src: string; fit: "cover" | "stretch" } | { raster: true };
  // svg: paths, or the markup to rasterise when it is too complex
  svg?: { paths: SvgPath[] } | { markup: string };
}

export interface CssVar {
  /** Without the leading `--`. */
  name: string;
  /** The declaration as written (for aliases: `var(--blue-500)`), if found in a readable sheet. */
  raw: string | null;
  kind: "color" | "dimension" | "number" | "font";
  /** `#rrggbb[aa]`, px, a number, or a font-family list. */
  value: string | number;
}

export interface PageData {
  url: string;
  title: string;
  width: number;
  height: number;
  root: RawNode;
  vars: CssVar[];
  warnings: string[];
}

// Colour helpers: parsing `#rrggbb[aa]` and naming a colour for a token
// (`blue-600`, `gray-100`, `black-a10`) when the site has no variable for it.

export function rgba(hex: string): [number, number, number, number] {
  const h = hex.replace("#", "");
  const n = (i: number) => parseInt(h.slice(i, i + 2), 16);
  return [n(0), n(2), n(4), h.length >= 8 ? n(6) / 255 : 1];
}

export function hsl(hex: string): [number, number, number] {
  const [r, g, b] = rgba(hex).map((v, i) => (i < 3 ? v / 255 : v));
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h = max === r ? (g - b) / d + (g < b ? 6 : 0) : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  h *= 60;
  return [h, s, l];
}

const HUES: [number, string][] = [
  [12, "red"], [35, "orange"], [48, "amber"], [62, "yellow"], [85, "lime"], [150, "green"], [175, "teal"],
  [195, "cyan"], [215, "sky"], [240, "blue"], [255, "indigo"], [275, "violet"], [295, "purple"], [325, "fuchsia"], [345, "pink"], [360, "red"],
];

/** Steps by perceptual lightness (OKLab L), roughly where Tailwind's palettes put them. */
const STEPS: [number, number][] = [
  [0.97, 50], [0.94, 100], [0.895, 200], [0.79, 300], [0.63, 400], [0.5, 500], [0.41, 600], [0.325, 700], [0.245, 800], [0.17, 900], [0, 950],
];

/** OKLab lightness, 0..1. */
export function oklabL(hex: string): number {
  const lin = (v: number) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  const [r, g, b] = rgba(hex).slice(0, 3).map(lin);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
}

/** A readable name for a colour, in the style of Tailwind's palette. */
export function colorName(hex: string): string {
  const [r, g, b, a] = rgba(hex);
  const [h] = hsl(hex);
  const L = oklabL(hex);
  const chroma = (Math.max(r, g, b) - Math.min(r, g, b)) / 255;
  let base: string;
  if (L >= 0.995) base = "white";
  else if (L <= 0.02) base = "black";
  else {
    const family = chroma < 0.1 ? "gray" : HUES.find(([max]) => h < max)![1];
    const step = STEPS.find(([min]) => L >= min)![1];
    base = `${family}-${step}`;
  }
  return a < 1 ? `${base}-a${Math.round(a * 100)}` : base;
}

/** `#RRGGBB` or `#RRGGBBAA`, upper case, as kaku writes colours. */
export function kakuHex(hex: string): string {
  return hex.toUpperCase();
}

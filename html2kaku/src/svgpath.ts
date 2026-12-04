// SVG path data: parse it, make every segment an absolute M, L, C or Z, and
// move it through an affine matrix (an icon's viewBox scaling and position).

export type Matrix = [number, number, number, number, number, number];

type Seg = { c: "M" | "L"; p: [number, number] } | { c: "C"; p: [number, number, number, number, number, number] } | { c: "Z" };

const ARGS: Record<string, number> = { M: 2, L: 2, H: 1, V: 1, C: 6, S: 4, Q: 4, T: 2, A: 7, Z: 0 };

/** Reads path data: commands and their numbers (arc flags may be written without separators, "a1 1 0 011 1"). */
class Scanner {
  i = 0;
  s: string;
  constructor(s: string) {
    this.s = s;
  }
  skip(): void {
    while (this.i < this.s.length && /[\s,]/.test(this.s[this.i])) this.i++;
  }
  command(): string | null {
    this.skip();
    const ch = this.s[this.i];
    if (ch && /[MLHVCSQTAZ]/i.test(ch)) {
      this.i++;
      return ch;
    }
    return null;
  }
  number(): number | null {
    this.skip();
    const m = /^[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?/.exec(this.s.slice(this.i));
    if (!m) return null;
    this.i += m[0].length;
    return parseFloat(m[0]);
  }
  flag(): number | null {
    this.skip();
    const ch = this.s[this.i];
    if (ch !== "0" && ch !== "1") return null;
    this.i++;
    return ch === "1" ? 1 : 0;
  }
  done(): boolean {
    this.skip();
    return this.i >= this.s.length;
  }
}

function readArgs(sc: Scanner, cmd: string): number[] | null {
  const n = ARGS[cmd.toUpperCase()];
  const args: number[] = [];
  const arc = cmd.toUpperCase() === "A";
  while (args.length < n) {
    const v = arc && (args.length === 3 || args.length === 4) ? sc.flag() : sc.number();
    if (v === null) return null;
    args.push(v);
  }
  return args;
}

/** Converts an elliptical arc to cubic Béziers (SVG implementation notes, F.6). */
function arcToCubics(x1: number, y1: number, rx: number, ry: number, phi: number, fa: number, fs: number, x2: number, y2: number): number[][] {
  if (rx === 0 || ry === 0) return [[x1, y1, x2, y2, x2, y2]];
  const rad = (phi * Math.PI) / 180;
  const cos = Math.cos(rad);
  const sin = Math.sin(rad);
  const dx = (x1 - x2) / 2;
  const dy = (y1 - y2) / 2;
  const x1p = cos * dx + sin * dy;
  const y1p = -sin * dx + cos * dy;
  rx = Math.abs(rx);
  ry = Math.abs(ry);
  const lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
  if (lambda > 1) {
    rx *= Math.sqrt(lambda);
    ry *= Math.sqrt(lambda);
  }
  const num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
  const den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
  let coef = Math.sqrt(Math.max(0, num / den));
  if (fa === fs) coef = -coef;
  const cxp = (coef * rx * y1p) / ry;
  const cyp = (-coef * ry * x1p) / rx;
  const cx = cos * cxp - sin * cyp + (x1 + x2) / 2;
  const cy = sin * cxp + cos * cyp + (y1 + y2) / 2;
  const ang = (ux: number, uy: number, vx: number, vy: number) => {
    const a = Math.atan2(ux * vy - uy * vx, ux * vx + uy * vy);
    return a;
  };
  const t1 = ang(1, 0, (x1p - cxp) / rx, (y1p - cyp) / ry);
  let dt = ang((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry);
  if (!fs && dt > 0) dt -= 2 * Math.PI;
  if (fs && dt < 0) dt += 2 * Math.PI;
  const parts = Math.max(1, Math.ceil(Math.abs(dt) / (Math.PI / 2) - 1e-9));
  const delta = dt / parts;
  const k = (4 / 3) * Math.tan(delta / 4);
  const out: number[][] = [];
  let t = t1;
  const pt = (a: number) => {
    const ex = rx * Math.cos(a);
    const ey = ry * Math.sin(a);
    return [cos * ex - sin * ey + cx, sin * ex + cos * ey + cy];
  };
  const dpt = (a: number) => {
    const ex = -rx * Math.sin(a);
    const ey = ry * Math.cos(a);
    return [cos * ex - sin * ey, sin * ex + cos * ey];
  };
  for (let i = 0; i < parts; i++) {
    const a0 = t;
    const a1 = t + delta;
    const p0 = pt(a0);
    const p1 = pt(a1);
    const d0 = dpt(a0);
    const d1 = dpt(a1);
    out.push([p0[0] + k * d0[0], p0[1] + k * d0[1], p1[0] - k * d1[0], p1[1] - k * d1[1], p1[0], p1[1]]);
    t = a1;
  }
  const last = out[out.length - 1];
  last[4] = x2;
  last[5] = y2;
  return out;
}

/** Path data as absolute M, L, C and Z segments. */
export function normalize(d: string): Seg[] {
  const sc = new Scanner(d);
  const out: Seg[] = [];
  let cmd = "";
  let x = 0, y = 0, sx = 0, sy = 0;
  let lastC: [number, number] | null = null; // last cubic control point, for S
  let lastQ: [number, number] | null = null; // last quadratic control point, for T
  while (!sc.done()) {
    const c = sc.command();
    if (c) {
      cmd = c;
      if (cmd === "Z" || cmd === "z") {
        out.push({ c: "Z" });
        x = sx;
        y = sy;
        lastC = lastQ = null;
        continue;
      }
    } else if (!cmd || cmd === "Z" || cmd === "z") break;
    const a = readArgs(sc, cmd);
    if (!a) break;
    const rel = cmd === cmd.toLowerCase();
    const ox = rel ? x : 0;
    const oy = rel ? y : 0;
    let nextC: [number, number] | null = null;
    let nextQ: [number, number] | null = null;
    switch (cmd.toUpperCase()) {
      case "M":
        x = a[0] + ox;
        y = a[1] + oy;
        sx = x;
        sy = y;
        out.push({ c: "M", p: [x, y] });
        cmd = rel ? "l" : "L"; // more pairs after M are line-tos
        break;
      case "L":
        x = a[0] + ox;
        y = a[1] + oy;
        out.push({ c: "L", p: [x, y] });
        break;
      case "H":
        x = a[0] + ox;
        out.push({ c: "L", p: [x, y] });
        break;
      case "V":
        y = a[0] + (rel ? y : 0);
        out.push({ c: "L", p: [x, y] });
        break;
      case "C": {
        const p: [number, number, number, number, number, number] = [a[0] + ox, a[1] + oy, a[2] + ox, a[3] + oy, a[4] + ox, a[5] + oy];
        out.push({ c: "C", p });
        nextC = [p[2], p[3]];
        x = p[4];
        y = p[5];
        break;
      }
      case "S": {
        const c1: [number, number] = lastC ? [2 * x - lastC[0], 2 * y - lastC[1]] : [x, y];
        const p: [number, number, number, number, number, number] = [c1[0], c1[1], a[0] + ox, a[1] + oy, a[2] + ox, a[3] + oy];
        out.push({ c: "C", p });
        nextC = [p[2], p[3]];
        x = p[4];
        y = p[5];
        break;
      }
      case "Q":
      case "T": {
        const q: [number, number] =
          cmd.toUpperCase() === "Q" ? [a[0] + ox, a[1] + oy] : lastQ ? [2 * x - lastQ[0], 2 * y - lastQ[1]] : [x, y];
        const ex = cmd.toUpperCase() === "Q" ? a[2] + ox : a[0] + ox;
        const ey = cmd.toUpperCase() === "Q" ? a[3] + oy : a[1] + oy;
        out.push({
          c: "C",
          p: [x + (2 / 3) * (q[0] - x), y + (2 / 3) * (q[1] - y), ex + (2 / 3) * (q[0] - ex), ey + (2 / 3) * (q[1] - ey), ex, ey],
        });
        nextQ = q;
        x = ex;
        y = ey;
        break;
      }
      case "A": {
        const ex = a[5] + ox;
        const ey = a[6] + oy;
        for (const c of arcToCubics(x, y, a[0], a[1], a[2], a[3] ? 1 : 0, a[4] ? 1 : 0, ex, ey)) {
          out.push({ c: "C", p: c as [number, number, number, number, number, number] });
        }
        x = ex;
        y = ey;
        break;
      }
    }
    lastC = nextC;
    lastQ = nextQ;
  }
  return out;
}

const fmt = (n: number) => {
  const r = Math.round(n * 100) / 100;
  return Object.is(r, -0) ? "0" : String(r);
};

/** The path moved through `m`, then by (-ox, -oy), as path data, and its bounds. */
export function transformPath(d: string, m: Matrix, ox: number, oy: number): { d: string; bounds: [number, number, number, number] } {
  const [a, b, c, dd, e, f] = m;
  const tx = (x: number, y: number): [number, number] => [a * x + c * y + e - ox, b * x + dd * y + f - oy];
  let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
  const see = (p: [number, number]) => {
    minX = Math.min(minX, p[0]);
    minY = Math.min(minY, p[1]);
    maxX = Math.max(maxX, p[0]);
    maxY = Math.max(maxY, p[1]);
    return p;
  };
  const parts: string[] = [];
  for (const s of normalize(d)) {
    if (s.c === "Z") parts.push("Z");
    else if (s.c === "C") {
      const p1 = see(tx(s.p[0], s.p[1]));
      const p2 = see(tx(s.p[2], s.p[3]));
      const p3 = see(tx(s.p[4], s.p[5]));
      parts.push(`C${fmt(p1[0])},${fmt(p1[1])} ${fmt(p2[0])},${fmt(p2[1])} ${fmt(p3[0])},${fmt(p3[1])}`);
    } else {
      const p = see(tx(s.p[0], s.p[1]));
      parts.push(`${s.c}${fmt(p[0])},${fmt(p[1])}`);
    }
  }
  return { d: parts.join(" "), bounds: [minX, minY, maxX, maxY] };
}

/** How much the matrix scales lengths (for stroke widths). */
export function matrixScale(m: Matrix): number {
  return Math.sqrt(Math.abs(m[0] * m[3] - m[1] * m[2]));
}

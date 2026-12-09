// What the extension asks of the kaku CLI and how it reads the answers.
// Nothing here depends on VS Code, so it is unit-tested on its own.

export interface CommonOptions {
  /** The file the text stands for: images are found next to it. */
  fileName: string;
  /** Themes to apply instead of the active ones (`--theme`). */
  themes: string[];
  /** Whether kaku may download fonts it cannot find. */
  fontDownload: boolean;
  /** Token values to try instead of the written ones (`--token SET:NAME=VALUE`). */
  tokens?: string[];
}

export interface RenderOptions extends CommonOptions {
  scale: number;
  maxSize: number;
  /** A page or board id, from `--list`; the first page with content if empty. */
  target?: string;
  /** Where kaku writes the layer map (`--layers`), for click-to-source. */
  layersFile?: string;
  /** Only this area, as `X,Y,WxH` in canvas units (`--crop`): a closer look. */
  crop?: string;
  /** SVG with its text as outlines, for the webview to draw, instead of a PNG. */
  svg?: boolean;
}

export interface LintOptions extends CommonOptions {
  hints: boolean;
}

function common(o: CommonOptions): string[] {
  const args = ['--stdin-filename', o.fileName];
  for (const t of o.themes) {
    args.push('--theme', t);
  }
  if (!o.fontDownload) {
    args.push('--no-font-download');
  }
  for (const t of o.tokens ?? []) {
    args.push('--token', t);
  }
  return args;
}

/** Render the text on stdin to a PNG on stdout. */
export function renderArgs(o: RenderOptions): string[] {
  const args = ['-', ...common(o), '-e', '-', '-b', 'none'];
  if (o.svg) {
    // The webview draws it at any size: no scale, nor a largest one.
    args.push('-t', 'svg', '--outline-text');
  } else {
    // --preview caps the longest side and compresses fast: right for a preview.
    args.push('-t', 'png', '-s', String(o.scale), `--preview=${Math.max(16, Math.round(o.maxSize))}`);
  }
  if (o.target) {
    args.push('-n', o.target);
  }
  if (o.layersFile) {
    args.push('--layers', o.layersFile);
  }
  if (o.crop) {
    args.push('--crop', o.crop);
  }
  return args;
}

/** What the preview's menu exports: a layer as an image, or the drawing. */
export type ExportFormat = 'png' | 'jpeg' | 'svg' | 'penpot' | 'figma';

/** Each export's file extension, and its name in the save dialog. */
export const EXPORTS: Record<ExportFormat, { ext: string; label: string }> = {
  png: { ext: 'png', label: 'PNG image' },
  jpeg: { ext: 'jpg', label: 'JPEG image' },
  svg: { ext: 'svg', label: 'SVG image' },
  penpot: { ext: 'penpot', label: 'Penpot file' },
  figma: { ext: 'figma.json', label: 'JSON for the kaku Figma plugin' },
};

/** A file name for an export of `name`: without the characters file systems refuse, never empty. */
export function exportName(name: string, ext: string): string {
  const base = name.replace(/[\\/:*?"<>|\u0000-\u001f]/g, '-').replace(/^[\s.]+|[\s.]+$/g, '');
  return `${base || 'layer'}.${ext}`;
}

export function isExportFormat(f: unknown): f is ExportFormat {
  return typeof f === 'string' && Object.prototype.hasOwnProperty.call(EXPORTS, f);
}

export interface ExportOptions extends CommonOptions {
  format: ExportFormat;
  /** The layer an image is of, by id; the page or board shown when empty. */
  node?: string;
  /** The file to write. */
  output: string;
}

/**
 * Export the text on stdin: a layer as an image at 1x (`-n ID -e FILE`), or
 * the drawing as a .penpot file (`build`) or JSON for Figma (`figma`).
 */
export function exportArgs(o: ExportOptions): string[] {
  switch (o.format) {
    case 'penpot':
      return ['build', '-', ...common(o), '-o', o.output];
    case 'figma':
      return ['figma', '-', ...common(o), '-o', o.output];
    default: {
      const args = ['-', ...common(o)];
      if (o.node) {
        args.push('-n', o.node);
      }
      // The type is given, so a name without the extension still gets it.
      args.push('-e', o.output, '-t', o.format, '-s', '1');
      return args;
    }
  }
}

export function listArgs(o: CommonOptions): string[] {
  return ['-', ...common(o), '--list'];
}

/** The drawing's design tokens, as JSON, for the preview's Tokens drawer. */
export function tokenListArgs(o: CommonOptions): string[] {
  return ['token', '-', ...common(o), '--format', 'json'];
}

/** Where to write a token's new value (`SET:NAME[/PART]=VALUE`): kaku checks it and prints the change. */
export function tokenEditArgs(o: { fileName: string; token: string }): string[] {
  return ['token', '-', '--stdin-filename', o.fileName, '--set', o.token, '--format', 'json'];
}

/** The fonts kaku can find for the drawing, as JSON: its fonts folders, Google Fonts, this computer. */
export function fontListArgs(o: { fileName: string; fontDownload: boolean }): string[] {
  return ['fonts', '-', ...fontCommon(o), '--format', 'json'];
}

/** A font file of `family` on stdout, for the font picker to show its name in it. */
export function fontSampleArgs(o: { fileName: string; fontDownload: boolean; family: string }): string[] {
  return ['fonts', '-', ...fontCommon(o), '--sample', o.family, '-o', '-'];
}

/** Copy a Google family into the drawing's fonts folder. */
export function fontCopyArgs(o: { fileName: string; fontDownload: boolean; family: string }): string[] {
  return ['fonts', '-', ...fontCommon(o), '--copy', o.family];
}

function fontCommon(o: { fileName: string; fontDownload: boolean }): string[] {
  return ['--stdin-filename', o.fileName, ...(o.fontDownload ? [] : ['--no-font-download'])];
}

/**
 * A change to make for a token's new value: the file (an imported one, as
 * an absolute path; none for the drawing), the line (1-based) and the
 * UTF-16 columns of the range to replace.
 */
export interface TokenEdit {
  file: string | null;
  line: number;
  start: number;
  end: number;
  text: string;
}

export function parseTokenEdit(stdout: string): TokenEdit | undefined {
  try {
    const e = JSON.parse(stdout);
    const ok =
      e &&
      (e.file === null || typeof e.file === 'string') &&
      [e.line, e.start, e.end].every((n) => Number.isInteger(n) && n >= 0) &&
      e.line >= 1 &&
      e.end >= e.start &&
      typeof e.text === 'string';
    return ok ? { file: e.file, line: e.line, start: e.start, end: e.end, text: e.text } : undefined;
  } catch {
    return undefined;
  }
}

export function lintArgs(o: LintOptions): string[] {
  const args = ['lint', '-', ...common(o), '--format', 'json'];
  if (!o.hints) {
    args.push('--no-hints');
  }
  return args;
}

export interface Finding {
  /** 1-based, or null for findings about no particular line. */
  line: number | null;
  level: 'error' | 'warning' | 'hint';
  layer: string | null;
  message: string;
  /**
   * For a finding in a file the drawing imports: that file and the line in
   * it (`line` is then the drawing's `import` line). Absent from older kaku.
   */
  imported?: { file: string; line: number } | null;
}

export interface LintReport {
  file: string;
  compiled: boolean;
  findings: Finding[];
  errors: number;
  warnings: number;
  hints: number;
}

/** Parse `kaku lint --format json` output; undefined if it is not that. */
export function parseLint(stdout: string): LintReport | undefined {
  try {
    const r = JSON.parse(stdout.trim());
    if (r && typeof r === 'object' && Array.isArray(r.findings)) {
      return r as LintReport;
    }
  } catch {
    // Not JSON: an older kaku, or a failure before linting began.
  }
  return undefined;
}

/** A visible layer in a render (`--layers`), in canvas coordinates. */
export interface Layer {
  id: string;
  path: string;
  kind: string;
  /** The .kaku line it came from; null for layers of a .penpot file. */
  line: number | null;
  x: number;
  y: number;
  width: number;
  height: number;
  /** Its `note`, `on` and `when` lines, when it has some. */
  notes?: Note[];
  /** The top-level board (a screen) it is on, when it has notes. */
  screenId?: string;
  /** On a screen: the flow that starts there. */
  start?: string;
  /** The design tokens its values come from, when some do. */
  tokens?: string[];
}

/** A `note`, `on` or `when` line, as `kaku --layers` gives it. */
export interface Note {
  kind: 'note' | 'on' | 'when';
  /** The line as written, without its path. */
  source: string;
  line: number;
  /** For a line of an imported file: that file and the line in it. */
  file?: string;
  fileLine?: number;
  /** On a copy's head: one of its component's own lines. */
  inherited?: boolean;
  text?: string;
  trigger?: string;
  condition?: string;
  /** The action as written: `go Home`, `set State=Hover`. */
  action?: string;
  /** For go and open: the board's name and id. */
  target?: string;
  targetId?: string;
}

/**
 * Where everything is in a render. Canvas point (cx, cy) is at image pixel
 * ((cx - x) * scale, (cy - y) * scale). Layers are in paint order: the last
 * one under a point is on top.
 */
export interface LayerMap {
  x: number;
  y: number;
  width: number;
  height: number;
  scale: number;
  layers: Layer[];
  /** The notes about the page (a whole page's render only). */
  pageNotes?: Note[];
}

export function parseLayers(text: string): LayerMap | undefined {
  try {
    const m = JSON.parse(text);
    if (m && typeof m === 'object' && typeof m.scale === 'number' && Array.isArray(m.layers)) {
      return m as LayerMap;
    }
  } catch {
    // Missing or cut short: the preview works without it.
  }
  return undefined;
}

export interface Target {
  kind: 'page' | 'board';
  id: string;
  name: string;
  /** The page a board is on. */
  page?: string;
}

/**
 * Parse `kaku --list`:
 *
 *     page  <id>  Page 1
 *       board  <id>  Cooking pot  (400x400)
 */
export function parseList(stdout: string): Target[] {
  const out: Target[] = [];
  let page: string | undefined;
  for (const line of stdout.split(/\r?\n/)) {
    let m = /^page\s+(\S+)\s+(.*)$/.exec(line);
    if (m) {
      page = m[2];
      out.push({ kind: 'page', id: m[1], name: m[2] });
      continue;
    }
    m = /^\s+board\s+(\S+)\s+(.*?)\s+\(\d+x\d+\)$/.exec(line);
    if (m) {
      out.push({ kind: 'board', id: m[1], name: m[2], page });
    }
  }
  return out;
}

/** The theme names a drawing defines (`theme [GROUP/]NAME sets=...`). */
export function parseThemes(text: string): string[] {
  const names: string[] = [];
  for (const m of text.matchAll(/^theme\s+(?:"((?:[^"\\]|\\.)*)"|(\S+))/gm)) {
    const name = m[1] !== undefined ? m[1].replace(/\\(.)/g, '$1') : m[2];
    if (!names.includes(name)) {
      names.push(name);
    }
  }
  return names;
}

/**
 * The theme kaku applies when none is chosen: the first one marked
 * `active`, or else the first one.
 */
export function activeTheme(text: string): string | undefined {
  let first: string | undefined;
  for (const m of text.matchAll(/^theme\s+(?:"((?:[^"\\]|\\.)*)"|(\S+))(.*)$/gm)) {
    const name = m[1] !== undefined ? m[1].replace(/\\(.)/g, '$1') : m[2];
    first ??= name;
    if (/(^|\s)active(\s|#|$)/.test(m[3])) {
      return name;
    }
  }
  return first;
}

/** Where a compile error is, as the preview's error strip shows it. */
export interface ErrorPlace {
  /** The file's name, without its folder. */
  file: string;
  /** The file as kaku printed it (relative to its working directory). */
  path: string;
  /**
   * The full path of the file, when it is not the drawing but a file it
   * imports: going to the error opens that file.
   */
  source?: string;
  /** 1-based. */
  line: number;
  /** The first error's message. */
  message: string;
  /** How many errors there are in all. */
  count: number;
}

/**
 * The first `FILE:LINE: error: MESSAGE` in kaku's error text, and how many
 * there are; undefined when the error has no place (kaku missing, say).
 */
export function errorPlace(text: string): ErrorPlace | undefined {
  let first: ErrorPlace | undefined;
  let count = 0;
  for (const m of text.matchAll(/^(.+?):(\d+)(?::\d+)?: error: (.*)$/gm)) {
    count++;
    first ??= { file: m[1].split(/[\\/]/).pop() ?? m[1], path: m[1], line: Number(m[2]), message: m[3], count: 0 };
  }
  return first && { ...first, count };
}

export const TOO_OLD =
  'This kaku is too old for the extension: it needs one that reads standard input ' +
  'and writes layer maps (newer than 0.1.1). Update it with `brew upgrade kaku`, ' +
  'or set "kaku.path".';

/** Whether stderr says kaku doesn't know the options the extension uses. */
export function isTooOld(stderr: string): boolean {
  return /unexpected argument '--(stdin-filename|format|layers)'/.test(stderr);
}

/**
 * The useful part of kaku's stderr after a failed render: the diagnostics
 * and the error, without font warnings, which don't stop a render.
 */
export function errorText(stderr: string): string {
  if (isTooOld(stderr)) {
    return TOO_OLD;
  }
  const lines = stderr
    .split(/\r?\n/)
    .filter((l) => l.trim() !== '' && !l.startsWith('warning: '));
  return lines.join('\n').trim() || stderr.trim();
}

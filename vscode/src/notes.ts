// What a drawing's note, on and when lines say (`kaku handoff --format
// json`), as the code editor's hovers show it: over the board a `go` or
// `open` leads to, a screen's `board` line, and a `use` line, whose copy
// has its component's lines without them being written there.

/** A line as `kaku handoff` gives it. */
export interface Entry {
  /** The layer's path inside its screen or component; empty for the board itself. */
  layer: string;
  kind: 'note' | 'on' | 'when';
  trigger?: string;
  condition?: string;
  action?: string;
  target?: string;
  text?: string;
  source: string;
  line: number;
  /** For a line in a file the drawing imports. */
  file?: string;
}

export interface Screen {
  name: string;
  line: number;
  width: number;
  height: number;
  start?: string;
  entries: Entry[];
  reachedFrom: (Entry & { screen: string })[];
  components: string[];
}

export interface Handoff {
  file: string;
  flows: { name: string; start: string }[];
  pages: { name: string; notes: Entry[]; screens: Screen[] }[];
  components: { name: string; entries: Entry[] }[];
  unreached: string[];
}

export function handoffArgs(fileName: string): string[] {
  return ['handoff', '-', '--stdin-filename', fileName, '--no-font-download', '--format', 'json'];
}

export function parseHandoff(stdout: string): Handoff | undefined {
  try {
    const h = JSON.parse(stdout) as Handoff;
    return Array.isArray(h.pages) && Array.isArray(h.components) ? h : undefined;
  } catch {
    return undefined;
  }
}

/** A word of a line, or a quoted string (`"…"`, or `key="…"`), and where it is. */
export interface Token {
  text: string;
  start: number;
  end: number;
}

/** The words of a .kaku line, quoted strings whole and unquoted. */
export function tokens(line: string): Token[] {
  const out: Token[] = [];
  let i = 0;
  while (i < line.length) {
    while (i < line.length && /\s/.test(line[i])) {
      i++;
    }
    if (i >= line.length || line[i] === '#') {
      break;
    }
    const start = i;
    let quoted = false;
    while (i < line.length && (quoted || !/\s/.test(line[i]))) {
      if (line[i] === '\\' && quoted) {
        i += 2;
        continue;
      }
      if (line[i] === '"') {
        quoted = !quoted;
      }
      i++;
    }
    const raw = line.slice(start, Math.min(i, line.length));
    const whole = raw.length >= 2 && raw.startsWith('"') && raw.endsWith('"');
    out.push({ text: whole ? raw.slice(1, -1).replace(/\\(.)/g, '$1') : raw, start, end: Math.min(i, line.length) });
  }
  return out;
}

const TRIGGER = /^(click|hover|press|after=.+|key=.+)$/;

/** What a hover over column `col` of `line` is about, and the part of the line it covers. */
export type HoverSubject =
  | { kind: 'target'; name: string; start: number; end: number }
  | { kind: 'screen'; name: string; start: number; end: number }
  | { kind: 'component'; name: string; start: number; end: number };

export function hoverSubject(line: string, col: number): HoverSubject | undefined {
  const t = tokens(line);
  if (t.length < 2) {
    return undefined;
  }
  const on = (a: Token, b: Token) => col >= a.start && col <= b.end;
  const head = t[0].text;
  if (head === 'on' || head === 'when') {
    // on [PATH] TRIGGER go|open BOARD …, or when "condition" go|open BOARD …
    let verb = -1;
    if (head === 'when') {
      verb = 2;
    } else {
      const trigger = t.findIndex((x, i) => i > 0 && i <= 2 && TRIGGER.test(x.text) && !line.startsWith('"', x.start));
      verb = trigger < 0 ? -1 : trigger + 1;
    }
    const v = t[verb];
    const target = t[verb + 1];
    if (v && target && (v.text === 'go' || v.text === 'open') && on(v, target)) {
      return { kind: 'target', name: target.text, start: v.start, end: target.end };
    }
    return undefined;
  }
  if (head === 'board' && t[0].start === 0 && on(t[1], t[1])) {
    return { kind: 'screen', name: t[1].text, start: t[1].start, end: t[1].end };
  }
  if (head === 'use' && on(t[1], t[1])) {
    return { kind: 'component', name: t[1].text, start: t[1].start, end: t[1].end };
  }
  return undefined;
}

/** The screen a target names: `Board`, or `Page/Board`. Near `line` when several share the name. */
export function findScreen(h: Handoff, name: string, line?: number): { page: string; screen: Screen } | undefined {
  const all = h.pages.flatMap((p) => p.screens.map((screen) => ({ page: p.name, screen })));
  const exact = all.filter((s) => s.screen.name === name);
  if (exact.length) {
    return exact.find((s) => s.screen.line === line) ?? exact[0];
  }
  const slash = name.indexOf('/');
  if (slash > 0) {
    const page = name.slice(0, slash);
    const board = name.slice(slash + 1);
    return all.find((s) => s.page === page && s.screen.name === board);
  }
  return undefined;
}

export function findComponent(h: Handoff, name: string): Handoff['components'][number] | undefined {
  const last = (n: string) => n.split('/').pop();
  return h.components.find((c) => c.name === name) ?? h.components.find((c) => last(c.name) === last(name));
}

/** Text as Markdown shows it as written: emphasis, code, links and HTML kept literal, and a heading or list at its start. */
export function md(s: string): string {
  return s.replace(/[\\`*_[\]<>|~]/g, '\\$&').replace(/^(#|[-+](?=\s))/, '\\$1').replace(/^(\d+)([.)])/, '$1\\$2');
}

/** A link to a line, made by the host (it knows the file); undefined for no link. */
export type LineLink = (line: number, file?: string) => string | undefined;

/**
 * A link to where a line is, without its number (line numbers are in the
 * preview's right-click menu only): an arrow, with a leading space; the
 * file's name for an imported line; nothing when there is no link.
 */
function lineRef(e: { line: number; file?: string }, link: LineLink): string {
  const href = link(e.line, e.file);
  if (e.file) {
    return href ? ` ([${md(e.file)}](${href}))` : ` (${md(e.file)})`;
  }
  return href ? ` [↗](${href} "Show it in the code")` : '';
}

/** What an `on` or `when` line does, in words: `click → go to **Detail**`. */
export function entryWords(e: Entry): string {
  const head = e.kind === 'when' ? `when ${md(e.condition ?? '')}` : md(e.trigger ?? '');
  let action = '';
  switch (e.action) {
    case 'go':
      action = `go to **${md(e.target ?? '')}**`;
      break;
    case 'open':
      action = `open **${md(e.target ?? '')}** over it`;
      break;
    case 'close':
      action = 'close what is open';
      break;
    case 'back':
      action = 'go back';
      break;
    case 'url':
    case 'set':
      action = `${e.action} ${md(e.target ?? '')}`;
      break;
  }
  const what = action ? `${head} → ${action}` : head;
  return e.text ? `${what}: ${md(e.text)}` : what;
}

/** At most `n` items, and how many more there are. */
function some<T>(items: T[], n: number, line: (t: T) => string): string[] {
  const out = items.slice(0, n).map(line);
  if (items.length > n) {
    out.push(`- and ${items.length - n} more`);
  }
  return out;
}

const MAX_ITEMS = 8;

/** A screen: where it is, its notes, where it leads and what leads to it. */
export function screenMarkdown(h: Handoff, page: string, s: Screen, link: LineLink): string {
  const out: string[] = [];
  const size = `${Math.round(s.width)}×${Math.round(s.height)}`;
  out.push(`**${md(s.name)}** · screen on page ${md(page)} · ${size}${lineRef(s, link)}`);
  if (s.start) {
    out.push(`▶ The flow **${md(s.start)}** starts here.`);
  }
  for (const e of s.entries.filter((e) => e.kind === 'note')) {
    out.push(e.layer ? `*${md(e.layer)}*: ${md(e.text ?? '')}` : md(e.text ?? ''));
  }
  const acts = s.entries.filter((e) => e.kind !== 'note');
  if (acts.length) {
    out.push(
      ['**On this screen**', ...some(acts, MAX_ITEMS, (e) => `- ${e.layer ? `*${md(e.layer)}* · ` : ''}${entryWords(e)}${lineRef(e, link)}`)].join('\n'),
    );
  }
  if (s.reachedFrom.length) {
    out.push(
      [
        '**Reached from**',
        ...some(s.reachedFrom, MAX_ITEMS, (e) => `- **${md(e.screen)}**${e.layer ? ` · *${md(e.layer)}*` : ''} · ${md(e.kind === 'when' ? `when ${e.condition}` : (e.trigger ?? ''))}${lineRef(e, link)}`),
      ].join('\n'),
    );
  } else if (!s.start && acts.length) {
    out.push('*No line leads here, and no flow starts here.*');
  }
  return out.join('\n\n');
}

/** A component's own lines, which every copy has. */
export function componentMarkdown(c: Handoff['components'][number], link: LineLink): string {
  const out = [`**${md(c.name)}** · its copies have these lines`];
  out.push(
    some(c.entries, MAX_ITEMS, (e) => {
      const where = e.layer ? `*${md(e.layer)}* · ` : '';
      const what = e.kind === 'note' ? md(e.text ?? '') : entryWords(e);
      return `- ${where}${what}${lineRef(e, link)}`;
    }).join('\n'),
  );
  return out.join('\n\n');
}

/** The hover for `subject`, from handoff `h`: Markdown, or undefined when there is nothing to say. */
export function hoverMarkdown(h: Handoff, subject: HoverSubject, line: number, link: LineLink): string | undefined {
  if (subject.kind === 'component') {
    const c = findComponent(h, subject.name);
    return c ? componentMarkdown(c, link) : undefined;
  }
  const found = findScreen(h, subject.name, subject.kind === 'screen' ? line : undefined);
  if (!found) {
    return undefined;
  }
  // A board's own line says something only when the drawing has lines about it.
  const s = found.screen;
  if (subject.kind === 'screen' && !s.entries.length && !s.reachedFrom.length && !s.start) {
    return undefined;
  }
  return screenMarkdown(h, found.page, s, link);
}

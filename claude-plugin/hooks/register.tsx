import { atom, read, update } from 'claude-code'
import type { EngineInterface, Register } from 'claude-code'

import type { Shot } from '../types'

// The kaku plugin's hooks: kaku drawings as pictures in the chat.
//
// The terminal draws a PNG (`Image`); the desktop app, VS Code and the phones
// draw an SVG (`Svg`) of at most 131,072 characters, isolated from the page.
// So a remote surface gets the drawing as vector with its text outlined when
// that fits, and otherwise a PNG preview inside an SVG.

const PANE = 'kaku'
const TOOL = 'kaku_draw'
const SVG_LIMIT = 131072
const KEEP_CARDS = 40

const cards = atom({ plugin: 'kaku', key: 'cards' } as const, {}, { shape: 'cards-1' })
const latest = atom({ plugin: 'kaku', key: 'latest' } as const, null, {
  shape: 'latest-1',
})
const tick = atom({ plugin: 'kaku', key: 'tick' } as const, 0)
const focus = atom({ plugin: 'kaku', key: 'focus' } as const, {})
const zoom = atom({ plugin: 'kaku', key: 'zoom' } as const, {})
const asking = atom({ plugin: 'kaku', key: 'asking' } as const, null, { shape: 'asking-1' })
const picked = atom({ plugin: 'kaku', key: 'picked' } as const, null, { shape: 'picked-1' })

type $ = EngineInterface

// ---------------------------------------------------------------------------
// Finding kaku renders in shell commands

/** Words of a command, with quotes and backslashes taken out as a shell would. */
export function words(text: string): string[] {
  const out: string[] = []
  let word = ''
  let has = false
  let quote: '"' | "'" | null = null
  for (let i = 0; i < text.length; i++) {
    const c = text[i] as string
    if (quote !== null) {
      if (c === quote) quote = null
      else if (c === '\\' && quote === '"' && i + 1 < text.length) word += text[++i]
      else word += c
    } else if (c === '"' || c === "'") {
      quote = c
      has = true
    } else if (c === '\\' && i + 1 < text.length) {
      word += text[++i]
      has = true
    } else if (/\s/.test(c)) {
      if (has || word !== '') out.push(word)
      word = ''
      has = false
    } else {
      word += c
    }
  }
  if (has || word !== '') out.push(word)
  return out
}

/** Options of a render that choose what is shown, each taking a value. */
const KEPT = new Set([
  '-n', '--export-node', '-p', '--page', '--theme', '-b', '--background',
  '--crop', '--around', '--pad', '--fonts-dir',
])
/** Options that take a value and do not change what is shown. */
const VALUED = new Set([
  '-e', '--export', '--out', '-o', '-t', '--export-type', '-s', '--export-scale',
  '--layers', '-i', '--in', '--stdin-filename',
])
const NOT_RENDERS = new Set(['lint', 'describe', 'build', 'figma', 'help'])

export type Found = { file: string; args: string[]; cwd?: string }

/**
 * The .kaku drawings a shell command renders (`kaku d.kaku -e d.png`,
 * `kaku check d.kaku`), with the options that choose what is shown, and the
 * folder a `cd` before it moved to.
 */
export function kakuRenders(command: string): Found[] {
  const found: Found[] = []
  let cwd: string | undefined
  for (const part of command.split(/&&|\|\||;|\n|\|/)) {
    const w = words(part.trim())
    const head = w[0]
    if (head === undefined) continue
    if (head === 'cd' && w[1] !== undefined) {
      cwd = w[1].startsWith('/') || cwd === undefined ? w[1] : `${cwd}/${w[1]}`
      continue
    }
    if (!/(^|\/)kaku$/.test(head)) continue
    let rest = w.slice(1)
    if (rest[0] !== undefined && NOT_RENDERS.has(rest[0])) continue
    if (rest[0] === 'check') rest = rest.slice(1)
    let file: string | undefined
    const args: string[] = []
    for (let i = 0; i < rest.length; i++) {
      const a = rest[i] as string
      const eq = a.indexOf('=')
      const flag = a.startsWith('-') && eq > 0 ? a.slice(0, eq) : a
      const inline = a.startsWith('-') && eq > 0 ? a.slice(eq + 1) : undefined
      if (KEPT.has(flag)) {
        const value = inline ?? rest[++i]
        if (value !== undefined) args.push(flag, value)
      } else if (VALUED.has(flag)) {
        const value = inline ?? rest[++i]
        if ((flag === '-i' || flag === '--in') && value?.endsWith('.kaku')) file = value
      } else if (!a.startsWith('-') && a.endsWith('.kaku') && file === undefined) {
        file = a
      }
    }
    if (file !== undefined) found.push({ file, args, cwd })
  }
  return found
}

/** `path` made absolute against `dir`. */
export function under(dir: string, path: string): string {
  if (path.startsWith('/')) return path
  const parts = dir.split('/')
  for (const p of path.split('/')) {
    if (p === '..') parts.pop()
    else if (p !== '.' && p !== '') parts.push(p)
  }
  return parts.join('/') || '/'
}

const base = (path: string) => path.slice(path.lastIndexOf('/') + 1)

/**
 * The file and board `/kaku-show` was given. A file picked with `@` comes
 * as `@path` (or `@"path with spaces"`): the `@` is not part of the path.
 */
export function showArgs(text: string): { file?: string; board?: string; theme?: string } {
  const [file, ...rest] = words(text)
  let board: string | undefined
  let theme: string | undefined
  for (let i = 0; i < rest.length; i++) {
    const w = rest[i] as string
    if (w === '--theme') theme = rest[++i]
    else if (w.startsWith('--theme=')) theme = w.slice('--theme='.length)
    else board ??= w
  }
  return { file: file?.startsWith('@') ? file.slice(1) : file, board, theme }
}

/** The render options `/kaku-show` was given. */
const showOptions = ({ board, theme }: { board?: string; theme?: string }) => [
  ...(board ? ['-n', board] : []),
  ...(theme ? ['--theme', theme] : []),
]

/**
 * The .kaku files an AskUserQuestion offers, one per option that names one
 * in its description or preview (`header-a.kaku`, `header.kaku#Compact` for
 * a board of it).
 */
export function proposals(questions: unknown[]): { label: string; file: string; board?: string }[] {
  const out: { label: string; file: string; board?: string }[] = []
  for (const q of questions) {
    const options = (q as { options?: unknown })?.options
    if (!Array.isArray(options)) continue
    for (const o of options) {
      const { label, description, preview } = (o ?? {}) as Record<string, unknown>
      const text = [description, preview].filter(t => typeof t === 'string').join(' ')
      const m = /([^\s`'"()]+\.kaku)(?:#([^\s`'"(),;]+))?/.exec(text)
      if (m?.[1] !== undefined) {
        out.push({ label: typeof label === 'string' ? label : '', file: m[1], board: m[2] })
      }
    }
  }
  return out
}

// ---------------------------------------------------------------------------
// Pages, boards and themes: what the pane's pickers offer. The same reading
// of kaku's answers as the VS Code extension's (vscode/src/cli.ts).

export type Target = { kind: 'page' | 'board'; id: string; name: string; page?: string }

/** The pages and boards `kaku F.kaku --list` prints, in order. */
export function parseList(stdout: string): Target[] {
  const out: Target[] = []
  let page: string | undefined
  for (const line of stdout.split(/\r?\n/)) {
    let m = /^page\s+(\S+)\s+(.*)$/.exec(line)
    if (m) {
      page = m[2]
      out.push({ kind: 'page', id: m[1] as string, name: m[2] as string })
      continue
    }
    m = /^\s+board\s+(\S+)\s+(.*?)\s+\(\d+x\d+\)$/.exec(line)
    if (m) out.push({ kind: 'board', id: m[1] as string, name: m[2] as string, page })
  }
  return out
}

const THEME_LINE = /^theme\s+(?:"((?:[^"\\]|\\.)*)"|(\S+))(.*)$/gm
const themeName = (m: RegExpMatchArray) =>
  m[1] !== undefined ? m[1].replace(/\\(.)/g, '$1') : (m[2] as string)

/** The theme names a drawing defines (`theme [GROUP/]NAME sets=...`). */
export function parseThemes(text: string): string[] {
  const names: string[] = []
  for (const m of text.matchAll(THEME_LINE)) {
    const name = themeName(m)
    if (!names.includes(name)) names.push(name)
  }
  return names
}

/** The theme kaku applies when none is chosen: the first marked `active`, else the first. */
export function activeTheme(text: string): string | undefined {
  let first: string | undefined
  for (const m of text.matchAll(THEME_LINE)) {
    const name = themeName(m)
    first ??= name
    if (/(^|\s)active(\s|#|$)/.test(m[3] ?? '')) return name
  }
  return first
}

/** What the pickers chose for a drawing: `''` is the first page, or the active theme. */
export type Choice = { target?: string; theme?: string }

const TARGET_FLAGS = new Set(['-n', '--export-node', '-p', '--page'])

/** The value of the last of `flags` in `args`, which come in pairs. */
function valueOf(args: string[], flags: Set<string>): string | undefined {
  let found: string | undefined
  for (let i = 0; i + 1 < args.length; i += 2) if (flags.has(args[i] as string)) found = args[i + 1]
  return found
}

/** `args` without the pairs of `flags`. */
function without(args: string[], flags: Set<string>): string[] {
  const out: string[] = []
  for (let i = 0; i < args.length; i += 2) {
    if (!flags.has(args[i] as string)) out.push(...args.slice(i, i + 2))
  }
  return out
}

/** The page or board a drawing's own args show, by its id from the list when it is one; '' for none. */
export function shownTarget(args: string[], targets: Target[]): string {
  const own = valueOf(args, TARGET_FLAGS) ?? ''
  return targets.find(t => t.id === own || t.name === own)?.id ?? own
}

/** The theme a drawing's own args apply; '' for the active one. */
export const shownTheme = (args: string[]) => valueOf(args, new Set(['--theme'])) ?? ''

/**
 * A drawing's args with the pickers' choice in place of its own page, board
 * or theme. A choice the drawing no longer has (a board removed, a theme
 * renamed) is dropped: the first page, the active theme.
 */
export function chosenArgs(args: string[], choice: Choice, targets: Target[], themes: string[]): string[] {
  let out = args
  if (choice.target !== undefined) {
    const own = valueOf(args, TARGET_FLAGS)
    const isThere = targets.some(t => t.id === choice.target) || choice.target === own
    out = without(out, TARGET_FLAGS)
    if (choice.target !== '' && isThere) out = [...out, '-n', choice.target]
  }
  if (choice.theme !== undefined) {
    out = without(out, new Set(['--theme']))
    if (choice.theme !== '' && themes.includes(choice.theme)) out = [...out, '--theme', choice.theme]
  }
  return out
}

/** Which drawing a shot is, for keeping the pickers' choice with it. */
export function drawingKey(shot: Shot): string {
  if (shot.file !== undefined) return shot.file
  let h = 5381
  for (let i = 0; i < (shot.source ?? '').length; i++) h = ((h * 33) ^ (shot.source as string).charCodeAt(i)) >>> 0
  return `${shot.name ?? 'drawing.kaku'}#${h.toString(36)}`
}

// ---------------------------------------------------------------------------
// Rendering

type Pic =
  | { kind: 'svg'; svg: string; width: number; height: number }
  | { kind: 'png'; png: string; width: number; height: number }
  | { kind: 'error'; message: string }

type Want = 'png' | 'svg'

let kakuBin = 'kaku'
/** The session's working directory, which relative paths are under. */
let root = ''
/** Whether a picture opened here reaches the person: not over SSH. */
let isLocal = true
let outlines: Promise<boolean> | undefined
let scratch: Promise<string> | undefined
let serial = 0
const made = new Map<string, Promise<Pic>>()

function run($: $, shot: Shot, extra: string[]) {
  const input =
    shot.source !== undefined
      ? ['-', '--stdin-filename', shot.name ?? 'drawing.kaku']
      : [shot.file ?? '']
  return $.process.run([kakuBin, ...input, ...shot.args, ...extra], {
    stdin: shot.source,
    timeoutMs: 120_000,
  })
}

function problem(stderr: string): Pic {
  const lines = stderr.trim().split('\n').filter(l => !l.startsWith('warning:'))
  return { kind: 'error', message: lines.slice(0, 6).join('\n') || 'kaku failed' }
}

/** Whether this kaku writes SVG text as outlines (0.1.7 and later). */
function canOutline($: $): Promise<boolean> {
  outlines ??= $.process
    .run([kakuBin, '--help'])
    .then(r => r.stdout.includes('--outline-text'))
    .catch(() => false)
  return outlines
}

function folder($: $): Promise<string> {
  scratch ??= $.process.run(['mktemp', '-d', '-t', 'kaku-pictures']).then(r => r.stdout.trim())
  return scratch
}

const B64 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/'

/** The first bytes of base64 text. */
function bytes(b64: string, count: number): number[] {
  const out: number[] = []
  for (let i = 0; out.length < count && i + 3 < b64.length; i += 4) {
    const n = [0, 1, 2, 3].reduce((acc, k) => acc * 64 + Math.max(0, B64.indexOf(b64[i + k] as string)), 0)
    out.push((n >> 16) & 255, (n >> 8) & 255, n & 255)
  }
  return out
}

/** A PNG's width and height, from its header. */
export function pngSize(b64: string): [number, number] {
  const b = bytes(b64, 24)
  const u32 = (at: number) => ((b[at] ?? 0) * 2 ** 24) + ((b[at + 1] ?? 0) << 16) + ((b[at + 2] ?? 0) << 8) + (b[at + 3] ?? 0)
  return [u32(16), u32(20)]
}

/** An SVG's size in its own units, from its root element. */
export function svgSize(svg: string): { width: number; height: number } {
  const root = /<svg\b[^>]*>/.exec(svg)?.[0] ?? ''
  const attr = (name: string) => Number.parseFloat(new RegExp(`\\s${name}="([\\d.]+)`).exec(root)?.[1] ?? '')
  let width = attr('width')
  let height = attr('height')
  if (!(width > 0 && height > 0)) {
    const box = /viewBox="[\d.-]+[\s,]+[\d.-]+[\s,]+([\d.]+)[\s,]+([\d.]+)/.exec(root)
    width = Number(box?.[1] ?? 300)
    height = Number(box?.[2] ?? 150)
  }
  return { width, height }
}

async function png($: $, shot: Shot, extra: string[]): Promise<Pic> {
  const out = `${await folder($)}/${++serial}.png`
  const ran = await run($, shot, [...extra, '-t', 'png', '-e', out])
  if (ran.exitCode !== 0) return problem(ran.stderr)
  const { base64 } = await $.fs.read(out, { as: 'bytes' })
  void $.fs.remove(out).catch(() => undefined)
  const [width, height] = pngSize(base64)
  return { kind: 'png', png: base64, width, height }
}

/** A PNG of the drawing, enlarged when it is small (pixel art, icons). */
async function sharpPng($: $, shot: Shot, longest = 1200): Promise<Pic> {
  const pic = await png($, shot, [`--preview=${longest}`])
  if (pic.kind !== 'png') return pic
  const side = Math.max(pic.width, pic.height)
  if (side >= 400) return pic
  return png($, shot, ['-s', String(Math.ceil(400 / Math.max(1, side)))])
}

/** A PNG as an SVG of the drawing's own size, `width` by `height`. */
function wrapped(png: string, width: number, height: number) {
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" ` +
    `viewBox="0 0 ${width} ${height}"><image width="${width}" height="${height}" ` +
    `preserveAspectRatio="none" href="data:image/png;base64,${png}"/></svg>`
  )
}

/**
 * The drawing as an SVG of its own size: vector with outlined text when kaku
 * can and it fits; otherwise a PNG inside, at 2x for sharp text when that
 * fits, then smaller.
 */
async function svg($: $, shot: Shot): Promise<Pic> {
  const plain = await run($, shot, ['-t', 'svg', '-e', '-'])
  if (plain.exitCode !== 0) return problem(plain.stderr)
  const size = svgSize(plain.stdout)
  if (await canOutline($)) {
    const ran = await run($, shot, ['-t', 'svg', '--outline-text', '-e', '-'])
    if (ran.exitCode === 0 && ran.stdout.length <= SVG_LIMIT) return { kind: 'svg', svg: ran.stdout, ...size }
  }
  // A PNG inside, as large as fits: at 2x for sharp text when the drawing is
  // small enough, then smaller until it fits.
  const area = size.width * size.height
  const longest = Math.max(1, size.width, size.height)
  const start = area <= 2_000_000 ? 2 * longest : area <= 4_000_000 ? longest : Math.min(longest, 1000)
  const pic = await shrinking(start, async (side): Promise<Tried<Pic>> => {
    const made = await png($, shot, ['-s', String(side / longest)])
    if (made.kind !== 'png') return { done: made }
    const text = wrapped(made.png, size.width, size.height)
    return { length: text.length, value: { kind: 'svg', svg: text, ...size } }
  })
  return pic ?? { kind: 'error', message: 'The drawing is too large to show here, even small.' }
}

/** The smallest picture worth showing, by its longest side in pixels. */
const MIN_SIDE = 160

/** One try at a size: what it made and how long it came out, or what ends the tries (an error). */
export type Tried<T> = { length: number; value: T } | { done: T }

/**
 * The longest side to try next after one of `side` came out `length` long,
 * over `limit`, for a picture whose length grows as its side to the power
 * `k`: 2 when it grows with the area (a flat drawing), less for a busy one
 * (text, fine detail). With a small margin, so the next try fits.
 */
export const nextSide = (side: number, length: number, limit = SVG_LIMIT, k = 2) =>
  Math.floor(side * (limit / length) ** (1 / k) * 0.97)

/**
 * The value `make` gives at the largest side that fits in `limit`: `start`
 * first, then smaller, down to `MIN_SIDE`; undefined when even that is too
 * long. The first step takes the length to grow with the area; later ones
 * with the power the last two tries showed.
 */
export async function shrinking<T>(
  start: number,
  make: (side: number) => Promise<Tried<T>>,
  limit = SVG_LIMIT,
): Promise<T | undefined> {
  let side = Math.max(MIN_SIDE, Math.round(start))
  let last: { side: number; length: number } | undefined
  for (let i = 0; i < 8; i++) {
    const tried = await make(side)
    if ('done' in tried) return tried.done
    if (tried.length <= limit) return tried.value
    if (side <= MIN_SIDE) return undefined
    const seen = last !== undefined ? Math.log(last.length / tried.length) / Math.log(last.side / side) : 2
    const k = Number.isFinite(seen) ? Math.min(2, Math.max(0.5, seen)) : 2
    last = { side, length: tried.length }
    side = Math.max(MIN_SIDE, Math.min(side - 1, nextSide(side, tried.length, limit, k)))
  }
  return undefined
}

/** The picture of `shot` for a surface, made once per version of it. */
async function picture($: $, want: Want, shot: Shot): Promise<Pic> {
  let stamp = ''
  if (shot.source === undefined && shot.file !== undefined) {
    const stat = await $.fs.stat(shot.file).catch(() => undefined)
    if (stat === undefined) return { kind: 'error', message: `${shot.file} is not there` }
    stamp = String(stat.mtimeMs)
  }
  const key = `${want}\n${stamp}\n${JSON.stringify(shot)}`
  let pic = made.get(key)
  if (pic === undefined) {
    pic = (want === 'png' ? sharpPng($, shot) : svg($, shot)).catch(
      (error: unknown): Pic => ({ kind: 'error', message: String(error) }),
    )
    made.set(key, pic)
    if (made.size > 60) made.delete(made.keys().next().value as string)
  }
  return pic
}

// ---------------------------------------------------------------------------
// Drawing

type Fit = { columns: number; rows: number; px: number; pxHeight: number }

/** The size to draw a picture at, inside `fit`, never enlarging past 2x. */
function sized(pic: { width: number; height: number }, fit: Fit) {
  const scale = Math.min(fit.px / pic.width, fit.pxHeight / pic.height, Math.max(1, 320 / Math.max(pic.width, pic.height)))
  const width = Math.max(1, Math.round(pic.width * scale))
  const height = Math.max(1, Math.round(pic.height * scale))
  // A terminal cell is about twice as tall as it is wide.
  let columns = Math.min(fit.columns, Math.max(1, Math.round(width / 8)))
  let rows = Math.max(1, Math.round((columns * pic.height) / pic.width / 2))
  if (rows > fit.rows) {
    rows = fit.rows
    columns = Math.max(1, Math.round((rows * 2 * pic.width) / pic.height))
  }
  return { width, height, columns: Math.min(255, columns), rows: Math.min(255, rows) }
}

// The element tables differ per surface; a drawing here uses Box, Text and
// one of Image or Svg, which it picks by the surface.
type Ui = {
  surface: string
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  el: any
}

function drawPic(ui: Ui, pic: Pic, fit: Fit, alt: string, isSized = true) {
  const { Text, Image, Svg } = ui.el
  if (pic.kind === 'error') {
    return <Text color="red">{`kaku: ${pic.message}`}</Text>
  }
  const size = sized(pic, fit)
  if (ui.surface === 'terminal') {
    if (pic.kind !== 'png') return <Text dimColor>{alt}</Text>
    return <Image source={{ png: pic.png }} columns={size.columns} rows={size.rows} alt={alt} />
  }
  if (pic.kind !== 'svg') return <Text dimColor>{alt}</Text>
  return isSized ? (
    <Svg source={pic.svg} alt={alt} width={size.width} height={size.height} />
  ) : (
    <Svg source={pic.svg} alt={alt} />
  )
}

const wantFor = (surface: string): Want => (surface === 'terminal' ? 'png' : 'svg')

// ---------------------------------------------------------------------------
// Telling Claude

const PROMPT = `# Pictures with kaku

This session shows kaku drawings as pictures in the chat. kaku renders \`.kaku\` text drawings (one line per shape, indentation for nesting).

- Where you would draw a diagram, sketch, wireframe, layout, chart or any picture in ASCII or box-drawing characters, draw it with kaku instead: call the \`kaku_draw\` tool with the drawing's source. The person sees the picture under the call and you get the image back to check it; fix what looks wrong and draw again. Keep plain text for what is text by nature: a file tree, a table, a diff, a command.
- Before your first drawing in a session, learn the format: load the kaku skill if one is listed, and for a drawing like these take its quick-diagram path (one short reference, not the whole guide); otherwise read https://github.com/loalf/kaku/blob/master/docs/kaku.md. Keep these drawings small and plain: one board, sized to its content, readable at about 600 px wide.
- When the person asks for options or alternatives (two headers, three logos), write each one to its own \`.kaku\` file, then ask with AskUserQuestion and put each option's file path in that option's description (\`path/to/header-a.kaku\`, or \`path.kaku#Board\` for one board of a file). Each option's picture is drawn above the choices, so the person picks by looking.
- A \`kaku\` command that renders a \`.kaku\` file (\`kaku d.kaku -e d.png\`, \`kaku check d.kaku\`) shows its picture under the command too: no need to describe what it looks like. A drawing the person asked to keep goes in a file in their project; one that only illustrates an answer needs no file.`

const DESCRIPTION = `Draw a kaku drawing and show it to the person as a picture in the chat; you get the rendered image back to check it. kaku renders \`.kaku\` text drawings (one line per shape, indentation for nesting).

Use it wherever you would draw ASCII or box-drawing art: diagrams, flows, architecture, sketches, wireframes, layouts, charts, pixel art. Keep plain text for what is text by nature (a file tree, a table, a diff). Give \`source\` (the .kaku text) or \`file\` (a .kaku path), and optionally \`board\` or \`theme\`. Lint problems come back as text: fix errors and draw again; fix what looks wrong in the image too.

Before your first drawing in a session, learn the format: load the kaku skill if one is listed (for a diagram, sketch or chart, its quick-diagram path is enough), otherwise read https://github.com/loalf/kaku/blob/master/docs/kaku.md. Keep explanatory drawings small and plain: one board sized to its content, readable at about 600 px wide. One that only illustrates an answer needs no file; one the person asked to keep goes in a .kaku file in their project.

Offering options to choose from (two headers, three logos): write each to its own .kaku file, then ask with AskUserQuestion and put each option's file path in its description (\`path/header-a.kaku\`, or \`path.kaku#Board\` for one board of a file). Each option's picture is drawn above the choices. A \`kaku\` command that renders a .kaku file also shows its picture under the command.`

// ---------------------------------------------------------------------------
// Helpers the hooks share

/** Keep the picture for the call's card, and show the drawing in the pane. */
async function remember($: $, id: string | undefined, shot: Shot) {
  if (id !== undefined) {
    await update($, cards, all => {
      const kept = Object.entries(all).slice(-(KEEP_CARDS - 1))
      return Object.fromEntries([...kept, [id, shot]])
    })
  }
  await show($, shot.file !== undefined ? { file: shot.file, args: shot.args, title: shot.title } : shot)
}

/**
 * The pane shows `shot`. Moved to another drawing, the pickers start again
 * from its defaults; the same drawing keeps what they chose.
 */
async function show($: $, shot: Shot) {
  const before = await read($, latest)
  await update($, latest, () => shot)
  if (before === null || drawingKey(before) !== drawingKey(shot)) await update($, picked, () => null)
}

/** A .kaku file written or edited: the pane shows it, the same board of it if it was showing it. */
async function touched($: $, path: string | undefined, ran: { deny?: string; isError?: boolean }) {
  if (ran.deny === undefined && ran.isError !== true && path?.endsWith('.kaku')) {
    const file = under(root, path)
    const before = await read($, latest)
    await show($, { file, args: before?.file === file ? before.args : [], title: base(path) })
  }
}

type Choices = { targets: Target[]; themes: string[]; active?: string }
const listed = new Map<string, Promise<Choices>>()

/** The pages, boards and themes of `shot`'s drawing, read once per version of it. */
async function choices($: $, shot: Shot): Promise<Choices> {
  let stamp = ''
  if (shot.source === undefined && shot.file !== undefined) {
    const stat = await $.fs.stat(shot.file).catch(() => undefined)
    if (stat === undefined) return { targets: [], themes: [] }
    stamp = String(stat.mtimeMs)
  }
  const key = `${stamp}\n${drawingKey(shot)}`
  let got = listed.get(key)
  if (got === undefined) {
    got = (async (): Promise<Choices> => {
      const text = shot.source ?? (await $.fs.read(shot.file ?? ''))
      const ran = await run($, { ...shot, args: [] }, ['--list'])
      const targets = ran.exitCode === 0 ? parseList(ran.stdout) : []
      // The list has the themes of the files the drawing imports too.
      const from = ran.exitCode === 0 && parseThemes(ran.stdout).length > 0 ? ran.stdout : text
      return { targets, themes: parseThemes(from), active: activeTheme(from) }
    })().catch((): Choices => ({ targets: [], themes: [] }))
    listed.set(key, got)
    if (listed.size > 20) listed.delete(listed.keys().next().value as string)
  }
  return got
}

/** Keep a picker's choice for the drawing the pane shows. */
async function choose($: $, key: string, choice: Choice) {
  await update($, picked, p => ({ ...(p?.key === key ? p : { key }), ...choice }))
}

/** A name for a file, from a drawing's title or path. */
const slug = (text: string) =>
  text.replace(/\.kaku$/, '').replace(/[^A-Za-z0-9._-]+/g, '-').replace(/^-+|-+$/g, '') || 'drawing'

const bigOnes = new Map<string, Promise<string>>()

/**
 * `shot` rendered large to a PNG of its own, for a closer look outside the
 * chat: 2x, and small drawings (pixel art, icons) up to about 2400 px.
 * Made once per version of the drawing; rejects with kaku's error.
 */
async function bigPng($: $, shot: Shot): Promise<string> {
  let stamp = ''
  if (shot.source === undefined && shot.file !== undefined) {
    stamp = String((await $.fs.stat(shot.file)).mtimeMs)
  }
  const key = `${stamp}\n${JSON.stringify(shot)}`
  let made = bigOnes.get(key)
  if (made === undefined) {
    made = (async () => {
      const name = slug(shot.title ?? base(shot.file ?? shot.name ?? 'drawing'))
      const out = `${await folder($)}/${++serial}-${name}.png`
      let ran = await run($, shot, ['-s', '2', '--preview=3200', '-t', 'png', '-e', out])
      if (ran.exitCode === 0) {
        const { base64 } = await $.fs.read(out, { as: 'bytes', length: 32 })
        const side = Math.max(...pngSize(base64))
        if (side > 0 && side < 1200) {
          const scale = Math.min(64, Math.ceil((2 * 1200) / side))
          ran = await run($, shot, ['-s', String(scale), '-t', 'png', '-e', out])
        }
      }
      if (ran.exitCode !== 0) throw new Error(ran.stderr.trim().split('\n')[0] ?? 'kaku failed')
      return out
    })()
    made.catch(() => bigOnes.delete(key))
    bigOnes.set(key, made)
    if (bigOnes.size > 40) bigOnes.delete(bigOnes.keys().next().value as string)
  }
  return made
}

/**
 * Open `shot` large on this machine, where it can be zoomed: in a VS Code
 * tab from VS Code, in the system's viewer elsewhere.
 */
async function openPicture($: $, surface: string, shot: Shot) {
  let out: string
  try {
    out = await bigPng($, shot)
  } catch (error) {
    $.ui.toast(`kaku could not draw it: ${String(error)}`)
    return
  }
  // VS Code on a Mac: LaunchServices hands the file to the running app (by the
  // bundle id macOS gives its processes, so a fork's too), which opens it as a
  // tab of its last window. No CLI is started, so no instance flashes by.
  const onMac = [
    'sh',
    '-c',
    '[ -n "$__CFBundleIdentifier" ] || exit 1; exec open -b "$__CFBundleIdentifier" "$1"',
    'sh',
    out,
  ]
  // Elsewhere `code -r` does it. Claude Code runs inside VS Code's extension
  // host, and `code` started with its VSCODE_* and ELECTRON_* variables opens
  // an instance of its own: unset them.
  const inVsCode = [
    'sh',
    '-c',
    'for v in $(env | grep -oE "^(VSCODE|ELECTRON)_[A-Za-z0-9_]+"); do unset "$v"; done; exec code -r "$1"',
    'sh',
    out,
  ]
  const tries =
    surface === 'vscode'
      ? [onMac, inVsCode, ['xdg-open', out]]
      : [['open', out], ['xdg-open', out]]
  for (const argv of tries) {
    const opened = await $.process.run(argv).catch(() => undefined)
    if (opened?.exitCode === 0) return
  }
  $.ui.toast(`Saved the picture to ${out}`)
}

/**
 * An Open button, where a picture opened on this machine reaches the person:
 * VS Code, the desktop app and a local terminal; not a phone, not over SSH.
 */
function opener(ui: Ui, $: $, key: string, shot: Shot) {
  if (ui.surface === 'mobile' || !isLocal) return null
  const { Button } = ui.el
  return <Button key={key} plain dimColor label="Open ↗" onPress={() => openPicture($, ui.surface, shot)} />
}

/** Show proposal `index` of question `id` large. */
async function setFocus($: $, id: string, index: number) {
  await update($, focus, all => ({ ...all, [id]: index }))
}

/** Show the pictures of `id` fitted, or at 100%. */
async function setZoom($: $, id: string, to: 'fit' | 'full') {
  await update($, zoom, all => ({ ...all, [id]: to }))
}

/** The room a picture is fitted to above a question or under a call. */
const ROOM = { columns: 40, rows: 40, px: 640, pxHeight: 360 }

/** Whether fitting `pic` into the room shrinks it: then 100% is worth offering. */
const shrinks = (pic: Pic) => pic.kind !== 'error' && (pic.width > ROOM.px || pic.height > ROOM.pxHeight)

/** Fit | 100%, quiet buttons, the one in use at full strength. */
function zoomer(ui: Ui, $: $, id: string, at: 'fit' | 'full') {
  const { Box, Button } = ui.el
  return (
    <Box flexDirection="row" gap={1}>
      <Button key="zoom-fit" plain dimColor={at !== 'fit'} label="Fit" onPress={() => setZoom($, id, 'fit')} />
      <Button key="zoom-full" plain dimColor={at !== 'full'} label="100%" onPress={() => setZoom($, id, 'full')} />
    </Box>
  )
}

/**
 * A picture fitted to the room, or at its own size, scrolling sideways when
 * wider than the room.
 */
function view(ui: Ui, pic: Pic, at: 'fit' | 'full', alt: string) {
  const { Box, Svg } = ui.el
  if (at === 'full' && pic.kind === 'svg') {
    return (
      <Box overflowX="scroll">
        <Svg source={pic.svg} alt={alt} width={Math.round(pic.width)} height={Math.round(pic.height)} />
      </Box>
    )
  }
  return drawPic(ui, pic, ROOM, alt)
}

const SHOW_HINT = '<file.kaku> [board] [--theme NAME]'

/**
 * The pane's pickers: the page or board shown, and the theme. A choice is
 * kept for the drawing (`key`) and redraws the pane.
 */
function pickers(ui: Ui, $: $, key: string, args: string[], lists: Choices) {
  const { Box, Select } = ui.el
  const target = shownTarget(args, lists.targets)
  const targets = [
    { value: '', label: 'First page' },
    ...lists.targets.map(t => ({ value: t.id, label: t.kind === 'page' ? t.name : `${t.page ?? ''} / ${t.name}` })),
  ]
  // A part of a board, or a name kaku finds that the list does not: as given.
  if (!targets.some(t => t.value === target)) targets.push({ value: target, label: target })
  const theme = shownTheme(args)
  const themes = [
    { value: '', label: lists.active !== undefined ? `Active (${lists.active})` : 'Active theme' },
    ...lists.themes.map(t => ({ value: t, label: t })),
  ]
  if (!themes.some(t => t.value === theme)) themes.push({ value: theme, label: theme })
  return (
    <Box flexDirection="row" gap={2} flexWrap="wrap">
      {lists.targets.length > 1 && (
        <Select
          key="target"
          label="Show"
          options={targets}
          value={target}
          onSelect={(value: string) => void choose($, key, { target: value })}
        />
      )}
      {lists.themes.length > 0 && (
        <Select
          key="theme"
          label="Theme"
          options={themes}
          value={theme}
          onSelect={(value: string) => void choose($, key, { theme: value })}
        />
      )}
    </Box>
  )
}

type Asked = {
  surface: string
  requestId: string
  props: { questions: unknown[] }
  viewport?: { columns: number }
}
/**
 * Each proposal's picture above the question's own drawing (`node`): stacked
 * when they are wide (headers, banners), side by side otherwise. Each can be
 * enlarged in place, which folds the others into their labels, and opened
 * on this machine where that reaches the person.
 */
async function proposalsTree($: $, e: Asked, el: Ui['el'], node: unknown, isSized: boolean) {
  const found = proposals(e.props.questions)
  const shots: Shot[] = found.map(p => ({
    file: under(root, p.file),
    args: p.board !== undefined ? ['-n', p.board] : [],
    title: p.label || base(p.file),
  }))
  const pics = await Promise.all(shots.map(shot => picture($, wantFor(e.surface), shot)))
  const focused = (await read($, focus))[e.requestId]
  const big = focused !== undefined && focused < found.length ? focused : undefined
  const isWide = pics.every(pic => pic.kind === 'error' || pic.width >= 1.8 * pic.height)
  const ui: Ui = { surface: e.surface, el }
  const { Box, Text, Button } = ui.el
  const n = Math.max(1, found.length)
  const label = (i: number) => `${i + 1}. ${found[i]?.label ?? ''}`
  if (e.surface === 'terminal') {
    // The terminal gives a question 12 rows above it, counts pictures side
    // by side as more than their own rows and takes no Button there: so
    // thumbnails, their labels, and the pane for a larger look.
    const width = (e.viewport?.columns ?? 80) - 4
    const fit = isWide
      ? { columns: Math.min(width, 120), rows: Math.max(1, Math.floor(6 / n)), px: 4000, pxHeight: 4000 }
      : { columns: Math.max(8, Math.min(Math.floor(width / n) - 2, 48)), rows: Math.max(2, Math.floor(6 / n)), px: 400, pxHeight: 200 }
    return (
      <Box flexDirection="column">
        <Box flexDirection={isWide ? 'column' : 'row'} gap={isWide ? 0 : 2}>
          {found.map((_, i) => drawPic(ui, pics[i] as Pic, fit, label(i)))}
        </Box>
        <Text bold>{found.map((_, i) => label(i)).join('   ')}</Text>
        <Text dimColor>/kaku-pane shows them larger</Text>
        {node}
      </Box>
    )
  }

  // The proposal shown large, its zoom and actions; the others as tabs.
  const active = big ?? 0
  const pic = pics[active] as Pic
  const at = (await read($, zoom))[e.requestId] === 'full' ? 'full' : 'fit'
  const thumb = {
    columns: 20,
    rows: 10,
    px: Math.max(80, Math.floor(600 / n) - 24),
    pxHeight: 90,
  }
  return (
    <Box flexDirection="column" gap={1}>
      <Box flexDirection="row" justifyContent="space-between" alignItems="center">
        <Text bold>{label(active)}</Text>
        <Box flexDirection="row" gap={2} alignItems="center">
          {shrinks(pic) && zoomer(ui, $, e.requestId, at)}
          {pic.kind !== 'error' && opener(ui, $, 'open', shots[active] as Shot)}
        </Box>
      </Box>
      {view(ui, pic, at, label(active))}
      {n > 1 && (
        <Box flexDirection="row" gap={1}>
          {found.map((_, i) => (
            <Box
              flexDirection="column"
              gap={1}
              padding={1}
              borderStyle="round"
              borderColor={i === active ? 'cyan' : 'gray'}
              borderDimColor={i !== active}
            >
              {drawPic(ui, pics[i] as Pic, thumb, label(i))}
              <Button
                key={`tab-${i}`}
                plain
                dimColor={i !== active}
                label={label(i)}
                onPress={() => setFocus($, e.requestId, i)}
              />
            </Box>
          ))}
        </Box>
      )}
      {node}
    </Box>
  )
}

// ---------------------------------------------------------------------------

export const register: Register = (on, options) => {
  if (typeof options.kakuPath === 'string' && options.kakuPath !== '') kakuBin = options.kakuPath
  let seen = ''

  on('session.start', async ($, e, next) => {
    root = await $.session.root().catch(() => e.cwd)
    const ssh = await $.process.run(['sh', '-c', 'printf %s "$SSH_CONNECTION"']).catch(() => undefined)
    isLocal = ssh === undefined || ssh.stdout.trim() === ''
    await $.command.register({
      name: 'kaku-show',
      description: 'Show a .kaku drawing as a picture in the chat',
      argumentHint: SHOW_HINT,
    })
    await $.command.register({
      name: 'kaku-pane',
      description: 'Open a pane that shows the latest kaku drawing as it changes',
    })
    await $.tool.register({
      name: TOOL,
      title: 'kaku',
      description: DESCRIPTION,
      isDeferred: false,
      inputSchema: {
        type: 'object',
        properties: {
          source: { type: 'string', description: 'The .kaku drawing to draw.' },
          file: { type: 'string', description: 'A .kaku file to draw instead, relative to the working directory or absolute.' },
          board: { type: 'string', description: 'Draw only this board (its name).' },
          theme: { type: 'string', description: 'Draw in this theme of the drawing.' },
          caption: { type: 'string', description: 'A few words saying what the drawing shows.' },
        },
      },
    })
    // The pane follows its file: a change on disk draws it again.
    $.clock.every(1500, () => {
      void (async () => {
        const shot = await read($, latest)
        if (shot?.file === undefined) return
        const stat = await $.fs.stat(shot.file).catch(() => undefined)
        const stamp = `${shot.file}:${stat?.mtimeMs ?? 0}`
        if (stamp !== seen) {
          const isFirst = seen === ''
          seen = stamp
          if (!isFirst) await update($, tick, n => n + 1)
        }
      })().catch(() => undefined)
    })
    return next(e)
  })

  on('prompt.compose', async ($, e, next) => {
    const composed = await next(e)
    if (!e.tools.some(t => t.endsWith(TOOL))) return composed
    return {
      sections: [...composed.sections, { id: 'kaku:pictures', text: PROMPT, scope: 'session' as const }],
    }
  })

  // The tool: lint, render, show; the model gets the picture back.
  on('tool.run', { tool: 'mcp__kaku__kaku_draw' }, async ($, e) => {
    const input = e as unknown as { source?: string; file?: string; board?: string; theme?: string; caption?: string; tool_use_id?: string }
    const args = [
      ...(input.board ? ['-n', input.board] : []),
      ...(input.theme ? ['--theme', input.theme] : []),
    ]
    let shot: Shot
    if (input.source !== undefined && input.source.trim() !== '') {
      shot = { source: input.source, name: `${root}/drawing.kaku`, args, title: input.caption }
    } else if (input.file !== undefined) {
      const file = under(root, input.file)
      const source = await $.fs.read(file).catch(() => undefined)
      if (source === undefined) return { deny: `${input.file} could not be read.` }
      shot = { source, name: file, args, title: input.caption ?? base(file) }
    } else {
      return { deny: 'Give `source` (a .kaku drawing) or `file` (a .kaku path).' }
    }
    const lint = await $.process.run(
      [kakuBin, 'lint', '-', '--stdin-filename', shot.name ?? 'drawing.kaku'],
      { stdin: shot.source },
    )
    const pic = await sharpPng($, shot, 800)
    if (pic.kind !== 'png') {
      return { deny: `kaku could not draw it:\n${(lint.stdout + lint.stderr).trim() || (pic.kind === 'error' ? pic.message : '')}` }
    }
    await remember($, input.tool_use_id, shot)
    const notes = lint.stdout.trim()
    return {
      result: `Drawn and shown to the person (${pic.width}x${pic.height} px).${notes ? `\n${notes}` : ''}`,
      content: [
        { type: 'text', text: `Drawn and shown to the person (${pic.width}x${pic.height} px).${notes ? `\n${notes}` : ''}` },
        { type: 'image', source: { type: 'base64', media_type: 'image/png', data: pic.png } },
      ],
    }
  }).catch(($, e, next) =>
    next.called ? next(e) : { deny: 'kaku could not draw it; try again, or render with the kaku command.' },
  )

  // A kaku render in the shell: keep the drawing as it was, for its card.
  on('tool.call', { tool: 'Bash' }, async ($, e, next) => {
    const ran = await next(e)
    if (ran.deny !== undefined || ran.isError === true) return ran
    const found = kakuRenders(e.command).at(-1)
    if (found === undefined) return ran
    const file = under(found.cwd !== undefined ? under(root, found.cwd) : root, found.file)
    const source = await $.fs.read(file).catch(() => undefined)
    if (source === undefined) return ran
    await remember($, e.tool_use_id, { source, name: file, args: found.args, title: base(file) })
    return ran
  }).catch(($, e, next) => next(e))

  // A question that offers proposals: the pane shows them while it is open.
  on('tool.call', { tool: 'AskUserQuestion' }, async ($, e, next) => {
    const found = proposals((e as unknown as { questions?: unknown[] }).questions ?? [])
    if (found.length === 0) return next(e)
    await update($, asking, () => ({
      labels: found.map(p => p.label),
      shots: found.map(p => ({
        file: under(root, p.file),
        args: p.board !== undefined ? ['-n', p.board] : [],
        title: p.label || base(p.file),
      })),
    }))
    try {
      return await next(e)
    } finally {
      await update($, asking, () => null)
    }
  }).catch(($, e, next) => next(e))

  // A .kaku file written or edited: the pane shows it.
  on('tool.call', { tool: 'Write' }, async ($, e, next) => {
    const ran = await next(e)
    await touched($, e.file_path, ran)
    return ran
  }).catch(($, e, next) => next(e))
  on('tool.call', { tool: 'Edit' }, async ($, e, next) => {
    const ran = await next(e)
    await touched($, e.file_path, ran)
    return ran
  }).catch(($, e, next) => next(e))

  // The card under a call that drew.
  on('ui.render', { component: 'ToolUse' }, async ($, e, next) => {
    if (e.props.isRunning || e.props.isErrored) return next(e)
    const shot = (await read($, cards))[e.props.tool_use_id]
    if (shot === undefined) return next(e)
    const isOurs = e.props.tool.endsWith(TOOL)
    // Our tool's row names the drawing, not its whole source.
    const row = await next(
      isOurs && e.props.isExpanded !== true
        ? { ...e, props: { ...e.props, input: { caption: shot.title ?? 'drawing' } } }
        : e,
    )
    const pic = await picture($, wantFor(e.surface), shot)
    const ui = { surface: e.surface, el: $.ui.resolve(e) }
    const { Box } = ui.el
    const id = e.props.tool_use_id
    if (e.surface === 'terminal') {
      // The terminal: the picture as wide as the row allows, and Open.
      const columns = Math.max(10, Math.min((e.viewport?.columns ?? 80) - 6, 72))
      return (
        <Box flexDirection="column">
          {row}
          <Box paddingLeft={2} flexDirection="column">
            {drawPic(ui, pic, { columns, rows: 24, px: 560, pxHeight: 440 }, shot.title ?? 'kaku drawing')}
            {pic.kind !== 'error' && opener(ui, $, 'open', shot)}
          </Box>
        </Box>
      )
    }
    const at = (await read($, zoom))[id] === 'full' ? 'full' : 'fit'
    const hasControls = pic.kind !== 'error' && (shrinks(pic) || (e.surface !== 'mobile' && isLocal))
    return (
      <Box flexDirection="column" {...(e.surface === 'mobile' ? { borderStyle: 'round' } : {})}>
        {row}
        <Box paddingLeft={2} flexDirection="column" gap={1}>
          {view(ui, pic, at, shot.title ?? 'kaku drawing')}
          {hasControls && (
            <Box flexDirection="row" gap={2} alignItems="center">
              {shrinks(pic) && zoomer(ui, $, id, at)}
              {opener(ui, $, 'open', shot)}
            </Box>
          )}
        </Box>
      </Box>
    )
  })

  // Proposals: each option's drawing above the choices.
  on('ui.render', { component: 'AskUserQuestion' }, async ($, e, next) => {
    if (proposals(e.props.questions).length === 0) return next(e)
    return proposalsTree($, e, $.ui.resolve(e), await next(e), true)
  }).catch(async ($, e, next) => {
    // A surface that takes no size for a picture here: draw them unsized.
    if (proposals(e.props.questions).length === 0) return next(e)
    return proposalsTree($, e, $.ui.resolve(e), await next(e), false)
  })

  // The pane.
  on('ui.render', { component: 'Pane', requestId: PANE }, async ($, e) => {
    const shot = await read($, latest)
    const asked = await read($, asking)
    await read($, tick)
    const ui = { surface: e.surface, el: $.ui.resolve(e) }
    const { Box, Text } = ui.el
    if (asked !== null && asked.shots.length > 0) {
      // A question offers proposals: all of them, one under the other.
      const pics = await Promise.all(asked.shots.map(s => picture($, wantFor(e.surface), s)))
      const columns = Math.max(10, e.props.bodyColumns - 2)
      const each = Math.max(3, Math.floor(((e.viewport?.rows ?? 30) - 4) / asked.shots.length) - 2)
      const fit = { columns, rows: each, px: columns * 8, pxHeight: each * 16 }
      return (
        <Box flexDirection="column" gap={1}>
          {asked.shots.map((s, i) => (
            <Box flexDirection="column">
              <Box flexDirection="row" gap={2}>
                <Text bold>{`${i + 1}. ${asked.labels[i] ?? ''}`}</Text>
                {(pics[i] as Pic).kind !== 'error' && opener(ui, $, `open-${i}`, s)}
              </Box>
              {drawPic(ui, pics[i] as Pic, fit, `${i + 1}. ${asked.labels[i] ?? ''}`)}
            </Box>
          ))}
        </Box>
      )
    }
    if (shot === null) {
      return <Text dimColor>No kaku drawing yet. Render, write or draw one and it shows here.</Text>
    }
    // The drawing with what the pickers chose for it.
    const key = drawingKey(shot)
    const pick = await read($, picked)
    const choice: Choice = pick?.key === key ? pick : {}
    const lists = await choices($, shot)
    const shown: Shot = { ...shot, args: chosenArgs(shot.args, choice, lists.targets, lists.themes) }
    const pic = await picture($, wantFor(e.surface), shown)
    const hasPickers = lists.targets.length > 1 || lists.themes.length > 0
    const columns = Math.max(10, e.props.bodyColumns - 2)
    const rows = Math.max(4, (e.viewport?.rows ?? 30) - (hasPickers ? 8 : 6))
    const fit = { columns, rows, px: columns * 8, pxHeight: rows * 16 }
    return (
      <Box flexDirection="column">
        <Box flexDirection="row" gap={2}>
          <Text dimColor>{shot.file ?? shot.title ?? 'drawing'}</Text>
          {pic.kind !== 'error' && opener(ui, $, 'open', shown)}
        </Box>
        {hasPickers && pickers(ui, $, key, shown.args, lists)}
        {drawPic(ui, pic, fit, shot.title ?? 'kaku drawing')}
      </Box>
    )
  })

  on('command.run', { command: 'kaku-pane' }, async $ => {
    const { isPlaced } = await $.ui.open({ id: PANE, title: 'kaku' })
    return { text: isPlaced ? 'The kaku pane is open.' : 'This surface shows no panes.', isTextDisplayOnly: true }
  })

  on('command.run', { command: 'kaku-show' }, async ($, e) => {
    const given = showArgs(e.args)
    const { file, board, theme } = given
    if (file === undefined || file === '') return { text: `Usage: /kaku-show ${SHOW_HINT}`, isTextDisplayOnly: true }
    const path = under(root, file)
    if (!(await $.fs.exists(path))) return { text: `${file} is not there.`, isTextDisplayOnly: true }
    // The pane shows it too, opened if it was not (a surface may have none),
    // its pickers starting from the board and theme asked for.
    await show($, { file: path, args: showOptions(given), title: base(path) })
    await update($, picked, () => null)
    await $.ui.open({ id: PANE, title: 'kaku' }).catch(() => undefined)
    return { text: [file, board, theme].filter(Boolean).join(' — '), isTextDisplayOnly: true }
  })

  // /kaku-show's output row: the picture under the file's name.
  on('ui.render', { component: 'CommandOutput' }, async ($, e, next) => {
    if (e.props.command !== 'kaku-show' || e.props.isErrored) return next(e)
    const given = showArgs(e.props.args)
    const { file } = given
    if (file === undefined || !file.endsWith('.kaku')) return next(e)
    const row = await next(e)
    const shot: Shot = { file: under(root, file), args: showOptions(given), title: base(file) }
    const pic = await picture($, wantFor(e.surface), shot)
    const ui = { surface: e.surface, el: $.ui.resolve(e) }
    const { Box } = ui.el
    const columns = Math.max(10, Math.min((e.viewport?.columns ?? 80) - 4, 80))
    return (
      <Box flexDirection="column">
        {row}
        {drawPic(ui, pic, { columns, rows: 28, px: 640, pxHeight: 520 }, base(file))}
        {pic.kind !== 'error' && opener(ui, $, 'open', shot)}
      </Box>
    )
  })
}

import { expect, test } from 'claude-code/testing'

import {
  activeTheme,
  chosenArgs,
  drawingKey,
  kakuRenders,
  parseList,
  parseThemes,
  nextSide,
  pngSize,
  proposals,
  showArgs,
  shrinking,
  svgSize,
  words,
} from '../hooks/register'

// A 1x1 PNG.
const PNG =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='
// A wide drawing, as a header is: fitting it shrinks it.
const SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="72" viewBox="0 0 1440 72"><path d="M0 0h10v10z"/></svg>'
const SOURCE = 'board Pixel 20x20 white\n  rect A 2,2 4x4 #e33\n'
// A drawing with two pages and two themes, and what `kaku --list` prints for it.
const THEMED = 'theme Mode/Light sets=Core,Light\ntheme Mode/Dark sets=Core,Dark active\nboard Pixel 20x20\n'
const LIST = [
  'page  p1  Foundations',
  '  board  b1  Colours  (400x300)',
  'page  p2  Components',
  '  board  b2  Button  (120x40)',
  '  board  b3  Card  (300x200)',
  '',
].join('\n')

// The engine beneath: kaku, the files, and a Bash call that succeeds.
// deno-lint-ignore no-explicit-any
const engine = (
  on: any,
  runs: string[][] = [],
  failing = false,
  call?: (hook$: any) => unknown,
  refuses: (argv: string[]) => boolean = () => false,
  source = SOURCE,
) => {
  on('session.start', (_: unknown, e: { cwd: string }) => ({ cwd: e.cwd }))
  on('command.register', (_: unknown, e: { name: string }) => ({ value: { command: e.name } }))
  on('tool.register', (_: unknown, e: { name: string }) => ({ value: { tool: e.name } }))
  on('session.root', () => ({ value: '/work' }))
  on('process.run', (_: unknown, e: { argv: string[] }) => {
    runs.push([...e.argv])
    const ok = { exitCode: 0, stdout: '', stderr: '', isStdoutTruncated: false, isStderrTruncated: false }
    if (refuses(e.argv)) return { value: { ...ok, exitCode: 1 } }
    if (failing && e.argv[0] !== 'mktemp' && !e.argv.includes('--help')) {
      return { value: { ...ok, exitCode: 1, stderr: '/work/drawing.kaku:1: error: unknown keyword' } }
    }
    if (e.argv.includes('--help')) return { value: { ...ok, stdout: '  --outline-text  ...' } }
    if (e.argv.includes('--list')) return { value: { ...ok, stdout: LIST } }
    if (e.argv[0] === 'mktemp') return { value: { ...ok, stdout: '/tmp/kc\n' } }
    if (e.argv.includes('svg')) return { value: { ...ok, stdout: SVG } }
    return { value: ok }
  })
  on('fs.read', (_: unknown, e: { as?: string }) => ({
    value: e.as === 'bytes' ? { base64: PNG } : source,
  }))
  on('fs.remove', () => ({ value: undefined }))
  on('fs.exists', () => ({ value: true }))
  on('fs.stat', () => ({ value: { kind: 'file', size: 10, mtimeMs: 5, isLink: false, version: 1 } }))
  on('tool.call', call ?? (() => ({ result: { stdout: '', stderr: '', interrupted: false } })))
  on('clock.every', () => ({ value: null }))
}

test('takes the @ off a file picked for /kaku-show', () => {
  expect(showArgs('art/logo.kaku')).toEqual({ file: 'art/logo.kaku', board: undefined })
  expect(showArgs('@art/logo.kaku Main')).toEqual({ file: 'art/logo.kaku', board: 'Main' })
  expect(showArgs(`@"my art/logo.kaku" 'Big Board'`)).toEqual({ file: 'my art/logo.kaku', board: 'Big Board' })
  expect(showArgs('')).toEqual({ file: undefined, board: undefined, theme: undefined })
  expect(showArgs('@a.kaku Button --theme Mode/Dark')).toEqual({ file: 'a.kaku', board: 'Button', theme: 'Mode/Dark' })
  expect(showArgs('a.kaku --theme=Dark')).toEqual({ file: 'a.kaku', board: undefined, theme: 'Dark' })
})

test('reads the pages, boards and themes the pickers offer', () => {
  expect(parseList(LIST)).toEqual([
    { kind: 'page', id: 'p1', name: 'Foundations' },
    { kind: 'board', id: 'b1', name: 'Colours', page: 'Foundations' },
    { kind: 'page', id: 'p2', name: 'Components' },
    { kind: 'board', id: 'b2', name: 'Button', page: 'Components' },
    { kind: 'board', id: 'b3', name: 'Card', page: 'Components' },
  ])
  expect(parseThemes(THEMED)).toEqual(['Mode/Light', 'Mode/Dark'])
  expect(activeTheme(THEMED)).toBe('Mode/Dark')
  expect(activeTheme('theme "Big One" sets=A\n')).toBe('Big One')
  expect(activeTheme(SOURCE)).toBe(undefined)
})

test('a choice replaces the drawing\'s own board and theme, unless the drawing lost it', () => {
  const targets = parseList(LIST)
  const themes = ['Mode/Light', 'Mode/Dark']
  const own = ['-n', 'Button', '--theme', 'Mode/Light', '-b', 'none']
  expect(chosenArgs(own, {}, targets, themes)).toEqual(own)
  expect(chosenArgs(own, { target: 'b3', theme: 'Mode/Dark' }, targets, themes)).toEqual([
    '-b', 'none', '-n', 'b3', '--theme', 'Mode/Dark',
  ])
  // The first page and the active theme: no -n, no --theme.
  expect(chosenArgs(own, { target: '', theme: '' }, targets, themes)).toEqual(['-b', 'none'])
  // A board removed, a theme renamed.
  expect(chosenArgs([], { target: 'gone', theme: 'Old' }, targets, themes)).toEqual([])
  // What the drawing's own args named stays choosable, though the list lacks it.
  expect(chosenArgs(['-n', 'Card/Body'], { target: 'Card/Body' }, targets, themes)).toEqual(['-n', 'Card/Body'])
  expect(drawingKey({ file: '/work/a.kaku', args: [] })).toBe('/work/a.kaku')
  expect(drawingKey({ source: 'a', args: [] })).not.toBe(drawingKey({ source: 'b', args: [] }))
})

test('a picture too long for an SVG shrinks until it fits, as large as it can', async () => {
  const LIMIT = 131072
  // Flat: its length goes with the area. Busy: closer to the side, as a
  // 2400x1600 board of 2400 coloured tiles and 300 texts measured.
  const flat = (side: number) => 0.3 * side * side
  const busy = (side: number) => 95000 * (side / 240) ** 1.16
  for (const grows of [flat, busy]) {
    const sides: number[] = []
    const got = await shrinking(2400, async side => {
      sides.push(side)
      return { length: grows(side), value: side }
    })
    expect(got).toBe(sides.at(-1))
    expect(grows(got as number)).toBeLessThanOrEqual(LIMIT)
    // Not much smaller than the largest that fits, in a few tries.
    let best = 2400
    while (grows(best) > LIMIT) best--
    expect(got as number).toBeGreaterThan(best * 0.8)
    expect(sides.length).toBeLessThanOrEqual(4)
  }
  // An error ends the tries; past the smallest worth showing, nothing.
  expect(await shrinking(1000, async () => ({ done: 'error' }))).toBe('error')
  expect(await shrinking(1000, async () => ({ length: LIMIT * 10, value: 1 }))).toBe(undefined)
  expect(nextSide(1000, LIMIT * 4)).toBe(485)
  expect(nextSide(1000, LIMIT * 4, LIMIT, 1)).toBe(242)
})

test('finds the drawings a shell command renders', () => {
  expect(words(`kaku "my drawing.kaku" -n 'Big Board'`)).toEqual(['kaku', 'my drawing.kaku', '-n', 'Big Board'])
  expect(kakuRenders('kaku a.kaku -e a.png -s 2 --theme Dark')).toEqual([
    { file: 'a.kaku', args: ['--theme', 'Dark'], cwd: undefined },
  ])
  expect(kakuRenders('cd art && kaku check pixel.kaku --preview=400 -n=Main')).toEqual([
    { file: 'pixel.kaku', args: ['-n', 'Main'], cwd: 'art' },
  ])
  expect(kakuRenders('./target/debug/kaku -i x.kaku -o x.svg')[0]?.file).toBe('x.kaku')
  expect(kakuRenders('kaku lint a.kaku && kaku describe a.kaku')).toEqual([])
  expect(kakuRenders('ls *.kaku')).toEqual([])
})

test('finds the proposals a question offers', () => {
  const questions = [
    {
      question: 'Which header?',
      options: [
        { label: 'Bold', description: 'Big type. proposals/header-a.kaku' },
        { label: 'Quiet', description: 'See `proposals/header.kaku#Quiet`' },
        { label: 'Neither', description: 'Start again' },
      ],
    },
  ]
  expect(proposals(questions)).toEqual([
    { label: 'Bold', file: 'proposals/header-a.kaku', board: undefined },
    { label: 'Quiet', file: 'proposals/header.kaku', board: 'Quiet' },
  ])
})

test('reads picture sizes', () => {
  expect(pngSize(PNG)).toEqual([1, 1])
  expect(svgSize(SVG)).toEqual({ width: 1440, height: 72 })
  expect(svgSize('<svg viewBox="0 0 40 30">')).toEqual({ width: 40, height: 30 })
})

const ROW = {
  plugin: 'kaku',
  component: 'ToolUse',
  requestId: 't1',
  props: {
    tool_use_id: 't1',
    tool: 'Bash',
    input: { command: 'kaku pixel.kaku -e pixel.png' },
    isRunning: false,
    isErrored: false,
    isInterrupted: false,
    output: { stdout: '', stderr: '', interrupted: false },
  },
} as const

test('a kaku render in the shell gets its picture, on every surface', async ($, on) => {
  const runs: string[][] = []
  engine(on, runs)
  await $.session.start({ cwd: '/work', surface: 'vscode', isInteractive: true })
  await $.tool.call({ tool: 'Bash', command: 'kaku pixel.kaku -e pixel.png', tool_use_id: 't1' })

  for (const surface of ['vscode', 'desktop', 'mobile'] as const) {
    const ui = await $.ui.mount({ ...ROW, surface })
    const svg = await ui.find({ type: 'Svg' })
    expect(svg?.props.source).toBe(SVG)
    await ui.unmount()
  }
  // The drawing as it was when rendered, through standard input.
  expect(runs.some(r => r.includes('--stdin-filename') && r.includes('/work/pixel.kaku'))).toBe(true)

  const ui = await $.ui.mount({ ...ROW, surface: 'terminal' })
  const image = await ui.find({ type: 'Image' })
  expect(image?.props.source).toEqual({ png: PNG })
  await ui.unmount()
})

test('kaku_draw shows the drawing and hands the model the picture', async ($, on) => {
  const runs: string[][] = []
  engine(on, runs)
  await $.session.start({ cwd: '/work', surface: 'vscode', isInteractive: true })
  const drawn = await $.tool.call({ tool: 'mcp__kaku__kaku_draw', source: SOURCE, caption: 'A pixel', tool_use_id: 't3' })
  expect(drawn.deny).toBeUndefined()
  expect(runs.some(r => r[1] === 'lint')).toBe(true)
  const ui = await $.ui.mount({
    ...ROW,
    requestId: 't3',
    props: { ...ROW.props, tool_use_id: 't3', tool: 'mcp__kaku__kaku_draw', input: { source: SOURCE } },
    surface: 'desktop',
  })
  expect(await ui.find({ type: 'Svg' })).toBeDefined()
  await ui.unmount()
})

test('a drawing kaku refuses comes back to the model as an error', async ($, on) => {
  engine(on, [], true)
  await $.session.start({ cwd: '/work', surface: 'vscode', isInteractive: true })
  const drawn = await $.tool.call({ tool: 'mcp__kaku__kaku_draw', source: 'bogus', tool_use_id: 't4' })
  expect(JSON.stringify(drawn)).toContain('unknown keyword')
})

test('another call keeps its own row', async ($, on) => {
  engine(on)
  await $.session.start({ cwd: '/work', surface: 'vscode', isInteractive: true })
  const ui = await $.ui.mount({ ...ROW, requestId: 't2', props: { ...ROW.props, tool_use_id: 't2' }, surface: 'vscode' })
  expect(await ui.find({ type: 'Svg' })).toBeUndefined()
  await ui.unmount()
})

const ASK = {
  plugin: 'kaku' as const,
  component: 'AskUserQuestion' as const,
  requestId: 'q1',
  props: {
    tool: 'AskUserQuestion',
    questions: [
      {
        question: 'Which header?',
        header: 'Header',
        multiSelect: false,
        options: [
          { label: 'Bold', description: 'header-a.kaku' },
          { label: 'Quiet', description: 'header-b.kaku' },
        ],
      },
    ],
  },
}

test('a question that offers drawings shows one large and the others as tabs', async ($, on) => {
  engine(on)
  await $.session.start({ cwd: '/work', surface: 'vscode', isInteractive: true })
  for (const surface of ['vscode', 'desktop', 'mobile'] as const) {
    const ui = await $.ui.mount({ ...ASK, surface })
    // The first large, and a thumbnail of each in its tab.
    expect(await ui.findAll({ type: 'Svg' })).toHaveLength(3)
    expect((await ui.find({ type: 'Text', text: /1\. Bold/ }))?.props.bold).toBe(true)
    expect((await ui.find({ type: 'Button', key: 'tab-1' }))?.text).toBe('2. Quiet')
    // A wide drawing is shrunk to fit, so 100% is offered.
    expect(await ui.find({ type: 'Button', key: 'zoom-full' })).toBeDefined()
    // Open reaches the person on their own machine, not on a phone.
    expect(await ui.findAll({ type: 'Button', text: /Open/ })).toHaveLength(surface === 'mobile' ? 0 : 1)
    await ui.unmount()
  }
  const ui = await $.ui.mount({ ...ASK, surface: 'terminal' })
  expect(await ui.findAll({ type: 'Image' })).toHaveLength(2)
  expect((await ui.find({ type: 'Text', text: /1\. Bold/ }))?.text).toBe('1. Bold   2. Quiet')
  expect(await ui.find({ type: 'Text', text: /kaku-pane/ })).toBeDefined()
  await ui.unmount()
})

test('a tab shows its proposal large, and 100% shows it at its own size', async ($, on) => {
  engine(on)
  await $.session.start({ cwd: '/work', surface: 'vscode', isInteractive: true })
  for (const surface of ['vscode', 'desktop', 'mobile'] as const) {
    const ui = await $.ui.mount({ ...ASK, requestId: `q-${surface}`, surface })
    await ui.press({ key: 'tab-1' })
    expect((await ui.find({ type: 'Text', text: /2\. Quiet/ }))?.props.bold).toBe(true)
    await ui.press({ key: 'zoom-full' })
    const big = (await ui.findAll({ type: 'Svg' }))[0]
    expect(big?.props.width).toBe(1440)
    expect(await ui.find({ type: 'Box', props: { overflowX: 'scroll' } } as never)).toBeDefined()
    await ui.press({ key: 'zoom-fit' })
    expect((await ui.findAll({ type: 'Svg' }))[0]?.props.width).toBe(640)
    await ui.unmount()
  }
})

const PANE = {
  plugin: 'kaku' as const,
  component: 'Pane' as const,
  requestId: 'kaku',
  props: {
    title: 'kaku',
    isFocused: false,
    bodyColumns: 60,
    placement: 'dock' as const,
    scroll: { offset: 0, bodyRows: 40 },
    view: {},
  },
}

// The pane's view of an open question is not tested here: the kit waits
// for every call in flight before it answers, so a question cannot stay open
// while the pane is looked at.

test('Open renders the picture large and opens it in the running VS Code', async ($, on) => {
  const runs: string[][] = []
  engine(on, runs)
  await $.session.start({ cwd: '/work', surface: 'vscode', isInteractive: true })
  const ui = await $.ui.mount({ ...ASK, surface: 'vscode' })
  await ui.press({ key: 'open' })
  // On a Mac, handed to the running app by its bundle id: no CLI instance.
  const opened = runs.filter(r => r[0] === 'sh' && /open|code/.test(String(r[2])))
  expect(opened.length).toBe(1)
  expect(String(opened[0]?.[2])).toContain('open -b "$__CFBundleIdentifier"')
  expect(String(opened[0]?.[4])).toMatch(/^\/tmp\/kc\/.*Bold\.png$/)
  await ui.unmount()
})

test('Open falls back to code -r without the VS Code variables', async ($, on) => {
  const runs: string[][] = []
  // Not a Mac, or no bundle id: `open -b` fails.
  engine(on, runs, false, undefined, argv => String(argv[2]).includes('open -b'))
  await $.session.start({ cwd: '/work', surface: 'vscode', isInteractive: true })
  const ui = await $.ui.mount({ ...ASK, surface: 'vscode' })
  await ui.press({ key: 'open' })
  const opened = runs.find(r => r[0] === 'sh' && String(r[2]).includes('code -r'))
  expect(String(opened?.[2])).toContain('unset')
  await ui.unmount()
})

test('a card offers 100% for a wide drawing', async ($, on) => {
  engine(on)
  await $.session.start({ cwd: '/work', surface: 'vscode', isInteractive: true })
  await $.tool.call({ tool: 'Bash', command: 'kaku pixel.kaku -e pixel.png', tool_use_id: 't1' })
  const ui = await $.ui.mount({ ...ROW, surface: 'mobile' })
  expect((await ui.find({ type: 'Svg' }))?.props.width).toBe(640)
  expect(await ui.find({ type: 'Button', text: /Open/ })).toBeUndefined()
  await ui.press({ key: 'zoom-full' })
  expect((await ui.find({ type: 'Svg' }))?.props.width).toBe(1440)
  await ui.unmount()
})

test('/kaku-show opens the pane on the drawing', async ($, on) => {
  engine(on)
  const opened: string[] = []
  on('ui.open', (_: unknown, e: { id: string }) => {
    opened.push(e.id)
    return { value: { isPlaced: true } }
  })
  await $.session.start({ cwd: '/work', surface: 'terminal', isInteractive: true })
  const { text } = await $.command.run({
    command: 'kaku-show',
    args: '@pixel.kaku Main',
    origin: { kind: 'composer' },
    presentation: { isFullscreen: true, columns: 120 },
  })
  expect(text).toBe('pixel.kaku — Main')
  expect(opened).toEqual(['kaku'])
  const ui = await $.ui.mount({
    plugin: 'kaku',
    component: 'Pane',
    requestId: 'kaku',
    surface: 'vscode',
    props: {
      title: 'kaku',
      isFocused: false,
      bodyColumns: 60,
      placement: 'dock' as const,
      scroll: { offset: 0, bodyRows: 28 },
      view: {},
    },
    viewport: { columns: 64, rows: 30 },
  })
  expect(await ui.find({ text: '/work/pixel.kaku' })).toBeTruthy()
  await ui.unmount()
})

const PANE_AT = {
  plugin: 'kaku',
  component: 'Pane',
  requestId: 'kaku',
  surface: 'terminal',
  props: {
    title: 'kaku',
    isFocused: true,
    bodyColumns: 60,
    placement: 'dock' as const,
    scroll: { offset: 0, bodyRows: 28 },
    view: {},
  },
  viewport: { columns: 64, rows: 30 },
} as const

const SHOW = { command: 'kaku-show', origin: { kind: 'composer' as const }, presentation: { isFullscreen: true, columns: 120 } }

test('the pane picks a board and a theme, and keeps them while the drawing changes', async ($, on) => {
  const runs: string[][] = []
  engine(on, runs, false, undefined, () => false, THEMED)
  on('ui.open', () => ({ value: { isPlaced: true } }))
  await $.session.start({ cwd: '/work', surface: 'terminal', isInteractive: true })
  await $.command.run({ ...SHOW, args: '@ds.kaku Button' })
  const rendered = (args: string[]) =>
    runs.some(r => r[1] === '/work/ds.kaku' && r.includes('-e') && args.every(a => r.includes(a)))

  const ui = await $.ui.mount(PANE_AT)
  // Starts on the board asked for, by its id, in the drawing's active theme.
  expect((await ui.find({ key: 'target' }))?.props.value).toBe('b2')
  const theme = await ui.find({ key: 'theme' })
  expect(theme?.props.value).toBe('')
  expect(theme?.props.options).toEqual([
    { value: '', label: 'Active (Mode/Dark)' },
    { value: 'Mode/Light', label: 'Mode/Light' },
    { value: 'Mode/Dark', label: 'Mode/Dark' },
  ])
  expect((await ui.find({ key: 'target' }))?.props.options).toContainEqual({ value: 'b3', label: 'Components / Card' })

  await ui.select({ key: 'theme', value: 'Mode/Light' })
  await ui.select({ key: 'target', value: 'b3' })
  await ui.redraw()
  expect((await ui.find({ key: 'target' }))?.props.value).toBe('b3')
  expect((await ui.find({ key: 'theme' }))?.props.value).toBe('Mode/Light')
  expect(rendered(['-n', 'b3', '--theme', 'Mode/Light'])).toBe(true)

  // Claude edits the file: the pane keeps the choice.
  await $.tool.call({ tool: 'Edit', file_path: '/work/ds.kaku', old_string: 'a', new_string: 'b', tool_use_id: 'e1' })
  await ui.redraw()
  expect((await ui.find({ key: 'target' }))?.props.value).toBe('b3')

  // Another drawing: its own defaults.
  await $.tool.call({ tool: 'Write', file_path: '/work/other.kaku', content: THEMED, tool_use_id: 'w1' })
  await ui.redraw()
  expect((await ui.find({ key: 'target' }))?.props.value).toBe('')
  expect((await ui.find({ key: 'theme' }))?.props.value).toBe('')
  await ui.unmount()
})

test('/kaku-show starts the pane on the theme asked for', async ($, on) => {
  const runs: string[][] = []
  engine(on, runs, false, undefined, () => false, THEMED)
  on('ui.open', () => ({ value: { isPlaced: true } }))
  await $.session.start({ cwd: '/work', surface: 'terminal', isInteractive: true })
  const { text } = await $.command.run({ ...SHOW, args: 'ds.kaku --theme Mode/Light' })
  expect(text).toBe('ds.kaku — Mode/Light')
  const ui = await $.ui.mount(PANE_AT)
  expect((await ui.find({ key: 'theme' }))?.props.value).toBe('Mode/Light')
  expect((await ui.find({ key: 'target' }))?.props.value).toBe('')
  await ui.unmount()
})

test('a drawing with no themes gets no theme picker', async ($, on) => {
  engine(on)
  on('ui.open', () => ({ value: { isPlaced: true } }))
  await $.session.start({ cwd: '/work', surface: 'terminal', isInteractive: true })
  await $.command.run({ ...SHOW, args: 'pixel.kaku' })
  const ui = await $.ui.mount(PANE_AT)
  expect(await ui.find({ key: 'theme' })).toBe(undefined)
  expect(await ui.find({ key: 'target' })).toBeTruthy()
  await ui.unmount()
})

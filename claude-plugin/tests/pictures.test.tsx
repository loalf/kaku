import { expect, test } from 'claude-code/testing'

import { kakuRenders, pngSize, proposals, svgSize, words } from '../hooks/register'

// A 1x1 PNG.
const PNG =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='
// A wide drawing, as a header is: fitting it shrinks it.
const SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="1440" height="72" viewBox="0 0 1440 72"><path d="M0 0h10v10z"/></svg>'
const SOURCE = 'board Pixel 20x20 white\n  rect A 2,2 4x4 #e33\n'

// The engine beneath: kaku, the files, and a Bash call that succeeds.
// deno-lint-ignore no-explicit-any
const engine = (
  on: any,
  runs: string[][] = [],
  failing = false,
  call?: (hook$: any) => unknown,
  refuses: (argv: string[]) => boolean = () => false,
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
    if (e.argv[0] === 'mktemp') return { value: { ...ok, stdout: '/tmp/kc\n' } }
    if (e.argv.includes('svg')) return { value: { ...ok, stdout: SVG } }
    return { value: ok }
  })
  on('fs.read', (_: unknown, e: { as?: string }) => ({
    value: e.as === 'bytes' ? { base64: PNG } : SOURCE,
  }))
  on('fs.remove', () => ({ value: undefined }))
  on('fs.exists', () => ({ value: true }))
  on('fs.stat', () => ({ value: { kind: 'file', size: 10, mtimeMs: 5, isLink: false, version: 1 } }))
  on('tool.call', call ?? (() => ({ result: { stdout: '', stderr: '', interrupted: false } })))
  on('clock.every', () => ({ value: null }))
}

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

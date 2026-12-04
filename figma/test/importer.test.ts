// Runs the importer against a stand-in for the Figma API, on documents
// written by `kaku figma` from the repository's drawings. Set KAKU to the
// kaku binary to use; by default it is built with cargo.

import { execFileSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import assert from 'node:assert/strict'

import { FakeFigma, type FakeNode, type FakeVariable } from './fake-figma'
import { importDocument, type ImportResult } from '../src/importer'
import { nearestStyle, styleWeight } from '../src/fonts'
import type { KakuDocument } from '../src/format'

const repo = join(__dirname, '..', '..')

function kaku(drawing: string, ...extra: string[]): KakuDocument {
  const args = ['figma', join(repo, drawing), '-o', '-', '--no-font-download', ...extra]
  const bin = process.env.KAKU
  const out =
    bin && existsSync(bin)
      ? execFileSync(bin, args)
      : execFileSync('cargo', ['run', '-q', '--release', '--', ...args], { cwd: repo })
  return JSON.parse(out.toString())
}

async function run(
  doc: unknown,
  fake = new FakeFigma(),
): Promise<{ fake: FakeFigma; result: ImportResult }> {
  ;(globalThis as Record<string, unknown>).figma = fake
  const result = await importDocument(doc)
  return { fake, result }
}

function find(root: FakeNode, path: string): FakeNode {
  let node = root
  for (const name of path.split('/')) {
    const next = node.children.find((c) => c.name === name)
    assert.ok(next, `no "${name}" in "${node.name}" (has ${node.children.map((c) => c.name)})`)
    node = next
  }
  return node
}

/** Warnings that mean something went wrong in the importer itself. */
function failures(r: ImportResult) {
  return r.warnings.filter((w) => /could not|doesn't match/.test(w))
}

const features = kaku('figma/test/fixtures/features.kaku')

test('every example drawing imports without failures', async () => {
  for (const name of ['brand-sheet', 'design-system', 'ios-app-screen', 'landing-page']) {
    const { result } = await run(kaku(`claude-plugin/skills/kaku/examples/${name}.kaku`))
    assert.deepEqual(failures(result), [], name)
    assert.ok(result.layers > 10, name)
  }
})

test('pages, shapes and their properties', async () => {
  const { fake, result } = await run(features)
  assert.deepEqual(failures(result), [])
  const pages = fake.root.children
  assert.deepEqual(
    pages.map((p) => p.name),
    ['Shapes', 'Library', 'Uses'],
  )
  assert.deepEqual(pages[0].backgrounds, [
    { type: 'SOLID', color: { r: 0.933333, g: 0.933333, b: 0.933333 }, opacity: 1 },
  ])
  const board = find(pages[0], 'Shapes')
  assert.equal(board.type, 'FRAME')
  assert.equal(board.topLeftRadius, 12)
  assert.equal((board.effects[0] as { type: string }).type, 'DROP_SHADOW')

  const turned = find(board, 'Turned')
  assert.equal(turned.strokeAlign, 'OUTSIDE')
  assert.ok(Math.abs(turned.relativeTransform[1][0] - 0.5) < 1e-6, 'rotated 30° clockwise')

  const gradient = find(board, 'Gradient')
  assert.equal((gradient.fills[0] as { type: string }).type, 'GRADIENT_LINEAR')
  assert.equal(gradient.bottomLeftRadius, 0)
  assert.equal(gradient.topLeftRadius, 8)

  assert.deepEqual(find(board, 'Dashed').dashPattern, [12, 12])
  assert.deepEqual(
    find(board, 'Soft').effects.map((e) => (e as { type: string }).type),
    ['INNER_SHADOW', 'LAYER_BLUR'],
  )
  assert.equal(find(board, 'Secret').visible, false)

  const dot = find(board, 'Dot')
  assert.equal((dot.fills[0] as { type: string }).type, 'IMAGE')
  assert.equal(fake.images.length, 1)

  // Different line ends go on the path's end points.
  const arrow = find(board, 'Arrow')
  assert.equal(arrow.vectorPaths[0].data, 'M 0 0 L 120 50')
  assert.deepEqual(
    arrow.vectorNetwork.vertices.map((v) => v.strokeCap),
    ['ROUND', 'ARROW_LINES'],
  )

  const pair = find(board, 'Pair')
  assert.equal(pair.type, 'GROUP')
  assert.deepEqual(
    pair.children.map((c) => c.type),
    ['RECTANGLE', 'ELLIPSE'],
  )
  assert.equal(find(pair, 'Right').opacity, 0.5)

  const copy = find(board, 'Copy')
  assert.equal(copy.characters, 'Plain and bold text\nSecond paragraph')
  assert.equal(copy.textAutoResize, 'HEIGHT')
  assert.equal(copy.width, 300)
  assert.deepEqual(
    copy.styled('font').map(([text, font]) => [text, (font as { style: string }).style]),
    [
      ['Plain and ', 'Regular'],
      ['bold', 'Bold'],
      [' text\n', 'Regular'],
      ['Second paragraph', 'Regular'],
    ],
  )
  assert.ok(copy.styled('textDecoration').every(([, d]) => d === 'UNDERLINE'))
})

test('components become components, copies instances with their overrides', async () => {
  const { fake, result } = await run(features)
  assert.equal(result.components, 2)
  // Plain, Custom and Hidden, plus the Tag inside Card.
  assert.equal(result.instances, 4)
  const [, library, uses] = fake.root.children
  const badge = find(library, 'Badge')
  const card = find(library, 'Card')
  assert.equal(badge.type, 'COMPONENT')
  assert.equal(card.type, 'COMPONENT')
  assert.equal(find(card, 'Tag').type, 'INSTANCE')
  assert.equal(find(card, 'Tag').mainComponent, badge)

  const board = find(uses, 'Uses')
  const plain = find(board, 'Plain')
  const custom = find(board, 'Custom')
  assert.equal(plain.type, 'INSTANCE')
  assert.equal(plain.mainComponent, card)
  assert.deepEqual([plain.x, plain.y, custom.x, custom.y], [20, 20, 300, 20])
  assert.equal(find(plain, 'Title').characters, 'Card title')
  assert.equal(find(custom, 'Title').characters, 'Another title')
  assert.equal(find(custom, 'Tag/Label').characters, 'New')
  assert.deepEqual((find(custom, 'Tag').fills[0] as { color: unknown }).color, {
    r: 0.894118,
    g: 0.341176,
    b: 0.180392,
  })
  assert.equal(find(board, 'Hidden/Label').visible, false)
  assert.equal(find(plain, 'Tag/Label').visible, true)
  // No stand-ins left behind.
  assert.equal(board.findAll((n) => n.type === 'FRAME').length, 0)
})

test('a missing font falls back to Inter, in the nearest weight', async () => {
  const { fake, result } = await run(features, new FakeFigma([
    { family: 'Inter', style: 'Regular' },
    { family: 'Inter', style: 'Bold' },
  ]))
  assert.deepEqual(failures(result), [])
  assert.ok(result.warnings.some((w) => w.includes('"Source Sans Pro" is not available')))
  const label = find(find(fake.root.children[1], 'Badge'), 'Label')
  // 600 is as near to 700 as to 500, and Inter here has no 500.
  assert.deepEqual(label.fontName, { family: 'Inter', style: 'Bold' })
})

test('with no room for more pages, everything goes on the current one', async () => {
  const { fake, result } = await run(features, new FakeFigma(undefined, 1))
  assert.equal(fake.root.children.length, 1)
  assert.deepEqual(
    fake.currentPage.children.map((c) => c.name),
    ['Shapes', 'Badge', 'Card', 'Uses'],
  )
  assert.equal(result.pages, 1)
  assert.equal(result.instances, 4)
})

test('documents that are not from kaku are refused', async () => {
  await assert.rejects(run({ hello: 1 }), /Not a kaku Figma document/)
  await assert.rejects(run({ ...features, version: 99 }), /version 99/)
})

test('style names give weights and slants', () => {
  assert.deepEqual(styleWeight('Semi Bold Italic'), { weight: 600, italic: true })
  assert.deepEqual(styleWeight('ExtraLight'), { weight: 200, italic: false })
  assert.deepEqual(styleWeight('Italic'), { weight: 400, italic: true })
  assert.deepEqual(styleWeight('Display Black'), { weight: 900, italic: false })
})

test('missing weights get the style CSS font matching picks, as kaku draws them', () => {
  const lato = ['Thin', 'Light', 'Regular', 'Bold', 'Black', 'Italic', 'Bold Italic'].map(
    (style) => ({ family: 'Lato', style }),
  )
  const pick = (weight: number, italic = false) => nearestStyle(lato, weight, italic).style
  assert.equal(pick(400), 'Regular')
  assert.equal(pick(600), 'Bold')
  assert.equal(pick(500), 'Regular')
  assert.equal(pick(200), 'Thin')
  assert.equal(pick(800, true), 'Bold Italic')
  assert.equal(pick(300, true), 'Italic')
  const gochi = [{ family: 'Gochi Hand', style: 'Regular' }]
  assert.equal(nearestStyle(gochi, 700, true).style, 'Regular')
})

const designSystem = kaku('claude-plugin/skills/kaku/examples/design-system.kaku')

/** The variable `name` (Figma's name) in collection `collection`. */
function variable(fake: FakeFigma, collection: string, name: string): FakeVariable {
  const c = fake.collections.find((x) => x.name === collection)
  assert.ok(c, `no collection ${collection}`)
  const v = fake.vars.find((x) => x.variableCollectionId === c.id && x.name === name)
  assert.ok(v, `no variable ${name} in ${collection}`)
  return v
}

test('tokens become variables, with a mode per theme and aliases kept', async () => {
  const { fake, result } = await run(designSystem)
  assert.deepEqual(failures(result), [])
  assert.deepEqual(
    fake.collections.map((c) => [c.name, c.modes.map((m) => m.name)]),
    [
      ['Core', ['Value']],
      ['Mode', ['Light', 'Dark']],
    ],
  )
  assert.equal(result.variables, fake.vars.length)
  const blue = variable(fake, 'Core', 'color/blue/600')
  assert.equal(blue.resolvedType, 'COLOR')
  assert.deepEqual(Object.values(blue.values), [{ r: 0.145098, g: 0.337255, b: 0.878431, a: 1 }])
  const radius = variable(fake, 'Core', 'radius/md')
  assert.deepEqual(Object.values(radius.values), [10])
  assert.deepEqual(radius.scopes, ['CORNER_RADIUS'])
  // Roles point at primitives, differently per theme.
  const surface = variable(fake, 'Mode', 'color/bg/surface')
  const [light, dark] = fake.collections[1].modes.map((m) => surface.values[m.modeId])
  assert.deepEqual(light, { type: 'VARIABLE_ALIAS', id: variable(fake, 'Core', 'color/gray/0').id })
  assert.deepEqual(dark, { type: 'VARIABLE_ALIAS', id: variable(fake, 'Core', 'color/gray/900').id })
  // The shared role in Core aliases a primitive too.
  assert.deepEqual(Object.values(variable(fake, 'Core', 'color/action/bg').values), [
    { type: 'VARIABLE_ALIAS', id: blue.id },
  ])
})

test('typography tokens become text styles linked to their variables', async () => {
  const { fake, result } = await run(designSystem)
  assert.equal(result.textStyles, 8)
  const body = fake.textStyles.find((t) => t.name === 'type/body')
  assert.ok(body)
  assert.equal(body.fontSize, 16)
  assert.deepEqual(body.lineHeight, { unit: 'PERCENT', value: 150 })
  assert.equal(body.bound.fontSize, variable(fake, 'Core', 'font/size/md').id)
  assert.equal(body.bound.fontFamily, variable(fake, 'Core', 'font/family/sans').id)
  // DM Mono isn't available here: the style uses Inter and isn't linked to
  // the family variable, which would bring the missing font back.
  const code = fake.textStyles.find((t) => t.name === 'type/code')
  assert.ok(code)
  assert.equal(code.fontName.family, 'Inter')
  assert.equal(code.bound.fontFamily, undefined)
})

test('layers are linked to the variables and text styles of their tokens', async () => {
  const { fake, result } = await run(designSystem)
  assert.deepEqual(failures(result), [])
  const sheet = find(fake.root.children[0], 'Foundations')
  const fill = sheet.fills[0] as { boundVariables?: { color: { id: string } }; opacity: number }
  assert.equal(fill.boundVariables?.color.id, variable(fake, 'Mode', 'color/bg/canvas').id)
  assert.equal(fill.opacity, 1)

  const swatch = find(sheet, 'Primitives/Blue600')
  assert.equal(
    (swatch.fills[0] as { boundVariables: { color: { id: string } } }).boundVariables.color.id,
    variable(fake, 'Core', 'color/blue/600').id,
  )
  assert.equal(swatch.bound.topLeftRadius, variable(fake, 'Core', 'radius/md').id)
  assert.equal(
    (swatch.strokes[0] as { boundVariables: { color: { id: string } } }).boundVariables.color.id,
    variable(fake, 'Mode', 'color/border/default').id,
  )

  const title = find(sheet, 'Title')
  const display = fake.textStyles.find((t) => t.name === 'type/display')
  assert.deepEqual(title.styled('textStyleId').map(([, id]) => id), [display?.id])
  const [[, runFills]] = title.styled('fills').slice(-1)
  assert.equal(
    (runFills as { boundVariables: { color: { id: string } } }[])[0].boundVariables.color.id,
    variable(fake, 'Mode', 'color/fg/default').id,
  )
})

test('pages show the active theme', async () => {
  const dark = kaku('claude-plugin/skills/kaku/examples/design-system.kaku', '--theme', 'Dark')
  const { fake } = await run(dark)
  const mode = fake.collections.find((c) => c.name === 'Mode')
  assert.ok(mode)
  for (const page of fake.root.children) {
    assert.equal(page.explicitModes[mode.id], mode.modes[1].modeId)
  }
  // The first theme is Figma's default: nothing to set.
  const { fake: light } = await run(designSystem)
  assert.deepEqual(light.root.children[0].explicitModes, {})
})

test('importing again updates the variables instead of adding more', async () => {
  const fake = new FakeFigma()
  await run(designSystem, fake)
  const counts = [fake.collections.length, fake.vars.length, fake.textStyles.length]
  const { result } = await run(designSystem, fake)
  assert.deepEqual(failures(result), [])
  assert.deepEqual([fake.collections.length, fake.vars.length, fake.textStyles.length], counts)
})

test('a plan with fewer modes keeps the first theme', async () => {
  const { fake, result } = await run(designSystem, new FakeFigma(undefined, Infinity, 1))
  assert.ok(result.warnings.some((w) => w.includes('has "Light" but not "Dark"')))
  assert.deepEqual(
    fake.collections[1].modes.map((m) => m.name),
    ['Light'],
  )
  assert.deepEqual(failures(result), [])
})

test('a plan with fewer modes keeps the active theme', async () => {
  const fake = new FakeFigma(undefined, Infinity, 1)
  const { result } = await run(kaku('claude-plugin/skills/kaku/examples/design-system.kaku', '--theme', 'Dark'), fake)
  assert.ok(result.warnings.some((w) => w.includes('has "Dark" but not "Light"')))
  const mode = fake.collections[1]
  assert.deepEqual(
    mode.modes.map((m) => m.name),
    ['Dark'],
  )
  assert.deepEqual(Object.values(variable(fake, 'Mode', 'color/bg/surface').values), [
    { type: 'VARIABLE_ALIAS', id: variable(fake, 'Core', 'color/gray/900').id },
  ])
  // The only mode is the first, so the pages need no explicit mode.
  assert.deepEqual(fake.root.children[0].explicitModes, {})
  assert.deepEqual(failures(result), [])
})

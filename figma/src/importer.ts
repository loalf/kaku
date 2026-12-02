// Builds Figma layers from a document written by `kaku figma`.

import {
  FORMAT,
  VERSION,
  type EffectSpec,
  type FrameSpec,
  type KakuDocument,
  type NodeSpec,
  type PaintSpec,
  type TextRun,
  type TextSpec,
} from './format'
import { FontPicker } from './fonts'
import { Library } from './library'

export interface ImportResult {
  pages: number
  layers: number
  components: number
  instances: number
  variables: number
  textStyles: number
  warnings: string[]
}

type Parent = BaseNode & ChildrenMixin
type Props = Record<string, unknown>

/** A copy waiting for its component: a stand-in frame where it goes. */
interface Pending {
  spec: FrameSpec
  stand: FrameNode
  /** The component whose main it sits in, if any. */
  inMain?: string
  state: 'waiting' | 'resolving' | 'done'
}

/** Properties compared to find a copy's overrides, in the order they are set. */
const OVERRIDABLE = [
  'name',
  'visible',
  'opacity',
  'blendMode',
  'fills',
  'strokes',
  'strokeWeight',
  'strokeAlign',
  'dashPattern',
  'strokeCaps',
  'cornerRadii',
  'clipsContent',
  'effects',
  'tokens',
  'vectorPaths',
  'text',
  'size',
  'relativeTransform',
]

/** Throws unless `value` looks like a document this importer reads. */
export function checkDocument(value: unknown): KakuDocument {
  const doc = value as Partial<KakuDocument> | null
  if (!doc || typeof doc !== 'object' || doc.format !== FORMAT) {
    throw new Error('Not a kaku Figma document. Create one with `kaku figma drawing.kaku`.')
  }
  if (doc.version !== VERSION) {
    throw new Error(
      `This document is version ${doc.version}; the plugin reads version ${VERSION}. ` +
        'Use matching versions of kaku and the plugin.',
    )
  }
  if (!Array.isArray(doc.pages)) throw new Error('The document has no pages.')
  return doc as KakuDocument
}

export async function importDocument(input: unknown): Promise<ImportResult> {
  const doc = checkDocument(input)
  const importer = new Importer(doc)
  return importer.run()
}

class Importer {
  private warnings: string[] = []
  private images = new Map<string, string>()
  private fonts!: FontPicker
  private library?: Library
  private components = new Map<string, ComponentNode>()
  private mains = new Map<string, FrameSpec>()
  private specs = new Map<string, NodeSpec>()
  private pending: Pending[] = []
  private layers = 0
  private instances = 0

  constructor(private doc: KakuDocument) {
    this.warnings.push(...(doc.warnings ?? []))
  }

  private warn(msg: string) {
    if (!this.warnings.includes(msg)) this.warnings.push(msg)
  }

  async run(): Promise<ImportResult> {
    const doc = this.doc
    for (const page of doc.pages) this.index(page.children)
    for (const [id, img] of Object.entries(doc.images ?? {})) {
      try {
        this.images.set(id, figma.createImage(figma.base64Decode(img.data)).hash)
      } catch (e) {
        this.warn(`image ${id} could not be added: ${message(e)}`)
      }
    }
    this.fonts = new FontPicker(await figma.listAvailableFontsAsync())
    await this.loadFonts()
    if (doc.variables) {
      this.library = new Library(this.fonts, (m) => this.warn(m))
      await this.library.create(doc.variables)
    }

    const pages: PageNode[] = []
    for (const [i, spec] of doc.pages.entries()) {
      const page = this.page(i, spec.name)
      pages.push(page)
      if (spec.background) {
        page.backgrounds = [{ type: 'SOLID', color: spec.background, opacity: 1 }]
      }
      try {
        this.library?.applyModes(page)
      } catch (e) {
        this.warn(`page "${spec.name}" could not be set to the active theme: ${message(e)}`)
      }
      for (const child of spec.children) await this.build(child, page)
    }
    for (const p of this.pending) await this.resolve(p)

    const first = pages[0]
    if (first) {
      await figma.setCurrentPageAsync(first)
      const top = first.children.slice(-doc.pages[0].children.length)
      if (top.length) {
        first.selection = top
        figma.viewport.scrollAndZoomIntoView(top)
      }
    }
    return {
      pages: new Set(pages).size,
      layers: this.layers,
      components: this.components.size,
      instances: this.instances,
      variables: this.library?.variableCount ?? 0,
      textStyles: this.library?.styleCount ?? 0,
      warnings: this.warnings,
    }
  }

  /** Remember every layer by id, and every component's main. */
  private index(nodes: NodeSpec[]) {
    for (const n of nodes) {
      this.specs.set(n.id, n)
      if (n.type === 'FRAME' && n.mainOf) this.mains.set(n.mainOf, n)
      if (n.type === 'FRAME' || n.type === 'GROUP') this.index(n.children)
    }
  }

  /** Load the fonts of every run up front. */
  private async loadFonts() {
    const runs: TextRun[] = []
    for (const spec of this.specs.values()) {
      if (spec.type === 'TEXT') runs.push(...spec.runs)
    }
    for (const run of runs) {
      const { font, note } = this.fonts.pick(run)
      if (note) this.warn(note)
      try {
        await this.fonts.load(font)
      } catch (e) {
        this.warn(`font ${font.family} ${font.style} could not be loaded: ${message(e)}`)
      }
    }
  }

  /** The Figma page for the document's page `i`: the current page when it
   * is empty, otherwise a new one (or the current page when the plan
   * allows no more pages). */
  private page(i: number, name: string): PageNode {
    const current = figma.currentPage
    if (i === 0 && current.children.length === 0) {
      current.name = name
      return current
    }
    try {
      const page = figma.createPage()
      page.name = name
      return page
    } catch (e) {
      this.warn(`could not add page "${name}" (${message(e)}); its layers are on "${current.name}"`)
      return current
    }
  }

  /** Create the layer for `spec` (and its children) at the top of `parent`. */
  private async build(spec: NodeSpec, parent: Parent, inMain?: string): Promise<SceneNode | null> {
    try {
      return await this.create(spec, parent, inMain)
    } catch (e) {
      this.warn(`"${spec.name}" could not be created: ${message(e)}`)
      return null
    }
  }

  private async create(spec: NodeSpec, parent: Parent, inMain?: string): Promise<SceneNode | null> {
    switch (spec.type) {
      case 'GROUP': {
        const kids: SceneNode[] = []
        for (const c of spec.children) {
          const k = await this.build(c, parent, inMain)
          if (k) kids.push(k)
        }
        if (kids.length === 0) return null
        const group = figma.group(kids, parent)
        if (spec.isMask) {
          const mask = group.children[0]
          if ('isMask' in mask) mask.isMask = true
        }
        await this.apply(group, spec)
        this.layers++
        return group
      }
      case 'FRAME': {
        if (spec.instanceOf && this.mains.has(spec.instanceOf)) {
          // A copy: made once its component exists.
          const stand = figma.createFrame()
          parent.appendChild(stand)
          stand.name = spec.name
          stand.fills = []
          this.pending.push({ spec, stand, inMain, state: 'waiting' })
          return stand
        }
        if (spec.instanceOf && !this.mains.has(spec.instanceOf)) {
          this.warn(`"${spec.name}": its component is not in the document; made a plain frame`)
        }
        const frame = spec.mainOf ? figma.createComponent() : figma.createFrame()
        parent.appendChild(frame)
        await this.apply(frame, spec)
        const owner = spec.mainOf ?? inMain
        for (const c of spec.children) await this.build(c, frame, owner)
        if (spec.mainOf) this.components.set(spec.mainOf, frame as ComponentNode)
        this.layers++
        return frame
      }
      case 'SVG': {
        const node = figma.createNodeFromSvg(spec.svg)
        parent.appendChild(node)
        node.fills = []
        node.clipsContent = false
        await this.apply(node, spec)
        this.layers++
        return node
      }
      default: {
        const node =
          spec.type === 'RECTANGLE'
            ? figma.createRectangle()
            : spec.type === 'ELLIPSE'
              ? figma.createEllipse()
              : spec.type === 'VECTOR'
                ? figma.createVector()
                : figma.createText()
        parent.appendChild(node)
        await this.apply(node, spec)
        this.layers++
        return node
      }
    }
  }

  /** Replace a copy's stand-in with an instance of its component, once
   * the copies inside that component's main are instances themselves. */
  private async resolve(p: Pending) {
    if (p.state !== 'waiting') return
    p.state = 'resolving'
    const id = p.spec.instanceOf!
    for (const inner of this.pending) {
      if (inner.inMain === id) {
        if (inner.state === 'resolving') {
          this.warn(`component "${this.mains.get(id)?.name}" contains a copy of itself`)
          continue
        }
        await this.resolve(inner)
      }
    }
    try {
      const component = this.components.get(id)
      const main = this.mains.get(id)
      if (!component || !main) throw new Error('its component could not be created')
      const parent = p.stand.parent as Parent
      const instance = component.createInstance()
      parent.insertChild(parent.children.indexOf(p.stand), instance)
      p.stand.remove()
      await this.override(instance, p.spec, main)
      this.instances++
    } catch (e) {
      this.warn(`copy "${p.spec.name}" could not be made: ${message(e)}`)
    }
    p.state = 'done'
  }

  /** Set on `node`, a layer of an instance, what its copy `spec` changes
   * from `main`, the layer of the component it stands for; then the same
   * for their children. */
  private async override(node: SceneNode, spec: NodeSpec, main: NodeSpec) {
    if (
      spec.type === 'FRAME' &&
      main.type === 'FRAME' &&
      node.type === 'INSTANCE' &&
      spec.instanceOf &&
      spec.instanceOf !== main.instanceOf
    ) {
      // A nested copy swapped for another component.
      const other = this.components.get(spec.instanceOf)
      const otherMain = this.mains.get(spec.instanceOf)
      if (other && otherMain) {
        node.swapComponent(other)
        main = otherMain
      }
    }
    const changed = new Set(OVERRIDABLE.filter((k) => !same(pick(spec, k), pick(main, k))))
    if (changed.size) await this.apply(node, spec, changed)

    const kids = 'children' in spec ? spec.children : []
    if (!kids.length || !('children' in node)) return
    const mainKids = 'children' in main ? main.children : []
    if (node.children.length !== kids.length) {
      this.warn(`copy "${spec.name}" doesn't match its component; some overrides were left out`)
      return
    }
    for (const [i, k] of kids.entries()) {
      const m = (k.ref && this.specs.get(k.ref)) || mainKids[i]
      if (m) await this.override(node.children[i], k, m)
    }
  }

  /** Set the properties of `spec` on `node` (only those in `only`, if given). */
  private async apply(node: SceneNode, spec: NodeSpec, only?: Set<string>) {
    const want = (k: string) => !only || only.has(k)
    const s = spec as unknown as Props
    const n = node as unknown as Props

    if (want('name')) node.name = spec.name
    if (want('visible')) node.visible = spec.visible !== false
    if (want('opacity') && 'opacity' in node) node.opacity = spec.opacity ?? 1
    if (want('blendMode') && 'blendMode' in node) {
      const container = spec.type === 'GROUP' || spec.type === 'FRAME'
      node.blendMode = spec.blendMode ?? (container ? 'PASS_THROUGH' : 'NORMAL')
    }

    if (spec.type === 'TEXT' && node.type === 'TEXT') {
      if (want('text')) await this.text(node, spec)
      else if (want('size') && spec.textAutoResize !== 'WIDTH_AND_HEIGHT') {
        node.resize(Math.max(spec.width, 0.01), Math.max(spec.height, 0.01))
      }
    } else if (want('fills') && 'fills' in node && spec.type !== 'GROUP' && spec.type !== 'SVG') {
      n.fills = this.paints(spec.fills ?? [])
    }
    if ('strokes' in node && spec.type !== 'GROUP' && spec.type !== 'SVG') {
      if (want('strokes')) n.strokes = this.paints(spec.strokes ?? [])
      if (want('strokeWeight') && s.strokeWeight !== undefined) n.strokeWeight = s.strokeWeight
      if (want('strokeAlign') && s.strokeAlign !== undefined) n.strokeAlign = s.strokeAlign
      if (want('dashPattern')) n.dashPattern = s.dashPattern ?? []
    }
    if (want('cornerRadii') && 'topLeftRadius' in node) {
      const [tl, tr, br, bl] = (s.cornerRadii as number[] | undefined) ?? [0, 0, 0, 0]
      Object.assign(node, {
        topLeftRadius: tl,
        topRightRadius: tr,
        bottomRightRadius: br,
        bottomLeftRadius: bl,
      })
    }
    if (want('clipsContent') && spec.type === 'FRAME' && 'clipsContent' in node) {
      node.clipsContent = spec.clipsContent
    }
    if (want('effects') && 'effects' in node) {
      node.effects = this.effects(spec.effects ?? [], node)
    }

    if (spec.type === 'VECTOR' && node.type === 'VECTOR') {
      if (want('vectorPaths')) node.vectorPaths = spec.vectorPaths
      if (want('strokeCaps') || want('vectorPaths')) await this.caps(node, spec.strokeCaps)
    }
    if (want('size') && 'width' in spec && 'resize' in node && spec.type !== 'TEXT') {
      if (Math.abs(node.width - spec.width) > 0.001 || Math.abs(node.height - spec.height) > 0.001) {
        node.resize(Math.max(spec.width, 0.01), Math.max(spec.height, 0.01))
      }
    }
    if (want('tokens') && this.library) await this.library.link(node, spec)
    if (want('relativeTransform') && 'relativeTransform' in spec) {
      node.relativeTransform = spec.relativeTransform
    }
  }

  private async text(node: TextNode, spec: TextSpec) {
    const runs = spec.runs.filter((r) => r.text.length > 0)
    const fonts = runs.map((r) => this.fonts.pick(r).font)
    // The fonts of what the node holds now must be loaded to replace it.
    if (node.characters.length > 0) {
      const current = node.getRangeAllFontNames(0, node.characters.length)
      for (const f of current) await this.fonts.load(f)
    }
    if (runs.length === 0) {
      node.characters = ''
      return
    }
    for (const f of fonts) await this.fonts.load(f)
    node.fontName = fonts[0]
    node.characters = runs.map((r) => r.text).join('')
    let at = 0
    for (const [i, r] of runs.entries()) {
      const end = at + r.text.length
      node.setRangeFontName(at, end, fonts[i])
      node.setRangeFontSize(at, end, r.fontSize)
      node.setRangeLineHeight(at, end, { unit: 'PERCENT', value: r.lineHeight * 100 })
      node.setRangeLetterSpacing(at, end, { unit: 'PIXELS', value: r.letterSpacing })
      node.setRangeTextCase(at, end, r.textCase)
      node.setRangeTextDecoration(at, end, r.textDecoration)
      node.setRangeFills(at, end, this.paints(r.fills))
      at = end
    }
    node.textAlignHorizontal = spec.textAlignHorizontal
    node.textAlignVertical = spec.textAlignVertical
    if (spec.textAutoResize === 'WIDTH_AND_HEIGHT') {
      node.textAutoResize = 'WIDTH_AND_HEIGHT'
    } else {
      node.resize(Math.max(spec.width, 0.01), Math.max(spec.height, 0.01))
      node.textAutoResize = spec.textAutoResize
    }
  }

  /** Line ends of an open path: on the node when both are the same,
   * otherwise on its first and last vertices. */
  private async caps(node: VectorNode, caps?: [StrokeCap, StrokeCap]) {
    const [start, end] = caps ?? ['NONE', 'NONE']
    if (start === end) {
      node.strokeCap = start
      return
    }
    const net = node.vectorNetwork
    if (net.vertices.length < 2) return
    const last = net.vertices.length - 1
    const vertices = net.vertices.map((v, i) =>
      i === 0 ? { ...v, strokeCap: start } : i === last ? { ...v, strokeCap: end } : v,
    )
    await node.setVectorNetworkAsync({ ...net, vertices })
  }

  private paints(specs: PaintSpec[]): Paint[] {
    const out: Paint[] = []
    for (const p of specs) {
      const visible = p.visible !== false
      const opacity = p.opacity ?? 1
      if (p.type === 'SOLID') {
        out.push({ type: 'SOLID', color: p.color, opacity, visible })
      } else if (p.type === 'IMAGE') {
        const imageHash = this.images.get(p.image)
        if (!imageHash) continue
        out.push(
          p.scaleMode === 'CROP'
            ? {
                type: 'IMAGE',
                imageHash,
                scaleMode: 'CROP',
                imageTransform: [
                  [1, 0, 0],
                  [0, 1, 0],
                ],
                opacity,
                visible,
              }
            : { type: 'IMAGE', imageHash, scaleMode: 'FILL', opacity, visible },
        )
      } else {
        out.push({
          type: p.type,
          gradientTransform: p.gradientTransform,
          gradientStops: p.gradientStops,
          opacity,
          visible,
        })
      }
    }
    return out
  }

  private effects(specs: EffectSpec[], node: SceneNode): Effect[] {
    // Figma takes a shadow's spread only on these.
    const spreadable =
      node.type === 'RECTANGLE' ||
      node.type === 'ELLIPSE' ||
      ((node.type === 'FRAME' || node.type === 'COMPONENT' || node.type === 'INSTANCE') &&
        node.clipsContent &&
        Array.isArray(node.fills) &&
        node.fills.length > 0)
    return specs.map((e): Effect => {
      if (e.type === 'LAYER_BLUR') {
        return { type: 'LAYER_BLUR', blurType: 'NORMAL', radius: e.radius, visible: e.visible }
      }
      if (e.spread !== 0 && !spreadable) {
        this.warn(`"${node.name}": Figma allows shadow spread only on shapes and clipping frames; left out`)
      }
      return {
        type: e.type,
        color: e.color,
        offset: e.offset,
        radius: e.radius,
        ...(spreadable ? { spread: e.spread } : {}),
        visible: e.visible,
        blendMode: e.blendMode,
      }
    })
  }
}

/** The value of an overridable property, for comparison. */
function pick(spec: NodeSpec, key: string): unknown {
  const s = spec as unknown as Props
  switch (key) {
    case 'text':
      return spec.type === 'TEXT'
        ? [spec.runs, spec.textAlignHorizontal, spec.textAlignVertical, spec.textAutoResize]
        : undefined
    case 'size':
      // An auto-width text sizes itself.
      return spec.type === 'TEXT' && spec.textAutoResize === 'WIDTH_AND_HEIGHT'
        ? undefined
        : [s.width, s.height]
    case 'visible':
      return spec.visible !== false
    default:
      return s[key]
  }
}

/** Deep equality, with numbers equal to within a hundredth. */
function same(a: unknown, b: unknown): boolean {
  if (typeof a === 'number' && typeof b === 'number') return Math.abs(a - b) < 0.01
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((v, i) => same(v, b[i]))
  }
  if (a && b && typeof a === 'object' && typeof b === 'object') {
    const ka = Object.keys(a)
    const kb = Object.keys(b)
    return (
      ka.length === kb.length &&
      ka.every((k) => same((a as Props)[k], (b as Props)[k]))
    )
  }
  return a === b
}

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}

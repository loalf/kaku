// A small stand-in for the Figma plugin API: enough of it to run the
// importer outside Figma, with the checks Figma makes that the importer is
// most likely to trip (unloaded fonts, changing an instance's structure,
// singular transforms, empty groups).

type Json = Record<string, unknown>

let nextId = 1

const CONTAINERS = new Set(['PAGE', 'FRAME', 'GROUP', 'COMPONENT', 'INSTANCE', 'DOCUMENT'])

export class FakeNode {
  id: string
  name = ''
  parent: FakeNode | null = null
  children: FakeNode[] = []
  visible = true
  opacity = 1
  blendMode = 'PASS_THROUGH'
  fills: unknown[] = []
  strokes: unknown[] = []
  strokeWeight = 1
  strokeAlign = 'INSIDE'
  strokeCap = 'NONE'
  dashPattern: number[] = []
  effects: unknown[] = []
  isMask = false
  clipsContent = true
  width = 100
  height = 100
  topLeftRadius = 0
  topRightRadius = 0
  bottomRightRadius = 0
  bottomLeftRadius = 0
  backgrounds: unknown[] = []
  selection: FakeNode[] = []
  mainComponent: FakeNode | null = null
  /** Variables linked to properties: field -> variable id. */
  bound: Record<string, string> = {}
  /** Explicit modes (pages): collection id -> mode id. */
  explicitModes: Record<string, string> = {}
  private _transform: number[][] = [
    [1, 0, 0],
    [0, 1, 0],
  ]
  // Text.
  private _characters = ''
  fontName = { family: 'Inter', style: 'Regular' }
  ranges: Json[] = []
  textAlignHorizontal = 'LEFT'
  textAlignVertical = 'TOP'
  textAutoResize = 'NONE'
  // Vector.
  private _paths: { windingRule: string; data: string }[] = []
  network: { vertices: Json[]; segments: Json[] } = { vertices: [], segments: [] }

  constructor(
    public type: string,
    private api: FakeFigma,
    id?: string,
  ) {
    this.id = id ?? `1:${nextId++}`
    if (type === 'RECTANGLE' || type === 'ELLIPSE') this.fills = [{ type: 'SOLID', color: { r: 0.85, g: 0.85, b: 0.85 } }]
    if (type === 'FRAME' || type === 'COMPONENT') this.fills = [{ type: 'SOLID', color: { r: 1, g: 1, b: 1 } }]
  }

  /** In an instance (or one itself), where layers can't be added or removed. */
  get inInstance(): boolean {
    for (let n: FakeNode | null = this; n; n = n.parent) if (n.type === 'INSTANCE') return true
    return false
  }

  private checkContainer(child: FakeNode) {
    if (!CONTAINERS.has(this.type)) throw new Error(`${this.type} can't have children`)
    if (this.inInstance) throw new Error('cannot add layers to an instance')
    if (child.parent?.inInstance) throw new Error('cannot move layers out of an instance')
  }

  appendChild(child: FakeNode) {
    this.insertChild(this.children.length, child)
  }

  insertChild(index: number, child: FakeNode) {
    this.checkContainer(child)
    if (child.parent) {
      const at = child.parent.children.indexOf(child)
      child.parent.children.splice(at, 1)
      if (child.parent === this && at < index) index--
    }
    this.children.splice(index, 0, child)
    child.parent = this
  }

  remove() {
    if (this.parent?.inInstance && this.type !== 'INSTANCE') {
      throw new Error('cannot remove layers of an instance')
    }
    if (this.parent) this.parent.children.splice(this.parent.children.indexOf(this), 1)
    this.parent = null
    this.api.removed.add(this)
  }

  resize(w: number, h: number) {
    if (this.type === 'GROUP') throw new Error('groups are sized by their children')
    if (!(w >= 0.01 && h >= 0.01)) throw new Error(`invalid size ${w}x${h}`)
    this.width = w
    this.height = h
  }

  get relativeTransform() {
    return this._transform
  }
  set relativeTransform(t: number[][]) {
    if (this.type === 'GROUP') throw new Error('a group is placed by its children')
    const [[a, c], [b, d]] = t
    if (Math.abs(a * d - b * c) < 1e-9) throw new Error(`singular transform: ${JSON.stringify(t)}`)
    this._transform = t.map((r) => [...r])
  }
  get x() {
    return this._transform[0][2]
  }
  get y() {
    return this._transform[1][2]
  }

  // Text.
  get characters() {
    return this._characters
  }
  set characters(v: string) {
    this.api.requireFont(this.fontName)
    for (const r of this.ranges) if (r.font) this.api.requireFont(r.font as FontName)
    this._characters = v
    this.ranges = []
  }
  private range(start: number, end: number, key: string, value: unknown) {
    if (start < 0 || end > this._characters.length || start >= end) {
      throw new Error(`range ${start}-${end} outside "${this._characters}"`)
    }
    this.ranges.push({ start, end, [key]: value })
  }
  setRangeFontName(s: number, e: number, v: FontName) {
    this.api.requireFont(v)
    this.range(s, e, 'font', v)
  }
  setRangeFontSize(s: number, e: number, v: number) {
    this.range(s, e, 'fontSize', v)
  }
  setRangeLineHeight(s: number, e: number, v: unknown) {
    this.range(s, e, 'lineHeight', v)
  }
  setRangeLetterSpacing(s: number, e: number, v: unknown) {
    this.range(s, e, 'letterSpacing', v)
  }
  setRangeTextCase(s: number, e: number, v: unknown) {
    this.range(s, e, 'textCase', v)
  }
  setRangeTextDecoration(s: number, e: number, v: unknown) {
    this.range(s, e, 'textDecoration', v)
  }
  setRangeFills(s: number, e: number, v: unknown[]) {
    checkPaints(v)
    this.range(s, e, 'fills', v)
  }
  setRangeBoundVariable(s: number, e: number, field: string, v: FakeVariable) {
    this.range(s, e, `var:${field}`, v.id)
  }
  async setRangeTextStyleIdAsync(s: number, e: number, id: string) {
    const style = this.api.textStyles.find((t) => t.id === id)
    if (!style) throw new Error(`no text style ${id}`)
    this.api.requireFont(style.fontName)
    this.range(s, e, 'textStyleId', id)
  }
  getRangeFills(s: number, e: number): unknown[] {
    const set = this.ranges.filter((r) => 'fills' in r && (r.start as number) <= s && (r.end as number) >= e)
    return set.length ? (set[set.length - 1].fills as unknown[]) : this.fills
  }
  setBoundVariable(field: string, v: FakeVariable) {
    if (this.type === 'TEXT' && ['fontSize', 'fontFamily', 'fontWeight', 'letterSpacing'].includes(field)) {
      throw new Error('use setRangeBoundVariable for text fields')
    }
    if (!(field in this) && !field.endsWith('Radius')) throw new Error(`can't bind ${field} on ${this.type}`)
    if (v.resolvedType !== 'FLOAT') throw new Error(`${field} needs a number variable`)
    this.bound[field] = v.id
  }
  setExplicitVariableModeForCollection(c: FakeCollection, modeId: string) {
    if (!c.modes.some((m) => m.modeId === modeId)) throw new Error('no such mode')
    this.explicitModes[c.id] = modeId
  }
  getRangeAllFontNames(s: number, e: number): FontName[] {
    const fonts = this.ranges.filter((r) => r.font && (r.start as number) < e && (r.end as number) > s)
    return fonts.length ? fonts.map((r) => r.font as FontName) : [this.fontName]
  }
  /** The ranges set for `key`, as [text, value] pairs. */
  styled(key: string): [string, unknown][] {
    return this.ranges
      .filter((r) => key in r)
      .map((r) => [this._characters.slice(r.start as number, r.end as number), r[key]])
  }

  // Vector.
  get vectorPaths() {
    return this._paths
  }
  set vectorPaths(paths: { windingRule: string; data: string }[]) {
    for (const p of paths) {
      if (!/^(\s*[MLCZ](\s+-?[\d.]+(e-?\d+)?)*)*\s*$/.test(p.data)) {
        throw new Error(`invalid path data: ${p.data}`)
      }
    }
    this._paths = paths
    const pts = paths.flatMap((p) => [...p.data.matchAll(/[ML]\s+(-?[\d.]+)\s+(-?[\d.]+)/g)])
    this.network = {
      vertices: pts.map((m) => ({ x: Number(m[1]), y: Number(m[2]) })),
      segments: pts.slice(1).map((_, i) => ({ start: i, end: i + 1 })),
    }
  }
  get vectorNetwork() {
    return this.network
  }
  async setVectorNetworkAsync(n: { vertices: Json[]; segments: Json[] }) {
    this.network = n
  }

  // Components.
  createInstance(): FakeNode {
    if (this.type !== 'COMPONENT') throw new Error('not a component')
    const inst = this.copy('INSTANCE', null)
    inst.mainComponent = this
    this.api.currentPage.children.push(inst)
    inst.parent = this.api.currentPage
    return inst
  }

  swapComponent(c: FakeNode) {
    const fresh = c.copy('INSTANCE', this.id)
    this.children = fresh.children
    for (const k of this.children) k.parent = this
    this.mainComponent = c
  }

  private copy(type: string, prefix: string | null): FakeNode {
    const id = prefix === null ? undefined : `I${prefix};${this.id.replace(/^I/, '')}`
    const n = new FakeNode(type, this.api, id)
    Object.assign(n, this, { id: n.id, type, parent: null, children: [] })
    n._transform = this._transform.map((r) => [...r])
    n.ranges = [...this.ranges]
    n.bound = { ...this.bound }
    const childPrefix = prefix ?? n.id
    n.children = this.children.map((c) => {
      const k = c.copy(c.type === 'COMPONENT' ? 'INSTANCE' : c.type, childPrefix)
      k.parent = n
      return k
    })
    return n
  }

  findAll(pred: (n: FakeNode) => boolean): FakeNode[] {
    const out: FakeNode[] = []
    for (const c of this.children) {
      if (pred(c)) out.push(c)
      out.push(...c.findAll(pred))
    }
    return out
  }

  findOne(pred: (n: FakeNode) => boolean): FakeNode | null {
    return this.findAll(pred)[0] ?? null
  }
}

function checkPaints(paints: unknown[]) {
  for (const p of paints as Json[]) {
    if (p.type === 'SOLID') {
      const c = p.color as Json
      if ('a' in c) throw new Error('a solid paint takes its alpha as opacity')
      for (const k of ['r', 'g', 'b']) {
        const v = c[k] as number
        if (!(v >= 0 && v <= 1)) throw new Error(`color ${k} out of range: ${v}`)
      }
    } else if (p.type === 'IMAGE') {
      if (!p.imageHash) throw new Error('image paint without a hash')
    } else if (String(p.type).startsWith('GRADIENT_')) {
      if (!Array.isArray(p.gradientStops) || p.gradientStops.length < 2) {
        throw new Error('a gradient needs two stops')
      }
    } else {
      throw new Error(`unknown paint type ${p.type}`)
    }
  }
}

export class FakeCollection {
  id = `VariableCollectionId:${nextId++}`
  modes = [{ modeId: `${nextId++}:0`, name: 'Mode 1' }]
  constructor(
    public name: string,
    private maxModes: number,
  ) {}
  renameMode(id: string, name: string) {
    const m = this.modes.find((x) => x.modeId === id)
    if (!m) throw new Error('no such mode')
    m.name = name
  }
  addMode(name: string) {
    if (this.modes.length >= this.maxModes) throw new Error('limited to ' + this.maxModes + ' modes')
    const m = { modeId: `${nextId++}:0`, name }
    this.modes.push(m)
    return m.modeId
  }
}

export class FakeVariable {
  id = `VariableID:${nextId++}`
  scopes = ['ALL_SCOPES']
  values: Record<string, unknown> = {}
  constructor(
    public name: string,
    public variableCollectionId: string,
    public resolvedType: string,
    private api: FakeFigma,
  ) {
    if (/[.{}]/.test(name)) throw new Error(`invalid variable name ${name}`)
  }
  setValueForMode(mode: string, value: unknown) {
    const v = value as Record<string, unknown>
    if (v && typeof v === 'object' && v.type === 'VARIABLE_ALIAS') {
      const target = this.api.vars.find((x) => x.id === v.id)
      if (!target || target.resolvedType !== this.resolvedType) throw new Error('alias of another type')
    } else if (this.resolvedType === 'COLOR') {
      if (typeof v !== 'object' || !('r' in v)) throw new Error(`not a colour: ${JSON.stringify(value)}`)
    } else if (this.resolvedType === 'FLOAT') {
      if (typeof value !== 'number') throw new Error(`not a number: ${JSON.stringify(value)}`)
    } else if (typeof value !== 'string') {
      throw new Error(`not a string: ${JSON.stringify(value)}`)
    }
    this.values[mode] = value
  }
}

export class FakeTextStyle {
  id = `S:${nextId++}`
  name = ''
  fontSize = 12
  lineHeight: unknown = { unit: 'AUTO' }
  letterSpacing: unknown = { unit: 'PIXELS', value: 0 }
  textCase = 'ORIGINAL'
  textDecoration = 'NONE'
  bound: Record<string, string> = {}
  private _font: FontName = { family: 'Inter', style: 'Regular' }
  constructor(private api: FakeFigma) {}
  get fontName() {
    return this._font
  }
  set fontName(f: FontName) {
    this.api.requireFont(f)
    this._font = f
  }
  setBoundVariable(field: string, v: FakeVariable) {
    this.bound[field] = v.id
  }
}

export interface FontName {
  family: string
  style: string
}

export class FakeFigma {
  root: FakeNode
  currentPage: FakeNode
  loaded = new Set<string>()
  removed = new Set<FakeNode>()
  images: Uint8Array[] = []
  notes: string[] = []
  viewport = { scrollAndZoomIntoView: () => {} }
  collections: FakeCollection[] = []
  vars: FakeVariable[] = []
  textStyles: FakeTextStyle[] = []
  variables = {
    getLocalVariableCollectionsAsync: async () => [...this.collections],
    getLocalVariablesAsync: async () => [...this.vars],
    createVariableCollection: (name: string) => {
      const c = new FakeCollection(name, this.maxModes)
      this.collections.push(c)
      return c
    },
    createVariable: (name: string, c: FakeCollection, type: string) => {
      if (this.vars.some((v) => v.variableCollectionId === c.id && v.name === name)) {
        throw new Error(`duplicate variable ${name}`)
      }
      const v = new FakeVariable(name, c.id, type, this)
      this.vars.push(v)
      return v
    },
    createVariableAlias: (v: FakeVariable) => ({ type: 'VARIABLE_ALIAS', id: v.id }),
    setBoundVariableForPaint: (p: Json, field: string, v: FakeVariable) => {
      if (p.type !== 'SOLID' || field !== 'color') throw new Error('only solid colours bind')
      if (v.resolvedType !== 'COLOR') throw new Error('needs a colour variable')
      return { ...p, boundVariables: { color: { type: 'VARIABLE_ALIAS', id: v.id } } }
    },
  }

  constructor(
    public fonts: FontName[] = [
      ...['Regular', 'Medium', 'Semi Bold', 'Bold', 'Italic', 'Bold Italic'].map((style) => ({
        family: 'Inter',
        style,
      })),
      ...['Regular', 'Semi Bold', 'Bold'].map((style) => ({ family: 'Source Sans Pro', style })),
    ],
    /** Pages the plan allows. */
    private maxPages = Infinity,
    /** Modes per collection the plan allows. */
    private maxModes = 4,
  ) {
    this.root = new FakeNode('DOCUMENT', this, '0:0')
    this.currentPage = new FakeNode('PAGE', this, '0:1')
    this.currentPage.name = 'Page 1'
    this.root.children.push(this.currentPage)
    this.currentPage.parent = this.root
  }

  requireFont(f: FontName) {
    if (!this.loaded.has(`${f.family}|${f.style}`)) {
      throw new Error(`unloaded font "${f.family} ${f.style}"`)
    }
  }

  private make(type: string) {
    const n = new FakeNode(type, this)
    this.currentPage.appendChild(n)
    return n
  }

  createFrame() {
    return this.make('FRAME')
  }
  createComponent() {
    return this.make('COMPONENT')
  }
  createRectangle() {
    return this.make('RECTANGLE')
  }
  createEllipse() {
    return this.make('ELLIPSE')
  }
  createVector() {
    return this.make('VECTOR')
  }
  createText() {
    return this.make('TEXT')
  }
  createNodeFromSvg(svg: string) {
    if (!svg.startsWith('<svg')) throw new Error('not SVG')
    const f = this.make('FRAME')
    f.appendChild(new FakeNode('VECTOR', this))
    return f
  }
  createPage() {
    if (this.root.children.length >= this.maxPages) throw new Error('page limit reached')
    const p = new FakeNode('PAGE', this)
    this.root.appendChild(p)
    return p
  }
  group(nodes: FakeNode[], parent: FakeNode) {
    if (nodes.length === 0) throw new Error('a group needs layers')
    const g = new FakeNode('GROUP', this)
    const at = Math.min(...nodes.map((n) => parent.children.indexOf(n)))
    parent.insertChild(at, g)
    for (const n of nodes) g.appendChild(n)
    return g
  }
  createImage(bytes: Uint8Array) {
    this.images.push(bytes)
    return { hash: `hash${this.images.length}` }
  }
  base64Decode(data: string) {
    return new Uint8Array(Buffer.from(data, 'base64'))
  }
  async listAvailableFontsAsync() {
    return this.fonts.map((fontName) => ({ fontName }))
  }
  async loadFontAsync(f: FontName) {
    if (!this.fonts.some((x) => x.family === f.family && x.style === f.style)) {
      throw new Error(`no font ${f.family} ${f.style}`)
    }
    this.loaded.add(`${f.family}|${f.style}`)
  }
  async getLocalTextStylesAsync() {
    return [...this.textStyles]
  }
  createTextStyle() {
    const t = new FakeTextStyle(this)
    this.textStyles.push(t)
    return t
  }
  async setCurrentPageAsync(p: FakeNode) {
    this.currentPage = p
  }
  notify(msg: string) {
    this.notes.push(msg)
  }
}

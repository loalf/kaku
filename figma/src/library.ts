// Design tokens as Figma variables and text styles, and the links from
// layers to them.

import type { LibrarySpec, NodeSpec, TextRun, TextStyleSpec, VariableSpec } from './format'
import type { FontPicker } from './fonts'

const TEXT_FIELDS = new Set(['fontSize', 'fontFamily', 'fontWeight', 'letterSpacing'])
/** Text properties whose variable names a font, which may be missing. */
const FONT_FIELDS = new Set(['fontFamily', 'fontWeight'])

export class Library {
  private vars = new Map<string, Variable>()
  private styles = new Map<string, { style: TextStyle; spec: TextStyleSpec }>()
  /** Collections whose active theme isn't their first mode. */
  private modes: [VariableCollection, string][] = []
  variableCount = 0
  styleCount = 0

  constructor(
    private fonts: FontPicker,
    private warn: (msg: string) => void,
  ) {}

  /** Create (or update, when they exist by name) the collections, variables
   * and text styles. */
  async create(spec: LibrarySpec) {
    const collections = await figma.variables.getLocalVariableCollectionsAsync()
    const variables = await figma.variables.getLocalVariablesAsync()
    const made: [VariableSpec, Variable, (string | null)[]][] = []
    for (const c of spec.collections) {
      let collection = collections.find((x) => x.name === c.name)
      const fresh = !collection
      collection ??= figma.variables.createVariableCollection(c.name)
      const modeIds: (string | null)[] = []
      const left: string[] = []
      let limit = ''
      for (const [i, name] of c.modes.entries()) {
        const mode = collection.modes.find((m) => m.name === name)
        if (mode) {
          modeIds.push(mode.modeId)
        } else if (fresh && i === 0) {
          collection.renameMode(collection.modes[0].modeId, name)
          modeIds.push(collection.modes[0].modeId)
        } else {
          try {
            modeIds.push(collection.addMode(name))
          } catch (e) {
            limit = message(e)
            left.push(name)
            modeIds.push(null)
          }
        }
      }
      const active = c.active ? c.modes.indexOf(c.active) : -1
      if (active >= 0 && !modeIds[active]) {
        // No room for the active theme, which the layers are drawn in: it
        // takes the place of another theme of this collection.
        const other = modeIds.findIndex((id, i) => id && i !== active)
        if (other >= 0) {
          collection.renameMode(modeIds[other]!, c.modes[active])
          modeIds[active] = modeIds[other]
          modeIds[other] = null
          left.splice(left.indexOf(c.modes[active]), 1, c.modes[other])
        }
      }
      if (left.length) {
        const kept = c.modes.filter((_, i) => modeIds[i])
        const them = left.map((m) => `"${m}"`).join(', ')
        this.warn(
          `collection "${c.name}" has room for only ${kept.length} mode${kept.length === 1 ? '' : 's'} ` +
            `in this file's Figma plan (${limit}), so it has ${kept.map((m) => `"${m}"`).join(', ')} ` +
            `but not ${them}. A file in a team on a paid plan has room for every theme; ` +
            `kaku figma --theme ${left[0]} imports ${left[0]} instead.`,
        )
      }
      if (active >= 0) {
        const id = modeIds[active]
        if (id && id !== collection.modes[0].modeId) this.modes.push([collection, id])
      }
      for (const v of c.variables) {
        const same = (x: Variable) => x.variableCollectionId === collection.id && x.name === v.name
        let variable = variables.find(same)
        if (variable && variable.resolvedType !== v.type) {
          this.warn(`variable "${v.name}" in "${c.name}" already exists with another type; left as it is`)
          continue
        }
        try {
          variable ??= figma.variables.createVariable(v.name, collection, v.type)
          if (v.scopes) variable.scopes = v.scopes
          this.vars.set(v.token, variable)
          made.push([v, variable, modeIds])
          this.variableCount++
        } catch (e) {
          this.warn(`variable "${v.name}" could not be created: ${message(e)}`)
        }
      }
    }
    // Values once every variable exists, since they may be aliases.
    for (const [v, variable, modeIds] of made) {
      for (const [i, value] of v.values.entries()) {
        const mode = modeIds[i]
        if (!mode) continue
        try {
          if (typeof value === 'object' && 'alias' in value) {
            const target = this.vars.get(value.alias)
            if (!target) throw new Error(`{${value.alias}} has no variable`)
            variable.setValueForMode(mode, figma.variables.createVariableAlias(target))
          } else {
            variable.setValueForMode(mode, value)
          }
        } catch (e) {
          this.warn(`variable "${v.name}": ${message(e)}`)
        }
      }
    }

    const styles = await figma.getLocalTextStylesAsync()
    for (const s of spec.textStyles) {
      try {
        const style = styles.find((x) => x.name === s.name) ?? figma.createTextStyle()
        style.name = s.name
        const { font, note } = this.fonts.pick(s)
        await this.fonts.load(font)
        style.fontName = font
        style.fontSize = s.fontSize
        style.lineHeight = { unit: 'PERCENT', value: s.lineHeight * 100 }
        style.letterSpacing = { unit: 'PIXELS', value: s.letterSpacing }
        style.textCase = s.textCase
        style.textDecoration = s.textDecoration
        for (const [field, token] of Object.entries(s.bindings)) {
          const v = this.vars.get(token)
          // Linking the font to a variable naming a font Figma lacks would
          // undo the substitution.
          if (!v || (note && FONT_FIELDS.has(field))) continue
          style.setBoundVariable(field as VariableBindableTextField, v)
        }
        this.styles.set(s.token, { style, spec: s })
        this.styleCount++
      } catch (e) {
        this.warn(`text style "${s.name}" could not be created: ${message(e)}`)
      }
    }
  }

  /** Show each imported page in the active themes. */
  applyModes(page: PageNode) {
    for (const [collection, mode] of this.modes) {
      page.setExplicitVariableModeForCollection(collection, mode)
    }
  }

  /** Link `node`'s properties to the variables and text style of its tokens. */
  async link(node: SceneNode, spec: NodeSpec) {
    for (const [field, token] of Object.entries(spec.tokens ?? {})) {
      try {
        if (field === 'textStyle') {
          if (node.type === 'TEXT' && spec.type === 'TEXT') await this.textStyle(node, spec.runs, token)
          continue
        }
        const v = this.vars.get(token)
        if (!v) continue
        if (field === 'fills' || field === 'strokes') {
          this.paint(node, field, v, spec)
        } else if (TEXT_FIELDS.has(field)) {
          if (node.type !== 'TEXT' || spec.type !== 'TEXT' || node.characters.length === 0) continue
          if (FONT_FIELDS.has(field) && spec.runs.some((r) => this.fonts.pick(r).note)) continue
          node.setRangeBoundVariable(0, node.characters.length, field as VariableBindableTextField, v)
        } else {
          node.setBoundVariable(field as VariableBindableNodeField, v)
        }
      } catch (e) {
        this.warn(`"${spec.name}": ${field} could not be linked to {${token}}: ${message(e)}`)
      }
    }
  }

  private paint(node: SceneNode, field: 'fills' | 'strokes', v: Variable, spec: NodeSpec) {
    const bind = (p: Paint): Paint =>
      p.type === 'SOLID'
        ? // The variable's colour carries its alpha.
          figma.variables.setBoundVariableForPaint({ ...p, opacity: 1 }, 'color', v)
        : p
    if (node.type === 'TEXT' && field === 'fills' && spec.type === 'TEXT') {
      let at = 0
      for (const r of spec.runs) {
        const end = at + r.text.length
        if (end > at) {
          const fills = node.getRangeFills(at, end)
          if (Array.isArray(fills)) node.setRangeFills(at, end, fills.map(bind))
        }
        at = end
      }
      return
    }
    if (!(field in node)) return
    const paints = (node as unknown as Record<string, unknown>)[field]
    if (Array.isArray(paints) && paints.length === 1) {
      ;(node as unknown as Record<string, Paint[]>)[field] = paints.map(bind)
    }
  }

  /** Apply a text style to the runs that look like it (not, for example,
   * the bold words of a text whose style is regular). */
  private async textStyle(node: TextNode, runs: TextRun[], token: string) {
    const found = this.styles.get(token)
    if (!found) return
    const { style, spec } = found
    const near = (a: number, b: number) => Math.abs(a - b) < 0.01
    let at = 0
    for (const r of runs) {
      const end = at + r.text.length
      const same =
        r.fontFamily.toLowerCase() === spec.fontFamily.toLowerCase() &&
        r.fontWeight === spec.fontWeight &&
        r.italic === spec.italic &&
        near(r.fontSize, spec.fontSize) &&
        near(r.lineHeight, spec.lineHeight) &&
        near(r.letterSpacing, spec.letterSpacing) &&
        r.textCase === spec.textCase &&
        r.textDecoration === spec.textDecoration
      if (same && end > at) await node.setRangeTextStyleIdAsync(at, end, style.id)
      at = end
    }
  }
}

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}

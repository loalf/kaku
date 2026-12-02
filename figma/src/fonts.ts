// Picking the Figma font for a family, weight and slant, and loading it.

import type { TextRun } from './format'

/** Other names a family goes by in Figma's font list. */
const ALIASES: Record<string, string[]> = {
  'source sans pro': ['Source Sans 3'],
  'source serif pro': ['Source Serif 4'],
  'source code pro': ['Source Code Pro'],
}

/** Used when a family is not available at all. */
const FALLBACK_FAMILY = 'Inter'

const STYLE_WEIGHTS: [string, number][] = [
  ['thin', 100],
  ['hairline', 100],
  ['extralight', 200],
  ['ultralight', 200],
  ['light', 300],
  ['regular', 400],
  ['normal', 400],
  ['book', 400],
  ['roman', 400],
  ['medium', 500],
  ['semibold', 600],
  ['demibold', 600],
  ['bold', 700],
  ['extrabold', 800],
  ['ultrabold', 800],
  ['black', 900],
  ['heavy', 900],
]

/** The weight and slant a style name such as "Semi Bold Italic" stands for. */
export function styleWeight(style: string): { weight: number; italic: boolean } {
  let s = style.toLowerCase().replace(/[\s_-]+/g, '')
  const italic = /italic|oblique/.test(s)
  s = s.replace(/italic|oblique/g, '')
  if (s === '') return { weight: 400, italic }
  const exact = STYLE_WEIGHTS.find(([name]) => name === s)
  if (exact) return { weight: exact[1], italic }
  // "Display Bold", "Condensed Light"…: the longest weight name it ends with.
  const suffix = [...STYLE_WEIGHTS]
    .sort((a, b) => b[0].length - a[0].length)
    .find(([name]) => s.endsWith(name))
  return { weight: suffix ? suffix[1] : 400, italic }
}

export interface Resolved {
  font: FontName
  /** Why it isn't exactly the font asked for, if it isn't. */
  note?: string
}

export class FontPicker {
  private byFamily = new Map<string, FontName[]>()
  private cache = new Map<string, Resolved>()
  private loaded = new Set<string>()

  constructor(available: Font[]) {
    for (const { fontName } of available) {
      const key = fontName.family.toLowerCase()
      const list = this.byFamily.get(key) ?? []
      list.push(fontName)
      this.byFamily.set(key, list)
    }
  }

  /** The font for a run: the family (or an alias of it, or Inter) in its
   * nearest style. */
  pick(run: Pick<TextRun, 'fontFamily' | 'fontWeight' | 'italic'>): Resolved {
    const key = `${run.fontFamily}|${run.fontWeight}|${run.italic}`
    const cached = this.cache.get(key)
    if (cached) return cached
    const wanted = run.fontFamily.toLowerCase()
    const names = [wanted, ...(ALIASES[wanted] ?? []).map((a) => a.toLowerCase())]
    let styles: FontName[] | undefined
    let family = run.fontFamily
    for (const n of names) {
      styles = this.byFamily.get(n)
      if (styles) break
    }
    let note: string | undefined
    if (!styles) {
      styles = this.byFamily.get(FALLBACK_FAMILY.toLowerCase()) ?? [
        { family: FALLBACK_FAMILY, style: 'Regular' },
      ]
      note = `font "${family}" is not available in Figma; used ${FALLBACK_FAMILY}`
      family = FALLBACK_FAMILY
    }
    let best = styles[0]
    let bestScore = Infinity
    for (const f of styles) {
      const { weight, italic } = styleWeight(f.style)
      const score = Math.abs(weight - run.fontWeight) + (italic === run.italic ? 0 : 1000)
      if (score < bestScore) {
        best = f
        bestScore = score
      }
    }
    if (!note && bestScore > 0) {
      const slant = run.italic ? ' italic' : ''
      note = `"${family}" has no weight ${run.fontWeight}${slant}; used ${best.style}`
    }
    const resolved = { font: best, note }
    this.cache.set(key, resolved)
    return resolved
  }

  async load(font: FontName): Promise<void> {
    const key = `${font.family}|${font.style}`
    if (this.loaded.has(key)) return
    await figma.loadFontAsync(font)
    this.loaded.add(key)
  }
}

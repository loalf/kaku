// The document `kaku figma` writes (src/figma.rs in the kaku repository).
// Properties named like Figma's take Figma's values and are assigned as they
// are; the rest are described here.

export const FORMAT = 'kaku-figma'
export const VERSION = 1

export interface KakuDocument {
  format: typeof FORMAT
  version: number
  name: string
  pages: PageSpec[]
  /** Bitmaps by id, as base64 PNG, JPEG or GIF. */
  images: Record<string, { mime: string; data: string }>
  /** Design tokens, as variables and text styles. */
  variables?: LibrarySpec | null
  /** What `kaku figma` could not carry over exactly. */
  warnings: string[]
}

export interface PageSpec {
  name: string
  background: RGB | null
  children: NodeSpec[]
}

export interface LibrarySpec {
  collections: CollectionSpec[]
  textStyles: TextStyleSpec[]
}

export interface CollectionSpec {
  name: string
  modes: string[]
  /** The mode of the active theme, when it isn't the first. */
  active?: string | null
  variables: VariableSpec[]
}

export interface VariableSpec {
  /** Figma's name, with `/` between groups. */
  name: string
  /** The token's name, as layers refer to it. */
  token: string
  type: 'COLOR' | 'FLOAT' | 'STRING'
  scopes?: VariableScope[]
  /** One per mode: a value, or another token's variable. */
  values: (RGBA | number | string | { alias: string })[]
}

export interface TextStyleSpec
  extends Pick<
    TextRun,
    | 'fontFamily'
    | 'fontWeight'
    | 'italic'
    | 'fontSize'
    | 'lineHeight'
    | 'letterSpacing'
    | 'textCase'
    | 'textDecoration'
  > {
  name: string
  token: string
  /** Properties linked to a token's variable. */
  bindings: Partial<Record<'fontSize' | 'fontFamily' | 'fontWeight' | 'letterSpacing', string>>
}

/** Properties linked to tokens: `fills`, `strokes`, `strokeWeight`,
 * `opacity`, the corner radii, and for texts `textStyle`, `fontSize`,
 * `fontFamily`, `fontWeight` and `letterSpacing`. */
export type TokenLinks = Record<string, string>

export type PaintSpec =
  | { type: 'SOLID'; color: RGB; opacity?: number; visible?: boolean }
  | {
      type: 'GRADIENT_LINEAR' | 'GRADIENT_RADIAL'
      gradientTransform: Transform
      gradientStops: ColorStop[]
      opacity?: number
      visible?: boolean
    }
  | {
      type: 'IMAGE'
      /** A key of `images`. */
      image: string
      scaleMode: 'FILL' | 'CROP'
      opacity?: number
      visible?: boolean
    }

export type EffectSpec =
  | {
      type: 'DROP_SHADOW' | 'INNER_SHADOW'
      color: RGBA
      offset: Vector
      radius: number
      spread: number
      visible: boolean
      blendMode: BlendMode
    }
  | { type: 'LAYER_BLUR'; blurType: 'NORMAL'; radius: number; visible: boolean }

export interface TextRun {
  text: string
  fontFamily: string
  /** 100–900. */
  fontWeight: number
  italic: boolean
  fontSize: number
  /** A multiple of the font size. */
  lineHeight: number
  /** In pixels. */
  letterSpacing: number
  textCase: TextCase
  textDecoration: TextDecoration
  fills: PaintSpec[]
}

interface BaseSpec {
  id: string
  name: string
  visible?: false
  opacity?: number
  blendMode?: BlendMode
  effects?: EffectSpec[]
  /** In a component copy: the id of the layer of the main this one stands for. */
  ref?: string
  tokens?: TokenLinks
}

interface Placed {
  /** Relative to the containing frame (or page), as Figma's own. */
  relativeTransform: Transform
}

interface Sized extends Placed {
  width: number
  height: number
}

interface Painted {
  fills?: PaintSpec[]
  strokes?: PaintSpec[]
  strokeWeight?: number
  strokeAlign?: 'INSIDE' | 'OUTSIDE' | 'CENTER'
  dashPattern?: number[]
}

export interface FrameSpec extends BaseSpec, Sized, Painted {
  type: 'FRAME'
  clipsContent: boolean
  /** Top left, top right, bottom right, bottom left. */
  cornerRadii?: [number, number, number, number]
  children: NodeSpec[]
  /** This frame is the main of that component. */
  mainOf?: string
  /** This frame is a copy of that component. */
  instanceOf?: string
}

export interface GroupSpec extends BaseSpec {
  type: 'GROUP'
  /** The first (bottom) child masks the others. */
  isMask?: boolean
  children: NodeSpec[]
}

export interface RectangleSpec extends BaseSpec, Sized, Painted {
  type: 'RECTANGLE'
  cornerRadii?: [number, number, number, number]
}

export interface EllipseSpec extends BaseSpec, Sized, Painted {
  type: 'ELLIPSE'
}

export interface VectorSpec extends BaseSpec, Placed, Painted {
  type: 'VECTOR'
  vectorPaths: VectorPath[]
  /** Start and end of open paths. */
  strokeCaps?: [StrokeCap, StrokeCap]
}

export interface TextSpec extends BaseSpec, Sized, Painted {
  type: 'TEXT'
  characters: string
  /** In order; their texts make up `characters`. */
  runs: TextRun[]
  textAlignHorizontal: 'LEFT' | 'CENTER' | 'RIGHT' | 'JUSTIFIED'
  textAlignVertical: 'TOP' | 'CENTER' | 'BOTTOM'
  textAutoResize: 'NONE' | 'HEIGHT' | 'WIDTH_AND_HEIGHT'
}

/** Content Figma has no layers for, drawn by kaku as SVG. */
export interface SvgSpec extends BaseSpec, Sized {
  type: 'SVG'
  svg: string
}

export type NodeSpec =
  | FrameSpec
  | GroupSpec
  | RectangleSpec
  | EllipseSpec
  | VectorSpec
  | TextSpec
  | SvgSpec

# The .kaku format: specification

Format version **0.1** (draft), as implemented by `kaku` 0.1.0.

This document defines what a `.kaku` file is and what it means. It is the
reference for anyone writing a parser, a generator or an editor plugin. To
learn the format by example, read the guide, [kaku.md](kaku.md), instead.

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.
Sections marked *(informative)* describe how `kaku` behaves but are not part
of the format.

## Contents

1. [Overview](#1-overview)
2. [Source text](#2-source-text)
3. [Lexical structure](#3-lexical-structure)
4. [Statements and nesting](#4-statements-and-nesting)
5. [Values](#5-values)
6. [Document statements](#6-document-statements)
7. [Shapes](#7-shapes)
8. [Options](#8-options)
9. [Styles](#9-styles)
10. [Components](#10-components)
11. [Design tokens](#11-design-tokens)
12. [Validity and diagnostics](#12-validity-and-diagnostics)
13. [Compiling to Penpot (informative)](#13-compiling-to-penpot-informative)
14. [Grammar summary](#14-grammar-summary)
15. [Known limitations and open questions](#15-known-limitations-and-open-questions)

## 1. Overview

A `.kaku` file describes a drawing as a tree of shapes, one shape per line,
with indentation for nesting. It also holds what the shapes refer to: a colour
palette, reusable styles, components and design tokens.

```
palette pot=#E4572E metal=#3B3B45

board "Cooking pot" 400x400 #FFF3E2
  group Pot
    rect Body 90,172 220x152 pot r=0,0,44,44
    rect Handle 52,196 50x20 metal r=10 mirror=center
```

Every value the target format stores redundantly (ids, bounding boxes,
transform matrices, text box sizes) is derived by the compiler and MUST NOT
be written in the file.

Files use the extension `.kaku`. The media type is not registered;
`text/x-kaku` is suggested.

## 2. Source text

- A file MUST be UTF-8 text. There is no byte-order mark handling: a BOM at the
  start of the first line becomes part of its first word.
- Lines end with LF or CR LF. A line's number, used in diagnostics, is
  1-based.
- **Indentation** is the run of whitespace at the start of a line. It MUST
  NOT contain a tab (error: *indent with spaces, not tabs*). Its width is
  the number of characters in it.
- A line is skipped entirely when, after its indentation, it:
  - is empty;
  - starts with `//`;
  - is exactly `#`;
  - starts with `#` followed by a space or a tab.

  So `# a note` is a comment line, but `#FFF` at the start of a line is not
  (it is a word, and an invalid keyword).

## 3. Lexical structure

The rest of a line after its indentation is split into **tokens**. Tokens
are separated by whitespace, except inside parentheses or quotes.

### 3.1 Token kinds

| Token | Form | Example |
|---|---|---|
| String | `"` … `"` | `"Hello\nworld"` |
| Option | `key=value` or `key="value"` | `r=12`, `name="Main CTA"` |
| Word | anything else | `rect`, `90,172`, `220x152`, `#E4572E`, `bold` |

**Strings.** A string starts at `"` and runs to the next unescaped `"`. Inside
it, `\n` is a line break, `\t` a tab, and `\` followed by any other
character is that character (so `\"` is a quote and `\\` a backslash). A
string that is still open at the end of the line is an error.

**Words and options.** Any other token runs until whitespace that is not
inside parentheses. While scanning:

- `(` increases a nesting depth and `)` decreases it. Whitespace at depth
  greater than zero is **removed**: `linear(#fff, #000, 90)` is the single
  token `linear(#fff,#000,90)`.
- The first `=` at depth zero turns the token into an option: the text
  before it is the **key**, the text after it the **value**. If the
  character after `=` is `"`, the value is a string (as above), and the token
  ends at its closing quote. An empty key (a token starting with `=`) is an
  error.
- Later `=` signs are part of the value.

**Comments at the end of a line.** A word that is exactly `#`, or that
starts with `//`, ends the line: it and everything after it are ignored. A
`#` glued to other text (`#E4572E`, `a#b`) is not a comment. An option's
value never starts a comment.

### 3.2 Word forms

A word that is not a keyword is classified by its shape, in this order:

| Form | Rule | Examples |
|---|---|---|
| Number | a finite decimal number: optional sign, digits, optional fraction, optional exponent | `12`, `-0.5`, `.5`, `1e3` |
| Point | two numbers separated by the **first** `,` | `90,172`, `-4,0.5` |
| Size | two numbers separated by the **first** lowercase `x` | `220x152`, `0.5x10` |
| Bare word | anything else | `pot`, `#E4572E`, `hidden`, `1,2,3` |

There is no space inside a point or a size: `90, 172` is two words.

### 3.3 Names

Statements that take a name (shapes, pages, styles, token sets, themes, the
file) read it from the token right after the keyword. A name is either a
non-empty string or a bare word (not a number, point or size). A name that
contains spaces, or that looks like a number (`"2026"`), MUST be quoted.

Names of shapes, components, palette colours and styles MAY contain `/`. In
component and palette names it separates groups in Penpot's assets panel
(`Button/Primary`); in `use` overrides it is a path (section 10.3).

## 4. Statements and nesting

Every line that is not skipped is a **statement**. Its first token MUST be a
bare word, the **keyword**:

| Keyword | Kind | Indentation |
|---|---|---|
| `file`, `page`, `palette`, `style`, `tokens`, `theme` | document statements (section 6) | MUST be 0 |
| `component` | shape (component definition) | MUST be 0 |
| `board`, `group`, `rect`, `ellipse`, `circle`, `path`, `line`, `poly`, `text`, `image`, `use` | shapes (section 7) | any |

Any other keyword is an error. The lines inside a `tokens` block are the
exception: there the keyword is a token type (section 11.2).

### 4.1 Nesting

Shapes form a tree. `board`, `component` and `group` are **containers**; no
other shape may have children.

A parser keeps a stack of open shapes, each with its indentation. When a
shape statement with indentation *i* is read:

1. Every open shape whose indentation is greater than or equal to *i* is
   closed. A closed shape becomes the last child of the open shape below it
   on the stack, or, if there is none, a top-level shape of the current page.
2. If a shape is still open, it is the new shape's parent, and it MUST be a
   container (error otherwise).
3. The new shape is opened with indentation *i*.

At the end of the file, every open shape is closed. Indentation only has to
increase to nest; the amount is free, and siblings need not line up
(the parent is always the nearest open shape with smaller indentation).
Two spaces per level is RECOMMENDED.

`page` and `tokens` close every open shape. The other document statements
(`file`, `palette`, `style`, `theme`) do not change the stack.

Children are painted in order: later siblings paint on top of earlier ones.

### 4.2 Pages

Shapes belong to the current page. Shapes before the first `page` statement
go to an implicit page named `Page 1`. A document with no shapes at all, on
any page, is invalid.

## 5. Values

### 5.1 Numbers, points and sizes

Coordinates and sizes are in pixels and MAY be negative or fractional. `X,Y`
is a point and `WxH` a size (section 3.2).

**Coordinate system.** The origin is the top-left corner of the nearest
enclosing board or component, x to the right, y down. Groups do not move the
origin. Shapes at the top level of a page use page coordinates.

### 5.2 Colours

```
colour  = base [ "@" opacity ]
base    = hex | palette-name | "{" token-name "}" | "white" | "black"
hex     = "#" (3 | 4 | 6 | 8 hex digits)
opacity = number [ "%" ]
```

- `#RGB` and `#RGBA` expand each digit (`#F08` = `#FF0088`). The last pair
  of `#RRGGBBAA` (or the last digit of `#RGBA`) is an alpha.
- `@opacity` multiplies the colour's alpha. It is a number from 0 to 1, or a
  percentage (`pot@50%`). Values outside 0..1 are errors.
- A palette name refers to a `palette` entry (section 6.3). A `{token}` refers
  to a colour token (section 11).
- `white` and `black` are the only colour names. No other CSS colour names
  exist.
- `none` is not a colour, but MAY appear wherever a fill is expected
  (section 7.2).

### 5.3 Gradients

A gradient MAY be used wherever a fill is expected (not for strokes, text
colour or shadows):

```
linear(C1,C2,...[,ANGLE])
radial(C1,C2,...)
```

- There MUST be at least two colours. Any colour form of section 5.2 is
  allowed for a stop, including `{token}` and `@opacity`.
- Stops are spaced evenly from 0 to 1. Stop positions cannot be given.
- `ANGLE` is in degrees, optionally followed by `deg`. It is recognised only
  as the last item, and only for `linear`. The default is 180. 0 runs to the
  top, 90 to the right, 180 to the bottom, 270 to the left, like CSS.

**Gradient geometry.** Gradients are defined in the shape's box, with that
box normalised to the unit square (0,0 top-left, 1,1 bottom-right). For a
linear gradient with angle θ:

```
start = (0.5 − sin θ / 2, 0.5 + cos θ / 2)
end   = (0.5 + sin θ / 2, 0.5 − cos θ / 2)
```

This differs from CSS in two ways that matter for non-square boxes:

1. The gradient line is computed on the unit square, then stretched with the
   box. On a 400x100 box, `45` does not run at 45° on screen.
2. The line has length 1 in unit coordinates. For diagonal angles the box's
   corners lie beyond its ends, so the end colours extend into the corners
   (they clamp) instead of reaching exactly to them, as CSS does.

A radial gradient is centred in the box and reaches its edges (an ellipse
inscribed in the box); outside it, the last colour continues.

## 6. Document statements

### 6.1 `file`

```
file NAME
```

The name of the Penpot file. Default: the `.kaku` file's name without its
extension. If several `file` statements are given, the last one wins.

### 6.2 `page`

```
page NAME [bg=COLOUR]
```

Starts a new page; the following shapes belong to it. `bg=` sets the page's
canvas colour. Pages appear in the order they are written. Any other option
is an error.

### 6.3 `palette`

```
palette NAME=#HEX[@OPACITY] ...
```

Defines named colours. A line MAY define any number of them, and a document
MAY have any number of `palette` lines. Every entry MUST be an option whose
value starts with `#`. A palette entry cannot refer to another palette entry
or to a token. If a name is defined twice, the later definition wins.

Palette colours become library colours. A shape that uses a palette name
without `@` is linked to the library colour; with `@` it gets the colour's
value, unlinked.

A palette name SHOULD NOT be `white`, `black` or `none`.

### 6.4 `style`

```
style NAME [bare words...] [options...]
```

Saves options under a name, to be applied with `style=` (section 9). The
bare words MAY be colours and flags; points, sizes, numbers and strings are
errors where the style is used. If a name is defined twice, the later
definition wins.

### 6.5 `tokens` and `theme`

Design tokens are defined in section 11.

## 7. Shapes

### 7.1 Shape statements

```
KEYWORD NAME [positional arguments...] [options...]
```

The name is REQUIRED (section 3.3). The positional arguments are the strings
and words after the name, matched by their **form**, not their position. The
order in the table is the RECOMMENDED one. Options (`key=value`) MAY appear
anywhere after the name.

| Shape | Points | Sizes | Numbers | Strings | Meaning |
|---|---|---|---|---|---|
| `board NAME WxH [X,Y] [fill]` | 0–1 | 1 | 0 | 0 | A frame (artboard) |
| `component NAME WxH [X,Y] [fill]` | 0–1 | 1 | 0 | 0 | A component's main (section 10) |
| `group NAME` | 0 | 0 | 0 | 0 | Groups its children |
| `rect NAME X,Y WxH [fill]` | 1 | 1 | 0 | 0 | Rectangle with its top-left at X,Y |
| `ellipse NAME X,Y WxH [fill]` | 1 | 1 | 0 | 0 | Ellipse inscribed in that box |
| `circle NAME CX,CY R [fill]` | 1 | 0 | 1 | 0 | Circle by centre and radius (an ellipse) |
| `poly NAME X,Y X,Y X,Y ... [fill]` | ≥3 | 0 | 0 | 0 | Closed polygon |
| `line NAME X1,Y1 X2,Y2` | 2 | 0 | 0 | 0 | Straight open path |
| `path NAME "d" [fill]` | 0 | 0 | 0 | 1 | SVG path data (section 7.4) |
| `text NAME X,Y [WxH] "content" [colour]` | 1 | 0–1 | 0 | 1 | Text (section 7.5) |
| `image NAME X,Y WxH "file"` | 1 | 1 | 0 | 1 | Bitmap (section 7.6) |
| `use COMPONENT X,Y [overrides]` | 1 | 0 | 0 | 0 | A component copy (section 10.2) |

Any other count is an error. The remaining positional arguments are bare
words: each is either a **flag** of the shape (section 8.4) or a **colour**.

### 7.2 Fills

For every shape except `text`, `image` and `use`, the fill list is:

1. the bare-word colours on the line, in order, then
2. every `fill=` option, in order;
3. if both are empty, the colours of the shape's styles (section 9).

Each entry is a colour, a gradient, or `none`. `none` discards the entries
before it. The remaining fills are painted in order, **later ones on top**.

Defaults, when the list is empty:

| Shape | Default |
|---|---|
| `board`, `component` | white |
| `rect`, `ellipse`, `circle`, `poly` | `#B1B2B5`, but only if the shape has no stroke either |
| `path`, `line` | no fill |

A `group` MUST NOT have a fill, and an `image` MUST NOT have a fill colour.

### 7.3 Boards

`clip=yes` (default) or `clip=no`. With `clip=no`, content outside the
board is shown. `true` and `false` are also accepted.

Boards MAY be nested. Placement:

- A board or component with `X,Y` is placed there.
- A top-level board or component without a position is placed to the right
  of the previous ones on the same page: the first at 0,0, each next one at
  y = 0 and x = the largest right edge so far plus 100.
- A nested board without a position is placed at its parent's origin.

### 7.4 Paths

The string holds SVG path data: commands `M L H V C S Q T A Z`, upper case
absolute and lower case relative, with the usual SVG number syntax (commas
and whitespace separate numbers; implicit repeated commands are allowed).
Coordinates are relative to the enclosing board (section 5.1).

A path is **closed** if its last command is `Z`/`z`. Paths have no fill
unless one is given.

### 7.5 Text

```
text NAME X,Y [WxH] "content" [colour] [options]
```

**Content.** `\n` in the string starts a new paragraph. `**` toggles bold:
the content of each paragraph is split at `**`, and every second part gets
weight 700. There is no way to write a literal `**`.

**Box.** X,Y is the top-left of the text box. The box's size is one of:

| Given | Sizing | Box |
|---|---|---|
| nothing | auto width | fits the text; paragraphs don't wrap |
| `w=N` | auto height | N wide; text wraps, the height fits it |
| `WxH` | fixed | as given; text wraps, and may overflow |

Giving both `WxH` and `w=` is an error. The compiler measures auto sizes
with the text's font. The result depends on the font files, so it is
implementation-defined to within a pixel or so.

**Colour.** The last of: the line's bare-word colours, `color=` options and
`fill=` options, in that order. If there is none, the style's colour; if
there is none, black. Gradients are not allowed.

**Text options and defaults:**

| Option | Meaning | Default |
|---|---|---|
| `size=N` | font size in px, > 0 | 14 |
| `font=FAMILY` | font family (a Google Fonts name) | Source Sans Pro |
| `weight=W` | 1–1000 or a name: `thin` 100, `extralight` 200, `light` 300, `regular`/`normal` 400, `medium` 500, `semibold` 600, `bold` 700, `extrabold` 800, `black` 900 | 400 |
| `lh=N` | line height, as a multiple of the font size | 1.2 |
| `ls=N` | letter spacing in px | 0 |
| `align=` | `left`, `center`, `right`, `justify` | `left` |
| `valign=` | `top`, `center`, `bottom` (matters for fixed boxes) | `top` |
| `typo={token}` | a typography token (section 11.5) | — |
| `color=C` | text colour | black |
| `w=N` | wrap width (auto height) | — |

Flags: `italic`, `underline`, `strike`, `upper`, `lower`, `capitalize` (and
`hidden`). If several case flags are given, `upper` wins over `lower`, which
wins over `capitalize`. `underline` wins over `strike`.

The text's own options win over those of a `typo=` token.

### 7.6 Images

```
image NAME X,Y WxH "file" [options]
```

The path is relative to the directory of the `.kaku` file. The file MUST be
PNG, JPEG or WebP (by content, not by extension). The image is embedded in
the output.

`fit=cover` (default) keeps the image's aspect ratio and fills the box.
`fit=stretch` stretches it to the box. `r=` rounds the corners.

## 8. Options

### 8.1 Which shapes take which options

| Shapes | Options |
|---|---|
| `rect`, `ellipse`, `circle`, `poly`, `line`, `path` | `fill stroke cap start end dash opacity blend blur shadow inner-shadow rotate mirror mirror-y repeat style`, plus `r` for `rect` |
| `image` | as `rect`, plus `fit` |
| `text` | as `path`, plus `size font weight lh ls typo align valign w color` |
| `group` | `opacity blend blur shadow inner-shadow rotate mirror mirror-y repeat style` |
| `board`, `component` | `fill stroke dash opacity blend blur shadow inner-shadow style r clip` |
| `use` | `name hide repeat`, and overrides (section 10.2) |

An option a shape doesn't take is an error. So is an option that the shape
takes but that has no effect in that position.

`fill`, `stroke`, `shadow` and `inner-shadow` are **repeatable**: every
occurrence counts. For any other option given more than once, the last one
wins.

### 8.2 Look

| Option | Value | Meaning |
|---|---|---|
| `fill=` | colour, gradient or `none` | Adds a fill (section 7.2) |
| `stroke=` | `COLOUR[/WIDTH[/ALIGN]]` | Adds a stroke. WIDTH is a number ≥ 0 or a `{token}`, default 1. ALIGN is `inner`, `outer` or `center`; the default is `inner` for closed shapes and `center` for `line` and open paths. |
| `cap=` | see below | Both line ends, of every stroke |
| `start=`, `end=` | see below | The first or last end; overrides `cap=` |
| `dash=` | `solid`, `dashed`, `dotted`, `mixed` | Stroke style, for every stroke |
| `r=` | `N` or `TL,TR,BR,BL` | Corner radii (≥ 0); each MAY be a `{token}` |
| `opacity=` | 0..1 or `{token}` | Layer opacity |
| `blend=` | `normal multiply screen overlay darken lighten color-dodge color-burn hard-light soft-light difference exclusion hue saturation color luminosity` | Blend mode |
| `blur=` | number ≥ 0 | Layer blur |
| `shadow=` | `X,Y[,BLUR[,SPREAD]][,COLOUR]` | Drop shadow. BLUR and SPREAD default to 0; COLOUR to `#000@0.2`. |
| `inner-shadow=` | as `shadow=` | Inner shadow |

Line ends: `round`, `square`, `butt` (or `none`, the plain end), `arrow`,
`triangle`, `circle`, `diamond`, `box`.

A `line` with no stroke gets one: black, 1px, centred.

### 8.3 Geometry

| Option | Value | Meaning |
|---|---|---|
| `rotate=` | degrees or `{token}` | Clockwise, about the centre of the shape's box |
| `repeat=` | `N[,DX[,DY]]` | N shapes in total (N ≥ 1, whole number): the original plus N−1 copies, the k-th moved by k·DX, k·DY. DX and DY default to 0. Copies are named `NAME 2`, `NAME 3`… |
| `mirror=` | x or `center` | Adds a copy reflected across the vertical line at that x. The copy is named `NAME (mirrored)`. |
| `mirror-y=` | y or `center` | The same, across a horizontal line |

The x or y of `mirror=` is relative to the enclosing board (section 5.1).
`center` is the centre of the enclosing board.

The operations apply in this order: **rotate, then repeat, then mirror**. A
mirror reflects every shape that `repeat` made. Rotating a `path` or a
`group` turns its points (or children) rather than setting a rotation, so
such a rotation cannot stay linked to a token.

### 8.4 Flags

A flag is a bare word that switches something on.

| Flag | Shapes |
|---|---|
| `hidden` | all except `use`: the layer is hidden |
| `italic`, `underline`, `strike`, `upper`, `lower`, `capitalize` | `text` (section 7.5) |

Any other bare word on a shape line is read as a colour.

## 9. Styles

A shape applies saved styles with `style=NAME` or `style=NAME,NAME,...`. If
`style=` is given more than once, the last one is used. Each name MUST be
defined by a `style` statement (anywhere in the file).

The style options are merged as follows:

1. A key the shape sets itself is never taken from a style, not even for
   repeatable options. If a shape has its own `shadow=`, no style shadows
   apply.
2. Keys the shape's kind doesn't take (section 8.1) are ignored, so one style
   can serve texts and rectangles.
3. Among the styles, a later one wins over an earlier one. Repeatable options
   from all the styles accumulate.
4. The styles' flags are added to the shape's.
5. The styles' colours are used only if the line gives no fill (or, for
   text, no colour) of its own.

A style that sets any of `size font weight lh ls` without a `{token}`, and
has no `typo=`, also defines a **library typography** with that name (section
13). A text that uses such a style is linked to it, unless the text sets
`size font weight lh ls` itself or uses a token for anything but its colour.

## 10. Components

### 10.1 Definitions

```
component NAME WxH [X,Y] [fill] [options]
  ...children
```

A component definition MUST be at indentation 0. It takes the same arguments
and options as a `board`, and its children are laid out like a board's.
The definition is also the component's **main**: it is drawn on the page
where it is written, at X,Y or at the next free position (section 7.3).

- Names MUST be unique across the document. A `/` in the name puts the
  component in a group (`Button/Primary` is `Primary` in group `Button`).
- A component MAY be used before its definition, and from any page.
- A component MAY contain copies of other components (nested copies). A
  component MUST NOT contain a copy of itself, directly or indirectly.

### 10.2 Copies

```
use COMPONENT X,Y [name="Layer"] [hide=A,B,...] [repeat=N,DX,DY] [OVERRIDE...]
```

The copy has the component's size, with its top-left at X,Y (relative to the
enclosing board). Its layer name is the last part of the component's name
unless `name=` is given. `hide=` hides the named shapes inside the copy, and
`repeat=` works as in section 8.3. No other positional arguments, flags or
options are allowed.

Any other option is an **override**, `TARGET=VALUE` or `TARGET.ATTR=VALUE`:

| Override | Target | Effect |
|---|---|---|
| `T="text"` | a text | Replaces the content (with `\n` and `**`, section 7.5). Auto-sized texts are measured again. |
| `T.color=C` | a text | Sets the text colour |
| `T="file.png"` | an image | Replaces the bitmap and keeps the fit |
| `T=FILL` or `T.fill=FILL` | any other shape | Replaces all its fills with one colour, gradient or `none` |

Anything else (an unknown attribute, `.color` on a shape that isn't a text)
is an error. Overrides keep the copy linked to its component.

### 10.3 Override targets

A target is a path of shape names separated by `/`. Each part is looked up
below the shape found so far: first among its direct children, then depth
first through their descendants. The first match is taken. A target that
matches nothing is an error, and the message lists the names available.

Names of nested copies are the names given with `name=` in the component, so
`Cta/Label="Go"` reaches `Label` inside the copy named `Cta`.

## 11. Design tokens

Tokens follow Penpot's design tokens (the W3C draft layout): named values in
**sets**, which **themes** switch on and off.

### 11.1 Token sets

```
tokens SETNAME
  TYPE [GROUP] NAME=VALUE ...
  typography NAME KEY=VALUE ...
```

`tokens` starts a set, and MUST be at indentation 0 with nothing after the
name. Every following indented line, up to the next line at indentation 0,
defines tokens in that set. A set MUST define at least one token, and set
names MUST be unique.

On a token line, an optional bare word after the type is a **group**: it is
put in front of every name on the line, with a dot (`color brand red=#D02425`
defines `brand.red`). Values that contain spaces MUST be quoted.

**Token names** are dot-separated parts. Each part is non-empty, made of
ASCII letters, digits, `_`, `-` and `$`, and doesn't start with `$`. Within a
set, a name MUST NOT be defined twice. A name MUST NOT also be the group of
another name: `color.red` and `color.red.dark` cannot both exist.

### 11.2 Token types

| Type (aliases) | Value |
|---|---|
| `color` | `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA` |
| `border-radius` (`radius`), `dimension` (`dimensions`), `sizing`, `spacing`, `stroke-width` (`border-width`), `opacity`, `rotation`, `number`, `font-size`, `letter-spacing` | a number expression (section 11.3) |
| `font-family` | a family name, or a comma-separated list (the first is used for rendering) |
| `font-weight` | 1–1000 or a weight name (section 7.5) |
| `text-case` | `none`, `uppercase`, `lowercase`, `capitalize` |
| `text-decoration` | `none`, `underline`, `strike-through` |
| `typography` | composite; see below |

A `typography` line defines **one** token. Its first word is the name (no
group), followed by any of `font= size= weight= lh= ls= case= decoration=`,
whose values have the types `font-family`, `font-size`, `font-weight`,
`number`, `letter-spacing`, `text-case` and `text-decoration`.

### 11.3 References and maths

A value MAY be a reference `{name}` to another token. The referenced token
MUST resolve to a value of a compatible kind: a colour for a colour, a
number for any number type, a font weight or a number for a font weight,
and a family, case or decoration for those types.

Number values are expressions:

```
expr    = term { ("+" | "-") term }
term    = unary { ("*" | "/") unary }
unary   = ("-" | "+") unary | "(" expr ")" | number [ "px" | "%" ]
```

References inside an expression are replaced by their values. `px` is
ignored and `%` divides by 100. Any other unit is an error. So are division
by zero and a reference loop.

### 11.4 Themes and active sets

```
theme [GROUP/]NAME sets=SET,SET,... [active]
```

A theme names the sets it switches on. `sets=` is REQUIRED, and every set it
names MUST exist.

Which sets are **active**:

- With no themes, every set is active.
- Otherwise, the active themes are those marked `active`; if none is marked,
  the first theme. A tool MAY let the user pick themes instead (`kaku
  --theme NAME`). A picked theme replaces the active theme of its group.
- The active sets are those named by the active themes.

Tokens of the active sets are merged **in the order the sets are defined in
the file**: a token in a later set replaces one with the same name in an
earlier set.

Every theme MUST resolve without errors, not only the active ones.

### 11.5 Using tokens

`{name}` is accepted wherever one of these values goes:

| Where | Token types |
|---|---|
| fill colours, text colours, stroke colours, gradient stops, shadow colours, page `bg=` | `color` |
| `r=` (whole or per corner) | `border-radius`, `dimension` |
| stroke width | `stroke-width`, `dimension` |
| `opacity=` | `opacity` |
| `rotate=` | `rotation`, `number` |
| `size=` | `font-size` |
| `font=` | `font-family` |
| `weight=` | `font-weight` |
| `lh=` | `number` |
| `ls=` | `letter-spacing` |
| `typo=` | `typography` |
| `use` overrides that set a colour | `color` |

A token of any other type is an error. A bare name without braces is not a
token reference.

**Linking.** The shape gets the token's value, and the compiled file records
the shape as using the token, so it updates when the theme changes. Penpot
puts limits on this. In these cases the value is used but the link is not
kept, and the compiler says so:

- A colour with `@opacity` (`{color.red}@0.5`).
- A colour token in one of several fills, or a stroke token on a shape with
  several strokes.
- A typography token where the text overrides one of its parts. The parts
  the text does not override keep their own token links.

Spacing and sizing tokens are stored, but no `.kaku` option uses them.

## 12. Validity and diagnostics

A document is **valid** if it can be parsed and compiled without an error.
Errors are everything this specification calls an error or forbids with
MUST, including unknown colours, styles, components, override targets and
tokens, unreadable images and invalid option values. Line numbers refer to
the source line of the statement.

A conforming compiler MUST reject an invalid document and SHOULD report every
error it finds, not just the first.

**Diagnostics format** *(informative)*. `kaku` reports one line per finding:

```
FILE:LINE: LEVEL: LAYER/PATH: MESSAGE
```

`LEVEL` is `error`, `warning` or `hint`. The layer path is left out for
syntax errors, and so is the line for findings that are not about a line
(such as an unknown `--theme`). A summary line follows
(`0 errors, 1 warning, 0 hints`).

**Lint** *(informative)*. On a valid document, `kaku lint` adds warnings and
hints about likely design mistakes: clipped or covered shapes, text overflow,
low contrast, edges behind text, uneven spacing and near-misses in
alignment. These are not part of validity: a document with warnings is
still valid. The list of checks is in [kaku.md](kaku.md#what-lint-checks).

## 13. Compiling to Penpot (informative)

`kaku build` turns a document into a Penpot file (binfile v3: a zip of JSON
and media).

| `.kaku` | Penpot |
|---|---|
| file | the file, named by `file` or the source's name |
| `page` | a page, with `bg=` as its background |
| `board` | a frame (`clip=no`: content shown outside it) |
| `group`, `rect`, `ellipse` | group, rect, circle |
| `circle` | circle (an ellipse in its box) |
| `path`, `line`, `poly` | path (all segments made absolute and cubic) |
| `text` | text, with its grow type (auto-width, auto-height, fixed) |
| `image` | rect with an image fill |
| `component` | a main component on its page |
| `use` | a copy, with Penpot overrides on the touched attributes |
| `palette` | library colours |
| styles with font options | library typographies |
| `tokens`, `theme` | `tokens.json` (sets, `$themes`, `$metadata`) |

Ids are derived deterministically from the file name, page, parent, sibling
index and layer name. Rebuilding an unchanged document gives the same ids,
so the result can be compared across builds.

`kaku figma` writes the same drawing as JSON for the kaku import plugin for
Figma, which builds it with Figma's plugin API: components and their copies
become components and instances, tokens become variables (a mode per theme)
and typography tokens text styles. The mapping is in the plugin's README
(`figma/README.md` in the kaku repository).

## 14. Grammar summary

The grammar after lexing (section 3) and nesting (section 4), in EBNF.
`WORD`, `STRING`, `POINT`, `SIZE`, `NUMBER` and `OPTION` are the token forms
of section 3. Positional arguments of shapes are matched by form
(section 7.1), not by the order shown.

```
document    = { statement } ;
statement   = file | page | palette | style | tokens | theme | shape ;

file        = "file" name ;
page        = "page" name [ "bg=" colour ] ;
palette     = "palette" { NAME "=" hexcolour [ "@" opacity ] } ;
style       = "style" name { WORD | OPTION } ;
tokens      = "tokens" name NEWLINE { INDENT tokenline NEWLINE } ;
tokenline   = TYPE [ WORD ] { tokenname "=" value }
            | "typography" WORD { typopart "=" value } ;
typopart    = "font" | "size" | "weight" | "lh" | "ls" | "case" | "decoration" ;
theme       = "theme" name "sets=" setlist [ "active" ] ;

shape       = kind name { POINT | SIZE | NUMBER | STRING | WORD | OPTION }
              { NEWLINE INDENT shape } ;      (* children: containers only *)
kind        = "board" | "component" | "group" | "rect" | "ellipse" | "circle"
            | "poly" | "line" | "path" | "text" | "image" | "use" ;
name        = STRING | WORD ;                (* WORD: not a number, point or size *)

colour      = ( hexcolour | NAME | "{" tokenname "}" | "white" | "black" )
              [ "@" opacity ] ;
fill        = colour | gradient | "none" ;
gradient    = "linear(" colour "," colour { "," colour } [ "," angle ] ")"
            | "radial(" colour "," colour { "," colour } ")" ;
hexcolour   = "#" hex hex hex [ hex ] | "#" hex hex hex hex hex hex [ hex hex ] ;
opacity     = NUMBER [ "%" ] ;
angle       = NUMBER [ "deg" ] ;
```

## 15. Known limitations and open questions

These are candidates for a later version of the format:

- **No version marker.** A file can't say which version of the format it
  uses. A first line such as `kaku 0.1` would let tools reject or migrate old
  files.
- **CSS-like gradient angles.** Angles stretch with the box (section 5.3).
  An option for CSS geometry (the gradient line sized so the corners get the
  end colours) would make gradients from web designs easier to copy.
- **Stop positions.** Gradient stops are always evenly spaced.
- **Gradient strokes and text** are not supported.
- **Layout.** There are no flex or grid layouts, so spacing and sizing tokens
  have no effect.
- **Literal `**`** cannot be written in a text.
- **Statements that don't close shapes.** `palette`, `style`, `theme` and
  `file` at indentation 0 leave open shapes open (section 4.1). A later
  version SHOULD make every statement at indentation 0 close them.

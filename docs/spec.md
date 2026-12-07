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
13. [Exporting to Penpot and Figma (informative)](#13-exporting-to-penpot-and-figma-informative)
14. [Grammar summary](#14-grammar-summary)
15. [Known limitations and open questions](#15-known-limitations-and-open-questions)

## 1. Overview

A `.kaku` file describes a drawing as a tree of shapes, one shape per line,
with indentation for nesting. It also holds what the shapes refer to: a colour
palette, reusable styles, components and design tokens. It MAY import them
from other `.kaku` files instead (section 6.6), so that several drawings
share one design system.

```
palette pot=#E4572E metal=#3B3B45

board "Cooking pot" 400x400 #FFF3E2
  group Pot
    rect Body 90,172 220x152 pot r=0,0,44,44
    rect Handle 52,196 50x20 metal r=10 mirror=center
```

Every value a design file stores redundantly (ids, bounding boxes,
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

**Quoted names in options.** So that a name with spaces can be an override
target (section 10.3), an option's key may quote it: `"Meta text"="20 min"`,
`"Meta text".color=C`, `Cta/"Meta text"="Go"`. A key is one or more parts
separated by `/`, each a bare word or a string, then optionally `.` and an
attribute, then `=`; a string part must be followed directly by `/`, `.` or
`=`. A string followed by anything else stays a string. In a value, a
string may also start an item after `,` or `/`: `hide=Status,"Action bar"`
is the list `Status` and `Action bar`.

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
| `file`, `page`, `palette`, `style`, `tokens`, `theme`, `import` | document statements (section 6) | MUST be 0 |
| `component` | shape (component definition) | MUST be 0 |
| `board`, `group`, `rect`, `ellipse`, `circle`, `path`, `line`, `poly`, `text`, `image`, `use` | shapes (section 7) | any |
| `variant` | a variant of the component it is in (section 10.4) | MUST be greater than 0 |
| `note` | a note about the shape it is under, or about the page (section 7.8) | any |
| `on`, `when` | an interaction of the shape it is under (section 7.8) | MUST be greater than 0 |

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

`page`, `tokens` and `import` close every open shape. The other document
statements (`file`, `palette`, `style`, `theme`) do not change the stack.

A `variant` line is not a shape. It first closes the open shapes as in
step 1; the open shape left on top of the stack MUST then be a `component`,
and the line belongs to that component. Nothing may be indented under a
`variant` line.

`note`, `on` and `when` lines are not shapes either, and any shape may
have them, containers or not. Such a line closes the open shapes as in
step 1, and belongs to the open shape left on top of the stack. A `note`
with indentation 0 (no shape left open) belongs to the current page; an
indented line with no shape open, and an `on` or `when` line with
indentation 0, are errors.

Children are painted in order: later siblings paint on top of earlier ones.

### 4.2 Pages

Shapes belong to the current page. Shapes before the first `page` statement
go to an implicit page named `Page 1`. A document with no shapes at all, on
any page, is invalid (an imported file is exempt, section 6.6).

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

The document's name, which a Penpot export gives the file. Default: the `.kaku` file's name without its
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

### 6.6 `import`

```
import "PATH.kaku"
```

Makes the definitions of another `.kaku` file part of this one: its palette,
styles, components, token sets and themes. A design system kept in one file
can then be shared by every drawing that imports it.

- The path is a string or a bare word, and MUST end in `.kaku`. A relative
  path is relative to the directory of the file the `import` is written in.
  A drawing read from standard input has no directory of its own: `kaku`
  takes the directory of `--stdin-filename`, or the current one.
- An `import` MUST be at indentation 0 and SHOULD come first in the file.
  A file MAY import any number of files, one per line.
- An imported file MAY import other files, with paths relative to its own
  directory. A file imported more than once (directly, or through several
  files) is read once. A file that imports itself, directly or through
  others, is an error, and so is a file that can't be read.
- An imported file is a document like any other, but it need not have
  shapes. Of its shapes, only the component definitions are taken; its
  boards, pages and `file` name are not part of the importing drawing.
  Errors in it are errors of the importing drawing.

**One set of names.** The imported definitions and the drawing's own share
one name space for each kind: palette colours, styles, components, token
sets and themes. A name defined in two files is an error, reported where it
is defined last (the importing file, or the later import). Within one file,
the rules of each statement apply as before (a later palette colour or style
replaces an earlier one).

**Order.** Imported definitions come before the drawing's own, in the order
of the `import` lines, each file after the files it imports. This is the
order of the token sets, which decides the token that wins when two active
sets define it (section 11.4), and of the themes, so an imported theme can
be "the first theme" when none is marked `active`.

**Components.** The drawing MAY use an imported component anywhere a
component of its own can be used, and an imported component MAY use the
drawing's palette, styles and tokens like its own. The imported components
the drawing uses, directly or through other components, are drawn (their
mains, section 10.1) on a page added after the drawing's pages, one page per
imported file, named by that file's `file` statement or else its file name
without the extension, with the `bg=` of the page the first of them is
defined on. Components the drawing does not use are left out.

**Paths and lines.** An image path in an imported file is relative to that
file's directory. Findings in an imported file name that file and its line
(section 12).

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
| `board NAME WxH [X,Y] [fill]` | 0–1 | 0–1 | 0 | 0 | A frame (artboard) |
| `component NAME WxH [X,Y] [fill]` | 0–1 | 0–1 | 0 | 0 | A component's main (section 10) |
| `group NAME` | 0 | 0 | 0 | 0 | Groups its children |
| `rect NAME X,Y WxH [fill]` | 1 | 1 | 0 | 0 | Rectangle with its top-left at X,Y |
| `ellipse NAME X,Y WxH [fill]` | 1 | 1 | 0 | 0 | Ellipse inscribed in that box |
| `circle NAME CX,CY R [fill]` | 1 | 0 | 1 | 0 | Circle by centre and radius (an ellipse) |
| `poly NAME X,Y X,Y X,Y ... [fill]` | ≥3 | 0 | 0 | 0 | Closed polygon |
| `line NAME X1,Y1 X2,Y2` | 2 | 0 | 0 | 0 | Straight open path |
| `path NAME "d" [fill]` | 0 | 0 | 0 | 1 | SVG path data (section 7.4) |
| `text NAME X,Y [WxH] "content" [colour]` | 1 | 0–1 | 0 | 1 | Text (section 7.5) |
| `image NAME X,Y WxH "file"` | 1 | 0–1 | 0 | 1 | Bitmap (section 7.6) |
| `use COMPONENT X,Y [overrides]` | 1 | 0 | 0 | 0 | A component copy (section 10.2) |

Two exceptions to the counts:

- **Sizes from options.** `board`, `component`, `rect`, `ellipse` and
  `image` MAY leave out `WxH` and give both `w=` and `h=` instead. If both
  are present, `w=` and `h=` replace the matching part of `WxH`
  (section 7.7). A shape with neither `WxH` nor both options is an error.
- **Shapes in a layout.** In a board with `layout=` (section 7.7), `board`,
  `component`, `rect`, `ellipse`, `text`, `image` and `use` have **no**
  point, unless they are `absolute`.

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
- A board in a layout is placed by the layout (section 7.7).

`layout=` makes a board place its children (section 7.7).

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

**Spans.** `[TEXT]{.NAME}` in a paragraph is a span: TEXT with the style
NAME (section 9) applied on top of the text's own attributes.
`{.A .B}` applies A, then B (later wins). TEXT may not contain `[` or `]`;
a `[` that doesn't start a span is literal text. `**` toggles bold across
spans. A span takes these parts of its styles and ignores the rest (line
height, alignment, sizes, which belong to the whole text): bare-word and
`color=`/`fill=` colours, `font=`, `size=`, `weight=`, `ls=`, `typo=` (its
font, size, weight and letter spacing) and the flags `italic`, `underline`,
`strike`, `upper`, `lower`, `capitalize`. Naming a style that doesn't exist
is an error. Changing a span's font, size, weight, slant or letter spacing
unlinks it from a library typography.

**Missing characters.** A character the text's font has no glyph for is
drawn with the first of Source Sans Pro and the fallback fonts (chosen by
script: Noto Sans JP, SC, KR, Arabic, Symbols 2, Noto Color Emoji...)
that has it; the rest of the text keeps its font. A character none of them
has is drawn as the font's missing-glyph box.

**Box.** X,Y is the top-left of the text box. The box's size is one of:

| Given | Sizing | Box |
|---|---|---|
| nothing, or `w=hug` | auto width | fits the text; paragraphs don't wrap |
| `w=N` | auto height | N wide; text wraps, the height fits it |
| `w=fill` | auto height | as wide as its layout makes it (section 7.7); text wraps, the height fits it |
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
| `w=` | `N` (wrap width, auto height), `fill` or `hug` | — |

Flags: `italic`, `underline`, `strike`, `upper`, `lower`, `capitalize` (and
`hidden`). If several case flags are given, `upper` wins over `lower`, which
wins over `capitalize`. `underline` wins over `strike`.

The text's own options win over those of a `typo=` token.

### 7.6 Images

```
image NAME X,Y WxH "file" [options]
```

The path is relative to the directory of the `.kaku` file it is written in
(an imported file's own, section 6.6). The file MUST be
PNG, JPEG or WebP (by content, not by extension). The image is embedded in
the output.

`fit=cover` (default) keeps the image's aspect ratio and fills the box.
`fit=contain` keeps the aspect ratio and shows the whole image: the shape is
the largest box with the image's proportions that fits in the given one,
centred in it. In a layout the given box is the image's place, and the
difference is written to Penpot as layout margins.
`fit=stretch` stretches it to the box. `r=` rounds the corners.

### 7.7 Layouts

```
board NAME [WxH] [X,Y] layout=row|column|grid [options]
  SHAPE NAME ...            (no X,Y: the layout places it)
```

A `board` or `component` with `layout=` places its children, the way CSS
flexbox (`row`, `column`) and CSS grid (`grid`) do. Its children are **in
the layout**: they have no X,Y, and the compiler works out their positions
and the sizes of those that fill. A shape in a layout that has an X,Y is an
error, unless it is `absolute`. The layout follows the order of the lines:
the first child comes first in the row, column or grid. Later children
still paint on top of earlier ones.

Layouts nest. A board in a layout MAY have a layout of its own.

#### Board options

| Option | Layouts | Value | Default |
|---|---|---|---|
| `layout=` | | `row`, `column` or `grid` | none |
| `gap=` | all | `N` or `ROW,COLUMN`: numbers ≥ 0 or `{token}`s. `N` sets both. In a `row`, COLUMN is the space between shapes and ROW the space between wrapped lines; in a `column`, ROW is the space between shapes. | 0 |
| `padding=` | all | 1 to 4 values in CSS order: `ALL`, `V,H`, `T,H,B` or `T,R,B,L`. Numbers ≥ 0 or `{token}`s. | 0 |
| `align-items=` | all | `start`, `center`, `end`: where shapes sit across their line (`row`, `column`) or vertically in their cell (`grid`) | `start` |
| `justify-content=` | `row`, `column` | `start`, `center`, `end`, `space-between`, `space-around`, `space-evenly`: how the space left along a line is shared | `start` |
| `justify-items=` | `grid` | `start`, `center`, `end`: where shapes sit horizontally in their cell | `start` |
| `cols=` | `grid` | a count `N` (N columns of `1fr`) or a list of tracks | `1` |
| `rows=` | `grid` | the same, for rows | as many `auto` rows as the shapes need |
| `wrap` (flag) | `row` | a shape that doesn't fit in the line starts a new one | no wrapping |

Any of these options without `layout=`, or with a layout it isn't listed
for, is an error.

**Tracks.** A list of tracks is comma-separated, each one of:

| Track | Size |
|---|---|
| `N` or `Npx` | N pixels |
| `Nfr` | a share of the free space (N > 0) |
| `N%` | N percent of the board's content box |
| `auto` | its content |

A lone whole number is a count, not a size: `cols=3` is
`cols=1fr,1fr,1fr`. One fixed column is written `cols=240px`. Rows past
the end of `rows=` are `auto`.

#### Sizing: `w=` and `h=`

| Value | Meaning | Shapes |
|---|---|---|
| `N` or `{token}` | that size (a `sizing` or `dimension` token) | `board`, `component`, `rect`, `ellipse`, `image`, `use` |
| `fill` | the space the layout gives the shape (below) | shapes in a layout, not `absolute`: those above and `text` (`w=` only) |
| `hug` | as big as what its layout places, plus padding | `board` and `component` with `layout=`, a `use` of such a component, and `text` (`w=hug`, its default) |

`w=hug` on any other shape is an error, and so is `fill` on a shape that
isn't in a layout. Texts size as in section 7.5. A `text` MUST NOT have
`h=`.

**Least size.** The layout sizes boards from the least size of their
shapes. A shape's least size along an axis is its size; for a board that
hugs, the least size its content needs; for a shape that fills, **0**,
except the height of a board with a layout, which is what its content
needs (as for a board that hugs). A filling board is never made shorter
than that: such a board in a grid makes its row as tall as its content.

#### Rows and columns

Shapes follow each other along the **main axis** (x for `row`, y for
`column`). The other axis is the **cross axis**.

1. **Lines.** Without `wrap`, all shapes form one line. With `wrap`, shapes
   are added to the line in order. A shape starts a new line when its least
   width and the gap would take the line past the content box. A line
   always holds at least one shape.
2. **Main axis.** Shapes that fill share the space left in their line
   equally (the content box, less the other shapes and the gaps). In a
   board that hugs along the main axis, nothing is left, and they get
   **0**: the compiler warns about it.
3. **Cross axis.** One line is as big as the content box, or, in a board
   that hugs on the cross axis, as big as its biggest shape. With `wrap`,
   every line is as big as its biggest shape, and lines are ROW gap apart
   from the top. A shape that fills takes its line's size. Any other shape
   is placed in its line by its `align-self=`, or else by `align-items=`.
4. **Spacing.** S is the line's content length less its shapes' sizes. The
   line starts at the content box's start (`start`), the middle (`center`)
   or the end (`end`), with `gap` between shapes. `space-between` puts
   max(gap, S/(n−1)) between shapes. `space-around` puts s = max(gap, S/n)
   between them and s/2 before the first one. `space-evenly` puts
   s = max(gap, S/(n+1)) before the first and between shapes.
5. **Hugging.** A board that hugs along the main axis is the sum of its
   shapes' least sizes, the gaps and its padding. On the cross axis, it is
   its lines plus the gaps between them and its padding.

#### Grids

1. **Placement.** Shapes with both `row=` and `col=` are placed first. The
   other shapes follow in order, row by row. Each goes in the first free
   cells that fit its span, after the previous shape placed this way. A
   shape with only `col=` takes the first free cell of that column; one
   with only `row=` takes the first free cell in or below that row. Rows
   are added as needed. `col=` and `span=` MUST fit within the columns.
2. **Tracks.** Fixed and `%` tracks have their size. An `auto` track is as
   big as the biggest least size of the shapes that span only that track.
   `fr` tracks share the space left after the other tracks and the gaps, in
   proportion to their values. A track never gets less than its content (as
   for `auto`): such a track keeps its content's size, and the other `fr`
   tracks share what is left. Shapes that span several tracks with no `fr`
   among them widen the `auto` tracks they cross, equally, until they fit.
   In a board that hugs along an axis, every `fr` track on it is as big as
   the one that needs the most per `fr`, and `%` tracks are sized like
   `auto`.
3. **Cells.** A shape that fills takes the size of its cells, including the
   gaps between them. Any other shape keeps its size. It is placed in its
   cells by `justify-self=` and `align-self=`, or else by the board's
   `justify-items=` and `align-items=`.

#### Shapes in a layout

| Option or flag | Layouts | Meaning |
|---|---|---|
| `absolute` | all | The shape keeps its X,Y (relative to the board, section 5.1) and takes no space in the layout |
| `align-self=` | all | `start`, `center` or `end`: overrides `align-items=` for this shape |
| `justify-self=` | `grid` | the same, for `justify-items=` |
| `col=`, `row=` | `grid` | the first column or row of the shape's cell, from 1 |
| `span=` | `grid` | `C` or `CxR`: columns (and rows) the shape spans, default 1 |

These options are errors on shapes that aren't in a layout, and so is a
layout that doesn't take them. **Hidden shapes take no space** (also when
`use ... hide=` hides them). In a layout, `repeat=` takes only the count
(`repeat=4`), because the layout places the copies. `mirror=` and
`mirror-y=` are errors.

A copy (`use`) in a layout takes `w=`, `h=` and the options above (section
10.2). A copy's own layouts are laid out again after its overrides. A copy
of a card that hugs its height grows when an override makes its text wrap
to more lines, and shrinks when `hide=` hides a shape.

The compiled file records the layout too (section 13), so Penpot keeps
laying out the board when the design is edited there.

### 7.8 Notes and interactions

A drawing can say what its screens do, not only how they look: what a part
is for, what happens when it is clicked, which screen shows in which
state. These lines are for the people and agents who build the design.
They never change what is drawn, and they are part of the document, unlike
comments.

```
board "Pack" 390x844 start="Recipe packs"
  note "One pack, before adding it."
  use "Pack screen" 0,0
    on Add click go "Pack · added" "Adds its 23 recipes to the library"
    on "Action bar/More" click open "Pack · more options"
    on Back click back
    note "Recipe list" "In the order Tabooki set; no sorting."
  when "the household has this pack already" go "Pack · added"

component Button w=hug h=40 layout=row padding=0,16
  variant State=Default
  variant State=Hover {color.action.hover}
  text Label "Go"
  on hover set State=Hover
```

**Lines.** Each belongs to the shape it is indented under (section 4.1):

```
note [PATH] "text"
on   [PATH] TRIGGER [ACTION] ["what happens"]
when "condition" [ACTION] ["what happens"]
```

- `note` is free text about the shape. At indentation 0 it is about the
  page.
- `on` says what happens when the user does something to the shape. The
  **trigger** is `click` (a tap on a touch screen), `hover`, `press` (held
  down), `after=TIME` (the time after the screen shows: `2s`, `1.5s`,
  `500ms`) or `key=KEY` (a key pressed on the screen: `key=Escape`).
- `when` says what the app does in a state no user action leads to: no
  recipes yet, offline, loading. Its condition is free text, in quotes.
- The **action**, optional, is one of:

  | Action | Meaning |
  |---|---|
  | `go BOARD` | the board replaces the screen |
  | `open BOARD` | the board shows over the screen: a sheet, a dialog, a menu |
  | `close` | what `open` showed goes away |
  | `back` | the screen before this one |
  | `url "ADDRESS"` | opens a web address |
  | `set PROPERTY=VALUE ...` | the copy turns into that variant of its component (section 10.4) |
  | `none` | (`on` only, in a copy) the copy doesn't do what its component does on this trigger |

- The text in quotes at the end says what happens in words. An `on` or
  `when` line MUST have an action or a text, or both; `none` takes no text.

**Targets.** `go` and `open` MUST name a top-level board of the document
(a board at indentation 0, not a component), on any page: by its name, or
as `Page/Board` when boards on several pages have that name (an error
otherwise).

**Paths.** With a PATH, the line is about a shape below the one it is
under, named as override targets name shapes in a copy (section 10.3):
`Add`, `"Action bar"/More`. This is how a copy's parts get lines: a copy
has no indented shapes of its own. A path that names no shape is an error.

**Copies.** A copy has the lines of its component, on the same shapes. Its
own lines are added to them; an `on` line replaces one with the same
trigger on that shape, and `on ... none` removes it. So a screen drawn as
a copy of a screen component keeps the component's interactions, and a
copy shown behind a sheet keeps them too.

**`set`.** The shape MUST be a component with variants, a copy of one, or
a path naming a copy of one, and each `PROPERTY=VALUE` MUST be a property
and a value of its variants.

**Flows.** `start="NAME"` on a top-level board says a flow of that name
starts there (any other board, error). Two boards MUST NOT start flows with
the same name.

`kaku describe` lists a shape's lines under it, and `kaku handoff` gathers
them screen by screen: which lines lead to each screen, what its parts do,
and the components' own lines. Penpot and Figma exports leave them out.

## 8. Options

### 8.1 Which shapes take which options

| Shapes | Options |
|---|---|
| `rect`, `ellipse`, `circle`, `poly`, `line`, `path` | `fill stroke cap start end dash opacity blend blur shadow inner-shadow rotate mirror mirror-y repeat style`, plus `r` for `rect` |
| `image` | as `rect`, plus `fit` |
| `text` | as `path`, plus `size font weight lh ls typo align valign w color` |
| `group` | `opacity blend blur shadow inner-shadow rotate mirror mirror-y repeat style` |
| `board`, `component` | `fill stroke dash opacity blend blur shadow inner-shadow style r clip w h layout gap padding align-items justify-content justify-items cols rows` |
| `use` | `name hide repeat w h`, the properties of the component's variants, and overrides (section 10.2) |
| any shape in a layout | also `align-self justify-self col row span` (section 7.7) |

`rect`, `ellipse` and `image` also take `w` and `h` (section 7.1).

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
| `hidden` | all: the layer is hidden |
| `italic`, `underline`, `strike`, `upper`, `lower`, `capitalize` | `text` (section 7.5) |
| `absolute` | shapes in a layout, `use` included: placed with X,Y (section 7.7) |
| `wrap` | `board`, `component` with `layout=row` (section 7.7) |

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
- A component with `variant` lines is drawn as its set of variants
  instead (section 10.4).

### 10.2 Copies

```
use COMPONENT X,Y [hidden] [PROPERTY=VALUE...] [name="Layer"] [hide=A,B,...] [repeat=N,DX,DY] [w=W] [h=H] [OVERRIDE...]
```

The copy has the component's size, with its top-left at X,Y (relative to the
enclosing board). Its layer name is the last part of the component's name
unless `name=` is given. `hide=` hides the named shapes inside the copy, and
`repeat=` works as in section 8.3. `w=` and `h=` change the copy's size
(section 7.7). `hidden` hides the copy itself. For a component with
variants, `PROPERTY=VALUE` picks the variant (section 10.4). In a layout,
the copy has no X,Y and also takes `absolute` and the layout options of
section 7.7. No other positional arguments, flags or options are allowed.

`name`, `hide`, `repeat`, `w`, `h`, `align-self`, `justify-self`, `col`,
`row` and `span` are always options, and so are the properties of the
component's variants. A shape in the component with one of these names
can't be an override target.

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
matches nothing is an error, and the message lists the names available. A
name with spaces is quoted (section 3.1): `"Meta text"="20 min"`,
`hide="Action bar"`.

Names of nested copies are the names given with `name=` in the component, so
`Cta/Label="Go"` reaches `Label` inside the copy named `Cta`.

### 10.4 Variants

A component MAY have **variants**: versions of it that differ in a few
options or shapes, such as a product list shown as a grid or as a list, or
a button that is enabled or disabled. Each version is a `variant` line
inside the component, written among its shapes (the first lines,
RECOMMENDED):

```
component ProductList w=1200 h=hug none layout=grid cols=4 gap=24
  variant View=Grid
  variant View=List layout=column Card.Shape=Row
  use ProductCard name=Card w=fill
  ...
```

```
variant PROPERTY=VALUE... [fill] [flag...] [option=VALUE...] [TARGET=VALUE...] [hide=A,B,...] [show=A,B,...]
```

A variant is the component as written, with the changes its line makes.

- **Properties.** A `KEY=VALUE` whose key has no `.` or `/`, is not an option
  of a component (section 8.1) and is not the name of a shape in it is a
  **property**. The first variant line sets the property names, in its
  order; every variant MUST give a value for each of them, and no others.
  Values MUST NOT be empty or contain `,`, and no two variants may have the
  same values. A variant line MUST have at least one property.
- **The component's own options.** A fill (bare colour, gradient or `none`)
  replaces the component's fills; a further one adds a fill. Flags are
  added. A component option (`w=`, `h=`, `layout=`, `gap=`, `r=`,
  `stroke=`, ...) replaces the one written on the `component` line. When
  `layout=` changes, the options that don't apply to the new layout are
  dropped, on the component and on its shapes: `cols=`, `rows=` and
  `justify-items=` outside a grid, `justify-content=` in a grid, `wrap` in
  a column or grid, and a shape's `col=`, `row=`, `span=` and
  `justify-self=` outside a grid. A variant line MUST NOT have X,Y or a
  size: use `w=` and `h=`.
- **Shapes.** `TARGET=VALUE` and `TARGET.OPTION=VALUE` change the shapes in
  the component. They work like overrides (section 10.2): `T="text"` for a
  text, `T="file.png"` for an image, `T=FILL` for another shape; and
  `T.OPTION=VALUE` sets any option the shape takes (`Photo.w=96`,
  `Name.style=small`, `Card.Shape=Row` to pick a nested copy's variant,
  `Card.w=fill`). A target that reaches into a copy (`Card/Label="Sale"`)
  becomes an override of that copy. Unlike overrides, a variant changes
  **every** shape the target names: `Card.Shape=Row` changes each copy
  named `Card`. `hide=A,B` hides the named shapes in this variant.
  `show=A,B` shows shapes the component hides: a shape written with
  `hidden`, or one hidden with `hide=` on a copy in the component
  (`show=Btn/Icon`). A shape that isn't hidden there is an error, and so
  is one hidden inside the copied component itself. `hide=` and `show=`
  apply in the order written.

Variants can't add or remove shapes: write every shape in the component,
and hide the ones a variant doesn't have. A shape only one variant has is
best written `hidden` and shown there:

```
component Nav w=1440 h=72 layout=row justify-content=space-between
  variant Device=Desktop
  variant Device=Mobile w=390 hide=Links show=Menu
  ...
  board Menu w=24 h=24 none hidden
```

**Drawing.** The component's line draws its **set**: a board named like the
component, at X,Y or at the next free position, that holds the main of each
variant in a row, in the order of the variant lines (Penpot's look: 30
padding, 20 apart, sized to fit, a 2-wide lilac border). Each main is named
like the component.

**Copies.** A copy is a copy of one variant: the first, unless the `use`
line gives properties (`use ProductList View=List`). Properties left out
keep the first variant's values. Asking for a combination that no variant
has is an error, and the message lists the variants.

## 11. Design tokens

Tokens follow the W3C design tokens draft, as Penpot's do: named values in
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
| `gap=`, `padding=` | `spacing`, `dimension` |
| `w=`, `h=` as sizes | `sizing`, `dimension` |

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
(such as an unknown `--theme`). A finding in an imported file gives that
file and its line as `FILE:LINE`. A summary line follows
(`0 errors, 1 warning, 0 hints`).

**Lint** *(informative)*. On a valid document, `kaku lint` adds warnings and
hints about likely design mistakes: clipped or covered shapes, text overflow,
low contrast, edges behind text, alignment that does nothing, a headline's
last word alone on its line, uneven spacing and near-misses in alignment. These are not part of validity: a document with warnings is
still valid. The list of checks is in [kaku.md](kaku.md#what-lint-checks).

## 13. Exporting to Penpot and Figma (informative)

The format does not depend on any design tool, and a document is complete
without one. `kaku` exports it to two of them.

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
| `variant` | a component per variant, in a variant container (Penpot's component set); the properties become the variants' properties |
| `use` | a copy, with Penpot overrides on the touched attributes |
| `layout=` and its options | a flex or grid layout; `w=`/`h=` become the layout item sizing (`fix`, `fill`, `auto` for `hug`), grid placement becomes grid cells, `absolute` an absolutely positioned item |
| `palette` | library colours |
| styles with font options | library typographies |
| `tokens`, `theme` | `tokens.json` (sets, `$themes`, `$metadata`) |
| `import` | the imported definitions become the file's own: its library colours, typographies, tokens and components; the mains of the imported components used are on a page per imported file (section 6.6) |
| `note`, `on`, `when`, `start=` | left out |

The children of a board with a layout are listed from the top layer down,
which is the order Penpot lays them out in. The compiler stores the position
and size it worked out for every shape (section 7.7), so other tools see the
same drawing.

Ids are derived deterministically from the file name, page, parent, sibling
index and layer name. Rebuilding an unchanged document gives the same ids,
so the result can be compared across builds.

`kaku figma` writes the same drawing as JSON for the kaku import plugin for
Figma, which builds it with Figma's plugin API: components and their copies
become components and instances, tokens become variables (a mode per theme)
and typography tokens text styles. A component's variants become separate
components in a frame, not a Figma component set. The mapping is in the plugin's README
(`figma/README.md` in the kaku repository).

## 14. Grammar summary

The grammar after lexing (section 3) and nesting (section 4), in EBNF.
`WORD`, `STRING`, `POINT`, `SIZE`, `NUMBER` and `OPTION` are the token forms
of section 3. Positional arguments of shapes are matched by form
(section 7.1), not by the order shown.

```
document    = { statement } ;
statement   = file | page | palette | style | tokens | theme | import | shape
            | note ;                          (* a note at indentation 0: the page's *)
variant     = "variant" { WORD | OPTION } ;  (* only directly in a component *)

file        = "file" name ;
import      = "import" name ;                 (* a path ending in .kaku *)
page        = "page" name [ "bg=" colour ] ;
palette     = "palette" { NAME "=" hexcolour [ "@" opacity ] } ;
style       = "style" name { WORD | OPTION } ;
tokens      = "tokens" name NEWLINE { INDENT tokenline NEWLINE } ;
tokenline   = TYPE [ WORD ] { tokenname "=" value }
            | "typography" WORD { typopart "=" value } ;
typopart    = "font" | "size" | "weight" | "lh" | "ls" | "case" | "decoration" ;
theme       = "theme" name "sets=" setlist [ "active" ] ;

shape       = kind name { POINT | SIZE | NUMBER | STRING | WORD | OPTION }
              { NEWLINE INDENT ( shape | variant | note | on | when ) } ;
                                              (* shapes and variants: containers only *)
note        = "note" [ path ] STRING ;
on          = "on" [ path ] trigger [ action ] [ STRING ] ;
when        = "when" STRING [ action ] [ STRING ] ;
trigger     = "click" | "hover" | "press" | "after=" duration | "key=" WORD ;
action      = ( "go" | "open" ) name | "close" | "back" | "url" name
            | "set" OPTION { OPTION } | "none" ;   (* none: on lines only *)
path        = name { "/" name } ;            (* as one WORD or STRING *)
duration    = NUMBER ( "s" | "ms" ) ;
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
- **Layout.** Layouts (section 7.7) have no minimum or maximum sizes
  (except a filling board's content height), no margins, no z-index, no reversed or wrapping columns, no `stretch`
  alignment (use `fill`), no `align-content` (wrapped lines start at the
  top), no grid areas or column-first grids, and `fr` tracks that span
  several tracks don't widen. `kaku figma` writes layouts as fixed
  positions, not Figma auto layout.
- **Variants.** Property values are text (no true/false switches, no
  instance swaps); a variant can't add or move shapes, only change, hide
  and show them. `kaku figma` doesn't combine them into a Figma component set.
- **Literal `**`** cannot be written in a text.
- **Imports.** An import takes all of a file's definitions under their own
  names: there is no importing some of them, and no prefix to tell apart
  two files that use the same names. The exports copy what a drawing
  imports into its file; they don't link it to a shared Penpot or Figma
  library.
- **Statements that don't close shapes.** `palette`, `style`, `theme` and
  `file` at indentation 0 leave open shapes open (section 4.1). A later
  version SHOULD make every statement at indentation 0 close them.

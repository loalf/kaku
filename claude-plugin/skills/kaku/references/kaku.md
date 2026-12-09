# The .kaku drawing format

This is the guide: it teaches the format by example. The precise rules are
in the specification, [spec.md](spec.md).

`.kaku` is a compact text format for drawings. Write one line per shape;
the compiler works out everything a design file stores redundantly (ids,
selection boxes, corner points, transform matrices, group bounds, text box
sizes, image entries). `kaku` renders a drawing, checks it and describes it
as text, and exports it to Penpot and Figma when it has to be edited there.

```sh
kaku lint drawing.kaku           # find mistakes (fast, text only)
kaku describe drawing.kaku       # the drawing as text: boxes, gaps, contrast
kaku handoff drawing.kaku        # its notes and interactions, screen by screen
kaku check drawing.kaku -e d.png # lint; if no errors, an 800px preview
kaku drawing.kaku -e drawing.png # render it at full size
kaku build drawing.kaku -o drawing.penpot  # for Penpot
kaku figma drawing.kaku          # for Figma, through the kaku import plugin
kaku help variants               # one section of this guide (kaku help lists them)
```

## Example

```
# A flat cooking pot with steam.
palette cream=#FFF3E2 pot=#E4572E dark=#C2411D lid=#EE6B43 metal=#3B3B45 steam=#C9BFB3

board "Cooking pot" 400x400 cream
  ellipse Shadow 92,318 216x22 black@0.1
  group Pot
    rect Handle 52,196 50x20 metal r=10 mirror=center
    rect Body 90,172 220x152 pot r=0,0,44,44
    rect Band 90,258 220x14 dark@0.35
    rect Highlight 110,194 14x50 white@0.28 r=7
    rect Rim 76,158 248x24 dark r=12
  group Lid
    path Dome "M96,160 C96,98 304,98 304,160 Z" lid
    path Shine "M134,146 C140,132 152,124 168,121" stroke=white@0.45/6 cap=round
    rect Knob 184,100 32x18 metal r=9,9,4,4
  path Steam "M156,84 C142,72 170,60 156,48 C142,36 170,28 156,18" stroke=steam/6 cap=round repeat=3,44,0
```

## Lines

`keyword Name arguments... options...`

- **Name** is required: a bare word, or `"quoted"` if it has spaces. Lint
  findings use names, so keep them unique among siblings.
- **Indentation** (spaces) nests shapes under a `board` or `group`. Later
  lines paint on top of earlier ones.
- **Comments**: a line starting with `#`, or ` # ...` / `// ...` at the end.
  They are for whoever edits the file. What the design says to whoever
  builds it (what a part does, where a button leads) goes in `note` and
  `on` lines (see Notes and interactions).
- **Coordinates** are pixels relative to the enclosing board's top-left
  corner (groups don't change the origin). `X,Y` is a point, `WxH` a size.

| Shape | Arguments |
|---|---|
| `board NAME WxH [X,Y] [fill]` | An artboard. Default fill white. Boards without a position are placed left to right. `layout=` places its children (see Layouts). |
| `group NAME` | Groups the indented shapes under it. |
| `rect NAME X,Y WxH [fill]` | Rectangle. `r=` rounds corners. |
| `ellipse NAME X,Y WxH [fill]` | Ellipse in that box. |
| `circle NAME CX,CY R [fill]` | Circle by centre and radius. Lint compares box edges: to line it up with a neighbour's top, put CY at that top + R. |
| `poly NAME X,Y X,Y X,Y ... [fill]` | Closed polygon. |
| `line NAME X1,Y1 X2,Y2` | Straight line; default stroke black 1px. |
| `path NAME "d" [fill]` | SVG path data (M L H V C S Q T A Z, absolute or relative). No fill unless given. |
| `text NAME X,Y [WxH] "content" [colour]` | Text. `\n` breaks lines. Without a size the box fits the text; with `w=` it wraps and grows down; with `WxH` it is fixed. |
| `image NAME X,Y WxH "file.png"` | PNG, JPEG or WebP, relative to the .kaku file. Embedded in exports. |
| `component NAME WxH [X,Y] [fill]` | A reusable component (top level only; see below). |
| `use COMPONENT X,Y [overrides]` | A copy of a component. |
| `variant PROPERTY=VALUE [changes]` | A version of the component it is in (see Variants). |

Rectangles, ellipses, circles and polygons with neither fill nor stroke get
a default grey, `#B1B2B5` (Penpot's).

In text content, `**bold**` makes that part bold (`"💡 **Tipp:** text"`),
and `[part]{.style}` gives a part a style's colour, font, size, weight,
letter spacing and flags: one text, coloured like code, wrapping as one.

```
style kw #FF8F7E
style str #E8C27A
text Code 24,24 w=420 "[const]{.kw} price = [\"$12\"]{.str}" style=code
```

`{.a .b}` applies two styles; a `[` that isn't followed by `]{.style}`
stays as written (`items[0]`). Spans work in overrides too
(`Line="[$]{.muted} kaku check"`).

A character the text's font lacks (a ✓ in a monospaced font, Japanese in a
Latin one) is drawn in a fallback font that has it, the rest of the text in
its own; `describe` names the fallback (`✓ in Noto Sans Symbols 2`). A
character no font has is drawn as a box, and lint warns.

Small shapes to copy (change only the first `M x,y`, the top-left corner
of the shape's box; the rest is relative):

```
path Star "M40,100 m8,0 l2,5.2 5.6,0.3 -4.4,3.5 1.5,5.4 -4.7,-3.1 -4.7,3.1 1.5,-5.4 -4.4,-3.5 5.6,-0.3 z" #F5A623 repeat=5,20,0
path Heart "M50,56 m10,16 c-6,-4 -10,-7 -10,-11 c0,-3 2.3,-5 5,-5 c2,0 4,1.2 5,3 c1,-1.8 3,-3 5,-3 c2.7,0 5,2 5,5 c0,4 -4,7 -10,11 z" #E11D48
path Check "M40,55 m0,5 l4,4 l8,-9" stroke=#16A34A/2 cap=round
group Placeholder # an image placeholder icon, 48×36
  rect Frame 126,102 48x36 none stroke=#A8A29E/2 r=6
  circle Sun 140,114 4 #A8A29E
  path Hills "M126,102 m4,32 l12,-12 8,8 6,-6 14,10 z" #A8A29E
```

The star is 16×15, the heart 20×16 and the check 12×9, each with its box's
top-left corner at `M`, so `M` can use the same x as the text it lines up
with. The placeholder is 48×36 at 126,102: centre it in the image area by
moving all three of its shapes by the same amount. `repeat=5,20,0` makes five stars in a row (draw a fifth in a paler
colour for 4 of 5).

## Components

```
palette red=#D02425 line=#E2E2E2 ink=#222222
style button size=15 weight=700 white align=center valign=center
style title size=18 weight=700 ink

component Button/Primary 152x40 red r=20
  text Label 0,0 152x40 "Zum Casino" style=button

component Card 400x120 white r=12 stroke=line
  text Title 16,16 "Name" style=title
  use Button/Primary 232,64 name=Cta

board Home 600x380
  use Card 40,40 Title="SlotLords" Cta/Label="Zum Bonus"
  use Card 40,180 Title="VegaDream" hide=Cta
  use Button/Primary 40,320 Label="Alle Tests" repeat=3,170,0
```

- A `component` is defined at the top level, like a board, and becomes a
  Penpot main component on the page where it is written. `Path/Name`
  groups it in the assets panel. Components can contain copies of other
  components (nested copies).
- `use` places a copy. Override a shape inside it by name:
  `Child="text"` for a text, `Child="image.png"` for an image,
  `Child=colour` for a shape's fill, `Child.color=C` for a text's colour.
  Nothing else: not a stroke, nor a size or layout option of a shape
  inside, so build a part that copies recolour from fills, and make other
  differences variants.
  `A/B` reaches B inside A (e.g. a nested copy renamed with `name=`).
  `hide=A,B` hides shapes, `name="Layer"` renames the copy, `repeat=` works.
  Quote a name with spaces: `"Meta text"="20 min"`, `hide=A,"Action bar"`.
- Copies have the component's size; texts with auto width/height re-measure.
  Overrides are recorded as Penpot overrides, so the copy stays linked.
- Palette colours become the file's library colours and text styles with
  font options (`size= font= weight= lh= ls=`) become typographies; shapes
  and texts that use them stay linked to them.

## Layouts

A board or component with `layout=` places its children itself, like CSS
flexbox and grid. Leave X,Y out of them: the layout works out the positions,
and the sizes of the shapes that fill.

```
palette ink=#1B1F24 muted=#6B7280 line=#E5E7EB photo=#F3EDE4 accent=#E4572E
style name size=16 weight=600 ink
style price size=14 muted

component ProductCard w=240 h=hug white r=12 stroke=line layout=column gap=8 padding=16
  rect Photo w=fill h=180 photo r=8
  text Name "Runner 2" style=name w=fill
  text Price "€89" style=price
  rect Badge 12,12 56x24 accent r=12 absolute

board Shop w=1200 h=hug layout=column gap=32 padding=32
  board Header w=fill h=hug none layout=row justify-content=space-between align-items=center
    text Title "New arrivals" size=28 weight=bold lh=1.4 ink
    text Count "8 products" style=price
  board Products w=fill h=hug none layout=grid cols=4 gap=24
    use ProductCard w=fill repeat=3
    use ProductCard w=fill Name="Trail X with a longer name" hide=Badge
    use ProductCard w=fill span=2 Name="Feature"
```

- `layout=row` or `column` lines the shapes up; `layout=grid cols=4` puts
  them in a grid (`cols=1fr,2fr,240,auto,25%` for uneven columns). The
  order of the lines is the order in the layout.
- On the board: `gap=N` (or `ROW,COLUMN`) and `padding=` (1 to 4 values in
  CSS order) take numbers or spacing tokens. `align-items=start|center|end`
  places shapes across the line (in a grid, up and down in the cell).
  `justify-content=start|center|end|space-between|space-around|space-evenly`
  shares out the space along a row or column. `justify-items=` places
  shapes left and right in their grid cell. `wrap` lets a row break into
  lines.
- Sizes: `w=` and `h=` take a number, `fill` (the space the layout gives:
  what's left in the row, the width of the column, the grid cell) or `hug`
  (a board as big as its content plus padding). A board can leave out WxH
  and give `w= h=` instead. A text with `w=fill` wraps to the space it
  gets.
- On a shape: `align-self=` overrides `align-items=`. In a grid, `col=` and
  `row=` (from 1) pick the cell, `span=2` or `span=2x2` spans cells, and
  `justify-self=` overrides `justify-items=`.
- `absolute` keeps a shape's X,Y and takes it out of the layout (a badge on
  a card). Hidden shapes, also those hidden with `use ... hide=`, take no
  space.
- Copies are laid out again with their overrides: a longer name makes that
  card taller. `use` in a layout takes `w=fill` and the options above, and
  `repeat=N` without offsets.
- A shape that fills counts as nothing when its board hugs: `w=fill` in a
  `w=hug` row gets no width (lint warns). Give one of them a size.
- A board with a layout that has `h=fill` is never shorter than its
  content. Cards in a grid with `h=fill` all take the height of the tallest
  in their row; in a column they share what is left, down to that height.
- Layouts have no other min/max sizes, no margins or grid areas, and no
  `stretch`: use `fill`.
- The .penpot file keeps the layout, so Penpot goes on laying the board out
  when you edit it. `kaku figma` turns layouts into fixed positions.

## Variants

One component, several versions: a product list as a grid or as a list, a
button enabled or disabled. Each `variant` line inside the component is a
version, and says what changes; the shapes are written once.

```
component ProductList w=1200 h=hug none layout=grid cols=4 gap=24
  variant View=Grid
  variant View=List layout=column gap=16 Card.Shape=Row
  use ProductCard name=Card w=fill
  use ProductCard name=Card w=fill Name="Trail X" Price="€119"
  use ProductCard name=Card w=fill Name="Court Classic" Price="€95"

component ProductCard w=282 h=hug white r=16 layout=column gap=8 padding=16
  variant Shape=Tall
  variant Shape=Row w=640 layout=row align-items=center gap=24 Photo.w=96 Photo.h=96
  rect Photo w=fill h=220 photo r=12
  text Name "Runner 2" style=name w=fill
  text Price "€89" style=price

board Shop w=1440 h=hug layout=column padding=48,120
  use ProductList w=fill View=List
```

- `View=Grid` is a **property** and its value: any `KEY=VALUE` that isn't an
  option or a shape's name. Every variant gives every property (`Size=L
  State=Disabled`), and no two have the same values.
- The rest of the line changes the variant: a colour, flags and component
  options (`w=`, `layout=`, `gap=`, ...) replace the component's; options
  the new layout doesn't use (`cols=` in a column) are dropped.
  `Shape=VALUE`, `Shape.option=VALUE`, `hide=A,B` and `show=A,B` change
  shapes like `use` overrides do, but every shape with that name:
  `Card.Shape=Row` turns all the `Card` copies into rows, so give the
  copies in a list one name (`name=Card`).
- `use ProductList View=List` picks a variant; without properties a copy
  is the first variant. `use ... hidden` hides a copy.
- The component line draws the set: the variants side by side in a board
  with a lilac border, as in Penpot. In the .penpot file it is a Penpot
  component set, so copies can switch variant there. `kaku figma` makes
  separate components in a frame.
- A variant can't add shapes: write them all and `hide=` the extra ones.
  A shape only some variants have is written `hidden` and shown with
  `show=`: `variant Device=Mobile show=Menu` (`show=Btn/Icon` undoes a
  copy's `hide=Icon`).

## Design tokens

```
tokens Base                 # a token set; its tokens are indented
  color color red=#D02425 ink=#222222          # TYPE [GROUP] name=value ...
  radius radius sm=4 md=12
  font-size font.size base=16 h2="{font.size.base} * 2.25"
  font-family font.family heading=Montserrat body=Figtree
  typography typography.h2 font={font.family.heading} size={font.size.h2} weight=bold lh=1.2
tokens Light
  color color bg=#FFFFFF text={color.ink}
tokens Dark
  color color bg=#0B1921 text=#F4F6F9
theme Light sets=Base,Light # the first theme is active
theme Dark sets=Base,Dark   # unless one says 'active'

style h2 typo={typography.h2} {color.text}
board Home 1440x900 {color.bg}
  rect Card 40,40 400x200 {color.red} r={radius.md} stroke={color.ink}/1
  text Title 64,64 "Hello" style=h2
```

- A line in a `tokens` block is `TYPE [GROUP] name=value ...`; the group is
  put in front of each name (`color color red=` makes `color.red`).
  `typography NAME font= size= weight= lh= ls= case= decoration=` defines
  one composite token per line.
- Types: `color` (#hex, #RRGGBBAA for alpha), `border-radius` (or
  `radius`), `dimension`, `sizing`, `spacing`, `stroke-width`, `opacity`,
  `rotation`, `number`, `font-size`, `letter-spacing`, `font-family`,
  `font-weight`, `text-case`, `text-decoration`, `typography`.
- Values can refer to other tokens, `{font.size.base}`, and numbers can use
  maths: `+ - * /`, parentheses, `px` and `%` (quote values with spaces).
- `{name}` uses a token wherever a value goes (always in braces: a bare
  `color.red` is not a token): a fill or text colour, stroke
  colour and width (`stroke={color.ink}/{border.thin}`), `r=` (each corner
  too), `opacity=`, `rotate=`, and the text options `size= font= weight=
  lh= ls=`. `typo={typography.h2}` applies a typography token (the text's
  own options win over its parts). Overrides in `use` take tokens too.
- The shape gets the token's value and stays linked to the token in Penpot
  (switching theme or editing the token updates it). Penpot links a colour
  token only to a single fill or stroke, and applies its own opacity, so
  `{color.red}@0.5` or a second fill gets the colour without the link
  (lint explains it): define a token for the tint instead.
- Sets are active through themes: the first theme (or those marked
  `active`, one per `Group/` of themes) decides which sets apply; later
  sets override earlier ones. Without themes every set is active.
  `--theme Dark` builds, renders or lints with another theme (it is then
  the active one in the .penpot). Give the full `Group/Name` or just the
  name: `--theme Dark` finds `Mode/Dark`, and replaces the active theme of
  its group. Every theme is checked, not just the
  active one; a value that fails in some themes only says which
  (`(themes Brand/Ocean, Brand/Forest)`), once.
- `kaku token F.kaku` lists the tokens: each one's type, its value in the
  theme shown (`{color.gray.50} → #F6F7F8` when it refers to another),
  and the lines (set, file and line) that define it; `--format json` adds
  its value in every theme and `usedOn`, the layers on each page that
  take a value from it (`{}`: unused; `null` while the drawing has
  errors). `--set
  [SET:]NAME[/PART]=VALUE` changes one value where it is written, in the
  drawing or the file it imports it from, after checking it in every
  theme (`--write` writes it; without it, the change is printed as
  `FILE:LINE: before → after`, or as JSON with `--format json`). Give
  the set when several define the token (`Dark:color.bg=#000000`), the
  part of a typography token (`type.h/size=48`; a missing part is added).
  `--token` with the same values tries one for a single run.
- `kaku fonts F.kaku` lists the font families the drawing could use, by
  where kaku finds them: its `fonts` folders, Google Fonts, the system
  (without the families it hides, such as macOS's `.SF` ones).
  `--sample FAMILY` writes a file of its regular face; `--copy FAMILY`
  puts a Google family's files in the drawing's `fonts` folder.
- Put a colour in a theme set (Light, Dark) only if it should change with
  the theme: backgrounds, surfaces, text. Colours that must look the same
  in every theme (brand colours, product colours and swatches, a white
  label on a photo) belong in the shared set. Such a colour must still
  stand out against the backgrounds of both themes: a dark product on a
  dark panel disappears (lint warns: "nearly invisible"). If it can't,
  give it a light and a dark value in the theme sets instead.
- Spacing tokens go in a layout's `gap=` and `padding=`, sizing tokens in
  `w=` and `h=` (see Layouts).

## Colours

- `#RGB`, `#RRGGBB`, `#RRGGBBAA`, a palette name, a `{token}`, `white`,
  `black`, or `none`.
- Add opacity with `@`: `black@0.1`, `pot@50%`.
- `palette name=#hex ...` defines names (any number of `palette` lines).
- Gradients: `linear(c1,c2,...[,angle])` with a CSS angle (default 180 = top
  to bottom, 90 = left to right), `radial(c1,c2,...)`. Stops are evenly
  spaced, and texts and strokes take no gradients. Unlike CSS, the angle is applied to the shape's box as if it were square,
  then stretched with it: on a wide box `45` runs flatter than 45°, and the
  corners take the end colours only near 0/90/180/270 (see
  [spec.md, gradient geometry](spec.md#53-gradients)).
- A bare colour after the arguments is the fill; `fill=` does the same.
  Repeat `fill=` to layer fills (later ones on top).

## Options

| Option | Meaning |
|---|---|
| `stroke=COLOUR[/WIDTH[/inner\|outer\|center]]` | Repeatable. Default width 1; alignment inner for closed shapes, center for open paths. |
| `cap=` / `start=` / `end=` | Line ends: `round square butt arrow triangle circle diamond box`. |
| `dash=` | `solid dashed dotted mixed`. |
| `r=N` or `r=TL,TR,BR,BL` | Corner radii (rect, image, board). |
| `opacity=0..1` | Layer opacity. |
| `blend=` | `multiply screen overlay darken lighten ...` |
| `shadow=X,Y,BLUR[,SPREAD][,COLOUR]` | Drop shadow, repeatable. Default colour `#000@0.2`. |
| `inner-shadow=...` | Same, inside. |
| `blur=N` | Layer blur. |
| `rotate=DEG` | Clockwise, about the shape's (or group's) centre. |
| `repeat=N,DX,DY` | N shapes in total (the original plus N−1 copies), each offset by DX,DY from the previous one. Copies are named `Name 2`, `Name 3`... |
| `mirror=X` / `mirror-y=Y` | Adds a mirrored copy across x=X (or y=Y); `center` uses the board's centre. Copy is named `Name (mirrored)`. |
| `hidden` | Flag: hide the layer. |
| `style=NAME[,NAME]` | Apply saved options. |
| `clip=no` | Board only: let content show outside the board. A board clips by default, and `w=hug`/`h=hug` fits its children's boxes, not the shadows or outer strokes around them: give the board `clip=no` or padding to show those. |
| `layout=row\|column\|grid` | Board only: place the children (see Layouts). |
| `fit=cover\|contain\|stretch` | Image only (default cover). `contain` shows the whole picture, as large as fits, in the middle of the box: the image shape takes the picture's proportions, and in a layout keeps the whole box's place. |

Text options: `size=` (default 14), `font=` (Google Fonts family, or one in
a `fonts` folder next to the drawing; default Source Sans Pro), `weight=` (100–900 or `bold`, `semibold`...), `lh=` line
height (default 1.2), `ls=` letter spacing, `typo=` a typography token, `align=left|center|right|justify`,
`valign=top|center|bottom` (fixed boxes), `w=` wrap width (or `fill`, `hug`), `color=` and the
flags `italic underline strike upper lower capitalize`.

## Styles, pages, file

```
style label size=12 weight=600 #A8381A align=center valign=center
text Vegan 40,302 76x26 "Vegan" style=label # own options win over the style
page "Icons" bg=#E8E9EA                     # starts a new page; bg={token} follows the theme
file "Recipe card"                          # file name (default: the .kaku name)
```

A style can hold any shape or text option: a colour (also a `{token}`),
`typo=`, flags such as `strike` or `upper`, strokes, shadows. A shape's own
options win over its styles, and later styles over earlier ones.

## Imports

Keep a design system (tokens, themes, palette, styles, components) in one
file, and import it into every drawing that uses it:

```
# design-system.kaku: tokens, themes, styles, and components such as Button
# sign-in.kaku:
import "design-system.kaku"   # relative to this file; one file per line

board "Sign in" 1200x800 {color.bg.canvas} layout=column align-items=center
  text Title "Welcome back" style=title
  use Button Label="Sign in"
```

- The drawing gets everything the file defines: palette, styles,
  components, token sets and themes (so `--theme` lists the imported
  ones). Its boards are not taken; it need not have any.
- Names are shared: defining in the drawing a colour, style, component,
  token set or theme that an imported file already defines is an error
  (rename one). Imported token sets come before the drawing's own.
- An imported file can import others, with paths relative to itself; each
  file is read once, and a loop is an error. Its image paths are relative
  to itself too.
- The imported components the drawing uses are drawn on a page of their
  own, named after the imported file, after the drawing's pages: Penpot
  and Figma need their mains in the file. Renders show the first page, so
  they don't change.
- Findings in an imported file name it: `design-system.kaku:164: warning:
  ...`. Fix them there, and every drawing that imports it gets the fix.

## Notes and interactions

A drawing can say what its screens do, not only how they look. `note`,
`on` and `when` lines go under the shape they are about, and never change
what is drawn:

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

- `note [PATH] "text"`: what a part is for, what it shows, a rule it
  follows. A `note` at the top level (not indented) is about the page.
- `on [PATH] TRIGGER [ACTION] ["what happens"]`: what the user does, and
  what follows. Triggers: `click` (also a tap), `hover`, `press`,
  `after=2s` (after the screen shows), `key=Escape`.
- `when "condition" [ACTION] ["what happens"]`: what the app does in a
  state no click leads to (no recipes yet, offline, loading): connect a
  screen to the boards that draw its other states.
- Actions: `go BOARD` (the board replaces the screen), `open BOARD` (it
  shows over the screen: a sheet, a dialog), `close`, `back`,
  `url "https://..."`, `set State=Hover` (the copy turns into that variant)
  and, in a copy, `none` (drop what its component does on that trigger).
  An `on` or `when` line needs an action, a description in quotes, or both.
- `go` and `open` lead to a top-level board, by name (`"Page/Board"` when
  two pages have one with that name). Lint reports a board that doesn't
  exist.
- `start="Flow name"` on a top-level board: a flow starts there.
- **Paths**: a copy has no shapes of its own to indent lines under, so
  name the part as overrides do (`on Add click ...`, `note "Action
  bar/More" "..."`). A path works under any shape.
- **Copies** have their component's lines; their own lines add to them,
  an `on` replaces the component's with the same trigger, and `on Part
  click none` removes it. Write what a part always does once, in the
  component (a button's hover), and where a copy leads, on the copy.

Write the lines for the developer or agent who will build the screens:
what isn't in the picture. Where each button leads, what a part shows and
where its data comes from, empty, loading and error states, what is
remembered, what needs confirming. Leave out what the drawing already says
(colours, sizes, the text on a button). Keep `#` comments for notes to
whoever edits the file (why a shape is drawn the way it is, a lint finding
kept on purpose).

`kaku describe` shows each layer's lines under it. `kaku handoff` gathers
them screen by screen, for whoever builds the design: what each screen is
for, which lines lead to it, what its parts do and where they lead, the
flows, the screens nothing leads to, and the lines of the components it
uses (`-n Board` or `-n Page` for one part, `--format json` for a
program). A line many screens share, such as a header's link to the cart,
is listed once, with the screens it is on. Penpot and Figma exports leave
them out.

The preview (VS Code, `kaku serve`, kaku-viewer) shows them too, with
three buttons in its toolbar:

- *Notes* pins each layer that has lines. Point at a pin for its first
  line; click it for a card with all of them.
- *Flows* names each screen above it and draws an arc for each way from a
  screen to a board: straight across the gap to the screen next to it,
  onward in a lane above the row, back in one below it, and to another
  row along the gaps between rows and the left margin. All the ways from
  one screen to one board are one arc (`key Enter · click`). A link a
  component gives three screens or more, like a header's, is a tag on its
  board's name instead ("from 9 screens"). Point at a screen to bring its
  arcs forward, or at a tag for its links. A flow's chip over its first
  screen ("Sign in") plays that flow when clicked.
- *Play* (▷, or *Play from here* on a screen's menu) shows one screen at
  a time and follows the lines, onto other pages too. With several flows
  on the page, ▷ asks which one to play. A click on a layer with an
  `on click` line goes where it says, a board opened with `open` lies over
  the screen (at its bottom when it is as wide, like a sheet, centred
  otherwise), `hover`, `key=` and `after=` lines run too, and each `when`
  line is a button in Play's bar. `url` and `set` lines only say what
  they would do. A click on nothing flashes what can be clicked; Escape
  stops.

In VS Code, hovering `go BOARD` shows that screen, a screen's name what
leads to it and from it, and a `use` line's component the lines its
copies have. `docs/examples/habits/habits.kaku` (small) and
`docs/examples/oddclay/oddclay.kaku` (a shop on two pages) are drawings
with their lines, to play in the preview.

## What lint checks

`kaku lint` prints one line per finding,
`file:line: level: layer/path: message`, and exits 1 on errors (or on
warnings with `--strict`). Hints can be hidden with `--no-hints`. Shapes
that come from one line (a component's copies, `repeat=` copies) are
reported once, on that line.

- notes and interactions: a `go` or `open` to a board that doesn't exist
  (or that two pages have), a path that names no shape, `set` with a
  property or value the component's variants don't have, a flow started
  twice
- syntax and option errors (with the expected arguments, e.g. `w=312` for
  a text's wrap width), unknown colours (with the palette's names), options
  a copy can't change (`Bar.w=`, `padding=` on a copy: with what it can, and
  the variant to make instead)
- design tokens: unknown names, a token of the wrong type for the option
  (a colour as a radius), loops, maths that doesn't work out, a theme
  whose sets leave a reference undefined; hints when a token colour can't
  stay linked, or a literal colour equals a token's value in every theme
- a shape sticking out of the shape it sits on (e.g. a band past a rounded
  corner, or rows run edge to edge in a rounded card: inset them by its
  padding)
- shapes clipped by their board, or completely outside it; a shadow or
  outer stroke the board cuts off (e.g. a button's drop shadow in a row
  that hugs it)
- shapes completely hidden behind an opaque rectangle
- a shape with `w=fill` or `h=fill` that its layout gives no space
- text overflowing a fixed box, or a word wider than its box
- `align=center` or `right` written on a text without a box, where it does
  nothing (the text is as wide as its one line): give it `w=` or `WxH`
- text contrast below WCAG (4.5:1, or 3:1 for large text), against the
  shape behind it, else its board's fill, else the page canvas (`bg=`):
  a component or unfilled board shows on the canvas, in every theme
- a shape drawn across text, or a shape's edge running behind the letters
  (e.g. a wave line through a title, a horizon splitting a word)
- text running into other text (e.g. a title that wraps onto the line
  below), reported on the text that starts higher up
- shapes with no fill and no stroke, and filled shapes nearly the colour
  of what they sit on (under 1.15:1, e.g. a dark product on a dark panel in
  one theme)
- a text with no font (it falls back to Source Sans Pro) in a drawing where
  other texts set one
- a character no font has (drawn as a box): use another character or draw
  it as a shape
- two texts side by side on one line with almost no space between them
  (less than 0.3 × the larger font size)
- hints: a word alone on the last line of a headline that wraps (24px and
  up, where it stands out; body text is left alone): shorten the text,
  widen its box or break it earlier with `\n`; uneven spacing in a card or
  panel (one gap between rows much bigger than the others; space below the
  last row that doesn't match the top or side margin); edges or centres
  0.5–1px off alignment (not across the thickness of a 1–2px rule);
  duplicate names among siblings (not in a component with variants, whose
  lines change every shape with a name)

For example, after lengthening the title of a recipe card so it
wraps onto the line below:

```
$ kaku lint recipe-card.kaku
recipe-card.kaku:10: warning: Card/Title: its letters run into the text of 'Meta' (line 11)
0 errors, 1 warning, 0 hints
```

Looking at an image is the costlier check; run lint first and look at an
image only when the text checks are clean. `kaku check drawing.kaku`
does both in one step: it prints the lint findings and, only if there are no
errors (`--strict`: no warnings either), writes a preview that fits in 800px
(`--preview=PX` for another size, `--full-size` for none) and prints
`wrote drawing.png (WxH px)`. Exit status 1 means nothing was rendered.
`--preview` works on plain renders too.

Two ways to look at less:

- `--diff` compares the new image with the previous one (the output file, or
  `--diff=old.png`) and prints each changed area as `--crop` values with the
  layers there and their lines, e.g.
  `133,228,14x22  Lighthouse/Tower/Door (line 35)`, or `diff: no change`. It
  writes the changed areas, before | after, to `<output>.diff.png`: look at
  that instead of the whole image. Both images must be of the same view and
  scale.
- `--crop X,Y,WxH` renders one area (canvas coordinates, as in the drawing),
  and `--around Board/Group/Layer` the area around a layer (`--pad N`,
  default 24). Add `-s 3` or so to zoom in on details.

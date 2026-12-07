# kaku cheatsheet

The syntax every design job needs; "Look it up" says where the rest is.

## Shapes

`keyword Name arguments... options...`; indentation nests under a
`board`, `group` or `component`; later lines paint on top. `X,Y` is from
the board's top-left. Names: bare words or `"quoted"`.

```
board Card 400x240 white                  # no X,Y: boards go left to right
  rect Panel 16,16 368x208 #F1F5F9 r=12   # r=TL,TR,BR,BL
  ellipse Glow 40,40 80x40 #2563EB@0.2
  circle Dot 300,60 8 #2563EB             # centre, radius
  poly Tri 200,100 240,180 160,180 #F59E0B
  line Rule 32,200 368,200 stroke=#CBD5E1/1
  path Tick "M40,120 m0,5 l4,4 l8,-9" stroke=#16A34A/2 cap=round
  group Badge
    rect Back 280,150 80x28 #DCFCE7 r=14
    text Label 280,150 80x28 "New" #166534 font=Inter size=12 align=center valign=center
```

`image Photo 0,0 1080x1080 "photo.jpg"` (PNG, JPEG, WebP; `fit=cover`
or `stretch`). Colours: `#hex`, `palette ink=#111827` names, `{token}`,
`white`, `none`, `C@0.5`; fills also `linear(c1,c2,90)` (CSS angle) and
`radial(c1,c2)`. Options: `stroke=C/2[/inner|outer]`, `dash=dashed`,
`cap=round`, `end=arrow`, `opacity=`, `shadow=0,4,12,0,#000@0.15`,
`blur=`, `blend=multiply`, `rotate=15`, `repeat=3,40,0` (3 in all),
`mirror=center`, `hidden`, `style=a,b`, `clip=no`.

## Text

```
style body font=Inter size=16 lh=1.5 #374151
style label font=Inter size=14 weight=600 #111827
board Notes 360x200 white
  text Title 24,24 "Sale **today**" font=Fraunces size=28 weight=bold lh=1.3
  text Copy 24,72 w=312 "Wraps at 312, grows down." style=body
  text Amount 248,140 88x40 "-$54.20" style=label align=right valign=center
```

- No size: fits the text; `w=N` wraps; `w=fill` wraps in a layout; `WxH`
  is fixed. `\n` breaks a line. Also `ls=`, `color=`, `typo={token}`,
  `italic underline upper`...
- Give every text a font (`font=`, or a style or `typo=` with one), and
  every typography token `font= size= weight= lh=`.
- Only Google Fonts download. Others (SF Pro, a brand's): their files in
  a `fonts` folder next to the drawing, or the closest Google font, and
  say so.
- A shape's own options win over its styles, later styles over earlier.

## Tokens and themes

```
tokens Core
  color color blue=#2563EB gray50=#F8FAFC gray900=#0F172A
  spacing space sm=8 md=16 lg="{space.md} * 2"
  typography type.body font=Inter size=16 weight=400 lh=1.5
tokens Light
  color color bg={color.gray50} fg={color.gray900}
tokens Dark
  color color bg={color.gray900} fg={color.gray50}
theme Mode/Light sets=Core,Light
theme Mode/Dark sets=Core,Dark
style body typo={type.body} {color.fg}
board Home 400x200 {color.bg}
  text Hello 24,24 "Hello" style=body
```

- `TYPE [GROUP] name=value`; types also `border-radius`, `sizing`,
  `font-family`...
- The first theme is active, later sets win; theme sets hold only what
  changes. `--theme Dark` renders another.

## Several files

```
import "design-system.kaku"   # its tokens, themes, palette, styles, components
board Home 400x200 {color.bg}
  use Button 24,24 Label="Send"
```

One design system file, imported by every drawing of a project: paths are
relative to the importing file; a name defined in two files is an error;
the components used land on a page named after the file. `kaku help
imports`.

## Components and variants

```
component Button w=hug h=40 #2563EB r=20 layout=row align-items=center padding=0,16
  variant Kind=Primary
  variant Kind=Ghost none stroke=#2563EB/1.5 Label.color=#2563EB
  text Label "Save" font=Inter size=14 weight=600 white
board Bar 400x80 #F8FAFC
  use Button 24,20 Label="Send"
  use Button 120,20 Kind=Ghost Label="Cancel" name=Cancel
```

- A copy overrides texts (`Label="Go"`), images (`Photo="b.png"`), fills
  (`Back=C`), `Label.color=C`, nested parts (`Cta/Label=`, a copy named
  `name=Cta`) and `hide=A,B`; the rest is a variant.
- A variant line gives every property, then component options (fill,
  `w=`, `layout=`...), `Shape=` and `Shape.option=` (every shape of that
  name), `hide=`, `show=` (for `hidden` shapes). No new shapes. A copy
  without properties is the first variant.

## Notes and interactions

```
board "Sign in" 390x844 start="Sign in"      # a flow starts here
  note "Email only; the code arrives by email."
  use Button 24,780 Label="Continue"
    on click go Verify "Sends the code"      # go | open | close | back | url | set
  when "signed in already" go Home
component Button w=hug h=40 layout=row padding=0,16
  variant State=Default
  variant State=Hover #1D4ED8
  text Label "Go"
  on hover set State=Hover                   # every copy has it
```

- Under the shape they are about, or with a path to a part of a copy:
  `on "Bar/Save" click go Saved`, `note Title "From the account"`.
- Triggers `click hover press after=2s key=Escape`; a copy's `on X click
  none` drops its component's. `kaku handoff F.kaku` lists them screen by
  screen. `kaku help notes`.

## Layouts

```
board Page w=1200 h=hug white layout=column gap=24 padding=48,120
  board Head w=fill h=hug none layout=row justify-content=space-between
    text Title "Plans" style=label
    text Count "3 plans" style=label
  board Grid w=fill h=hug none layout=grid cols=3 gap=24
    use Button w=fill repeat=2
    use Button w=fill Kind=Ghost
```

- Children have no X,Y (`absolute` keeps it). Also `align-items=`,
  `wrap`, `cols=1fr,240,auto`; on a child `align-self=`, `col=`, `span=2`.
- `w=`/`h=`: a number, `fill` or `hug`.

## Commands

`page Components` starts a page.

```sh
kaku lint F.kaku                      # findings, no image
kaku describe F.kaku -n Board/Part    # the part as text, measured
kaku check F.kaku -e F.png --strict   # lint, then a preview
kaku F.kaku -n Board -s 2 -e B.png    # render (-n: a name or id)
kaku stats F.kaku                     # tokens, components, pages
kaku handoff F.kaku                   # notes and interactions, per screen
kaku build F.kaku -o F.penpot         # or: kaku figma F.kaku
```

## Look it up

Print one section, never a whole file: `kaku help TOPIC` prints the
guide's section, `--spec` the specification's exact rules, and `kaku help`
lists the topics with their sizes. `kaku help COMMAND` (`lint`,
`describe`, `render`) gives a command's options.

| For | Run |
|---|---|
| A model illustration; star, heart, check | `kaku help example`, `kaku help lines` |
| Copies, overrides, variants; reaching a part | `kaku help components`, `overrides`, `variants`, `names` |
| Layouts | `kaku help layout`, `kaku help grid` |
| Tokens and themes | `kaku help tokens`, `kaku help themes` |
| Sharing them between files | `kaku help imports` |
| Gradients; text; images | `kaku help gradients`, `text`, `images` |
| Notes, interactions, flows | `kaku help notes` |
| Options per shape | `kaku help options` |
| Lint findings; `--diff`, `--crop` | `kaku help checks` |
| Export; limits | `kaku help export`, `kaku help limitations` |
| Another job's topic | that playbook's section (`tokens.md` "Themes") |

With a kaku older than `kaku help`: `grep -n '^#' references/spec.md`
gives the headings' lines; Read from one (`offset`) to the next (`limit`).

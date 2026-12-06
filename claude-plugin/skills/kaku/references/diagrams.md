# Quick diagrams

For a drawing that explains something: a flowchart, an architecture
sketch, a state or sequence diagram, a small chart, a rough wireframe.
This page is all you need; don't read `kaku.md` for one.

## The format in brief

One line per shape, `keyword Name arguments options`; indentation nests
shapes under a board or group. Coordinates are pixels from the board's
top-left. Names are bare words or `"quoted"`, unique among siblings.

| Line | Draws |
|---|---|
| `board Name 560x352 white` | The canvas |
| `rect Name X,Y WxH fill stroke=C/1.5 r=8` | A box (`r=24` on a 48 high box: a pill) |
| `text Name X,Y WxH "Label" align=center valign=center` | A label centred in that box; without `WxH` the box fits the text |
| `line Name X1,Y1 X2,Y2 stroke=C/1.5 end=arrow` | An arrow, its tip on X2,Y2; `dash=dashed` or `dotted`, `start=arrow` for two heads |
| `path Name "M136,56 H164 V96 H192" stroke=C/1.5 end=arrow` | An elbow (`H`, `V`) or curved (`C`) connector |
| `poly Name 112,112 192,152 112,192 32,152 fill` | A diamond, for a decision |
| `circle Name CX,CY R fill` | A dot, a start or end state |
| `group Name` | Groups the indented lines under it |
| `palette ink=#1F2937 ...` | Colour names; also `white`, `black`, `none`, `C@0.5` |
| `style name options...` | Saved options, applied with `style=name` |

Text takes `size=` (default 14), `weight=600`, `font=Inter` (any Google
font, downloaded on first use; give every text one), a colour, and `\n`
for a line break.

Layouts place shapes for you: a board with `layout=row`, `column` or
`grid cols=3`, and `gap=`, `padding=`, `align-items=`, `justify-content=`
(`start center end space-between`), holds shapes with no X,Y; sizes can be
`w=fill` or `h=hug`. Use them where nothing is joined by arrows (a stack of
layers, a chart). Shapes joined by arrows get coordinates: the arrows need
them.

## Two diagrams

Start from this header:

```
palette ink=#1F2937 muted=#64748B edge=#475569 box=#F8FAFC rim=#CBD5E1 accent=#2563EB tint=#DBEAFE ext=#FEF3C7 extline=#D97706
style node box stroke=rim/1.5 r=8
style key tint stroke=accent/1.5 r=24
style ext ext stroke=extline/1.5 r=8
style label size=14 weight=600 font=Inter ink align=center valign=center
style note size=12 font=Inter muted
style title size=18 weight=700 font=Inter ink
style role size=12 font=Inter muted align=center
style arrow stroke=edge/1.5 end=arrow
style async stroke=edge/1.5 end=arrow dash=dashed
```

A flow with a decision and a loop back:

```
# Main column x 32..192 (centre 112), boxes 160x48, 40 between rows; side column x 296..424.
board "Pull request" 456x400 white
  rect Opened 32,24 160x48 style=key
  text "Opened label" 32,24 160x48 "PR opened" style=label
  line "To checks" 112,72 112,112 style=arrow
  poly Checks 112,112 192,152 112,192 32,152 box stroke=rim/1.5
  text "Checks label" 32,112 160x80 "Checks pass?" style=label
  line Yes 112,192 112,232 style=arrow
  text "Yes label" 120,200 "yes" style=note
  rect Review 32,232 160x48 style=node
  text "Review label" 32,232 160x48 "Code review" style=label
  line Approved 112,280 112,320 style=arrow
  text "Approved label" 120,288 "approved" style=note
  rect Merged 32,320 160x48 style=key
  text "Merged label" 32,320 160x48 "Merged" style=label
  line No 192,152 296,152 style=arrow
  text "No label" 236,132 "no" style=note
  rect Fix 296,128 128x48 style=node
  text "Fix label" 296,128 128x48 "Push a fix" style=label
  path Rerun "M360,128 V48 H192" style=arrow
  text "Rerun label" 220,28 "re-run checks" style=note
  path Changes "M192,256 H360 V176" style=arrow
  text "Changes label" 220,260 "changes requested" style=note
```

An architecture with a legend:

```
# Columns x 24..136, 192..328, 384..536 (56 apart). Clients at y 32 and 112,
# the API centred between them at 72, the queue row at 192, legend at 280.
board Uploads 560x352 white
  rect Browser 24,32 112x48 style=node
  text "Browser label" 24,32 112x48 "Browser" style=label
  rect Mobile 24,112 112x48 style=node
  text "Mobile label" 24,112 112x48 "Mobile app" style=label
  rect Api 192,72 136x48 style=node
  text "Api label" 192,72 136x48 "Upload API" style=label
  rect Store 384,72 152x48 style=node
  text "Store label" 384,72 152x48 "Object store" style=label
  rect Queue 192,192 136x48 white stroke=edge/1.5 r=24
  text "Queue label" 192,192 136x48 "resize-jobs" style=label
  rect Resizer 384,192 152x48 style=node
  text "Resizer label" 384,192 152x48 "Resizer" style=label
  rect Scanner 384,272 152x48 style=ext
  text "Scanner label" 384,272 152x48 "VirusTotal" style=label
  path "Browser to API" "M136,56 H164 V96 H192" style=arrow   # two arrows join
  path "Mobile to API" "M136,136 H164 V96 H192" style=arrow
  line "API to store" 328,96 384,96 style=arrow
  line "API to queue" 260,120 260,192 style=async
  text "Enqueue label" 268,148 "enqueue" style=note
  line "Queue to resizer" 328,216 384,216 style=async
  line "Resizer to store" 460,192 460,120 style=arrow
  text "Thumbs label" 468,148 "thumbnails" style=note
  line "Resizer to scanner" 460,240 460,272 style=arrow
  group Legend
    line "Sync sample" 24,288 64,288 style=arrow
    text "Sync key" 72,280 "request" style=note
    line "Async sample" 24,312 64,312 style=async
    text "Async key" 72,304 "async, via a queue" style=note
    rect "Ours sample" 200,280 24x16 style=node r=4
    text "Ours key" 232,280 "our service" style=note
    rect "Ext sample" 200,304 24x16 style=ext r=4
    text "Ext key" 232,304 "third party" style=note
```

Layers with layouts (a style can hold the layout options):

```
style tier box stroke=rim/1.5 r=8 layout=row justify-content=center align-items=center
board Layers w=480 h=hug white layout=column gap=12 padding=24
  board Apps w=fill h=48 style=tier
    text Label "Web and mobile apps" style=label
  board Services w=fill h=hug none layout=grid cols=3 gap=12
    board Auth w=fill h=48 style=tier
      text Label "Auth" style=label
```

A title, a node with its role under its name, and a data store as a
cylinder (a path and its rim):

```
# Title y 24, subtitle y 50; nodes y 96..152 (name 14 + role 12).
board Orders 456x176 white
  text Title 24,24 "Order checkout" style=title
  text Subtitle 24,50 "How an order reaches the database" style=note
  rect Api 24,96 160x56 style=node
  text "Api label" 24,104 160x20 "Orders API" style=label
  text "Api role" 24,126 160x16 "Go service" style=role
  line "API to DB" 184,124 272,124 style=arrow
  path Db "M272,96 V152 A80,12 0 0 0 432,152 V96 A80,12 0 0 0 272,96 Z" box stroke=rim/1.5
  path "Db rim" "M272,96 A80,12 0 0 0 432,96" stroke=rim/1.5
  text "Db label" 272,110 160x20 "orders" style=label
  text "Db role" 272,132 160x16 "Postgres" style=role
```

A bar chart: a `layout=row align-items=end` board of `layout=column`
boards, each a value text, a `rect Bar w=56 h=VALUE` and an axis label.

## Laying it out

- Plan a grid in a comment first: column x ranges, row y values, the box
  size. Boxes of a kind share a size (48 high suits one line); gaps are
  equal, 40 to 56 to leave room for an arrow and its label.
- Give every diagram a title (what it shows) and, when it helps, a
  one-line subtitle (the question it answers). Give nodes a role line under
  the name when the kind isn't obvious (`Go service`, `Postgres`, `cron,
  hourly`): the name stays whole, as the brief or the system calls it
  (`Orders service`, not `Orders` over `service`), and each kind its shape: a cylinder for a database, a pill for
  a queue, a diamond for a decision, a dashed box for an external system or
  a boundary. A diagram without them reads as a sketch.
- Read in one direction, left to right or top to bottom: the main path
  straight, branches and loops off to one side.
- Arrows start and end on box edges, at the middle of an edge (x + w/2,
  y + h/2). Route them at right angles around boxes, never across a box or
  a label; arrows into one box can join on a last shared segment. A way
  back between two boxes in a row can curve below them:
  `path Back "M300,88 C300,140 84,140 84,88"`.
- Labels 12 px and muted, 8 px right of a vertical arrow, or with y about
  20 above a horizontal one (a text's y is its top).
- A box fits its label at about 8 px per character (14 px text) plus 32.
- Few colours: neutral boxes, one accent for what matters (start and end,
  the main path), a second fill only to mark a kind (external, a queue).
  A legend says what each line style and fill means.
- Board: the content plus 24 to 32 px all round, about 600 px wide at most.

## Check it

- With the `kaku_draw` tool: call it with the source, or `file=` for a
  saved drawing. Lint problems come back as text, and you get the picture.
- Otherwise: `kaku --version` (if it is missing, ask before installing:
  `brew install loalf/tap/kaku`), then `kaku check F.kaku --strict -e F.png`
  and look at `F.png`. It renders only when lint is clean.
- Fix every warning. A hint like "the space below the last row is 80px but
  the top margin is 32px" means the board is too big.
- When something is off, `kaku describe F.kaku` gives each shape's box,
  where its text really is (`text at X,Y WxH`) and the gaps to its
  neighbours: read numbers rather than guess.
- A drawing that only illustrates an answer needs no file; save one the
  person wants to keep as a `.kaku` file where they asked.

## Going further

For anything not here (components, design tokens and themes, gradients,
images, export to Penpot or Figma), or a diagram that must be a polished,
on-brand piece, take the design path in `SKILL.md`: `workflow.md` and
`cheatsheet.md`, which says where to look up the rest.

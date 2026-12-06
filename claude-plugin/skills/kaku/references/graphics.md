# Playbook: icons, illustration and graphics

For icon sets, spot illustrations, social posts, banners, posters,
thumbnails, diagrams-as-pictures and other one-off graphics. The "Example"
section of `kaku.md` (a cooking pot, 20 lines) is a model illustration.

## Icons

- Draw on a fixed grid: 24x24 with a 2 px live-area padding (content in
  20x20) is the common UI size; 16 for dense UI, 32/48 for illustrative
  icons.
- One stroke width for the whole set (1.5 or 2 at 24 px), the same caps and
  joins (`cap=round`), the same corner radius. Consistency matters more than
  detail.
- Put each icon on its own board (`board Search 24x24 0,0 none`) or
  component, named for what it does, on an icons page in a grid with explicit
  positions. Then export them one by one: `kaku icons.kaku -n Search -b none
  -e search.svg`.
- Keyline shapes so icons look the same size: a circle about 20 px, a square
  about 18 px, a wide rectangle about 20x16 within 24.
- Paths: absolute `M` for the start and relative commands after it make an
  icon easy to move (change only the first `M x,y`), like the star and heart
  in the "Lines" section of `kaku.md`.
- Check at 1x: `kaku icons.kaku -n Search -s 1 -e s.png`, then at `-s 4`
  for the details.

## Illustration

- Pick a small palette (4-6 colours, `palette` line) and a style: flat
  shapes, a single line weight, or flat with one shade per colour for depth.
- Build back to front: background, large masses, then details. Later lines
  paint on top.
- Group by object (`group Pot`, `group Lid`) so lint findings and later edits
  name the part.
- Use `mirror=center` for symmetric parts, `repeat=` for rows, `rotate=` for
  tilt, `opacity=` or `@0.3` colours for highlights and shadows,
  `blend=multiply` for shading.

## Social and marketing graphics

| Format | Size |
|---|---|
| Instagram post | 1080x1080 (or 1080x1350 portrait) |
| Story, Reel, TikTok | 1080x1920 (keep text inside the middle 1080x1420) |
| LinkedIn / X post image | 1200x627 / 1600x900 |
| Open Graph link preview | 1200x630 |
| YouTube thumbnail | 1280x720 |
| Email header | 600 wide (export `-s 2`) |
| Presentation slide | 1920x1080 |

- One message per graphic: a headline of a few words at a size readable as a
  thumbnail (60-120 px on a 1080 frame), a supporting line, the logo, and
  one call to action.
- Margins of 6-8% of the short side; keep text off the edges that platforms
  crop or cover with UI.
- Build the frame as a `layout=column` board with those margins as
  `padding=` and `justify-content=space-between`: the headline group at the
  top, the logo and call to action at the bottom, no empty band between
  them, and the same rhythm on every post of a series.
- Make a series by turning the layout into a component and changing it with
  overrides (`use Post 0,0 Headline="..." Photo="photo2.jpg"`), or by
  repeating boards on one page.
- Photos: `image Photo 0,0 1080x1080 "photo.jpg"` (cover by default); put a
  dark gradient over it (`rect Scrim ... linear(black@0,black@0.6)`) so text
  on it passes contrast. Lint checks text against the scrim, not the photo,
  so look at the render too.

## Diagrams as pictures

For a polished, static diagram (an architecture overview, a process for a
slide), start from `diagrams.md`: its worked examples and layout rules
(boxes on a grid with equal gaps, orthogonal connectors with `end=arrow`,
one accent colour for the main path), then refine the type, colour and
spacing as for any other graphic.

# Playbook: screens for the web and for apps

For websites, landing pages, dashboards, and iOS, iPadOS and Android app
screens. For a new drawing, read the closest example: `landing-page.kaku`,
`responsive-landing.kaku` or `ios-app-screen.kaku`. Build the tokens and
components first; for light and dark themes, read the "Themes" section of
`tokens.md`, and all of it for a token system of its own. When the project
has a design system `.kaku` file already, import it (`import
"design-system.kaku"`, `examples/sign-in.kaku`) and draw only the screen;
for several screens, put their shared tokens and components in such a
file first (`tokens.md`, "One system, many files").

## Frames

| Target | Frame | Notes |
|---|---|---|
| Desktop web | 1440 wide | content 1200-1280 wide, centred |
| Laptop | 1280 wide | |
| Tablet web | 768 or 834 wide | |
| Mobile web | 390 or 375 wide | |
| iPhone 15/16 | 390x844 pt | status bar 54, home indicator area 34 |
| iPhone 16 Pro Max | 440x956 pt | |
| iPad (11") | 834x1194 pt | |
| Android phone | 412x917 dp (or 360x800) | status bar 24-48, gesture bar 24-48 |

Draw in points or dp at 1x and export with `-s 2` or `-s 3` for retina
images. Long web pages: make each section its own board stacked on one page
(`board Hero 1440x640 0,80`), so sections can be exported and reviewed one
at a time.

## Grids

- **Desktop**: 12 columns, 24 px gutters, 120 px margins at 1440 (columns of
  78; column n starts at `120 + (n-1)*102`). Write that formula in a
  comment and place everything on it. A section's content can be a board
  with `layout=grid cols=12 gap=24` and `span=` per block, which keeps it on
  the grid by construction.
- **Lists and card grids** are layouts, never copies placed by hand.
  Content shown both as a grid and as a list is one component with `variant View=Grid` and `variant View=List` lines
  (`examples/product-list.kaku`).
- **Tablet**: 8 columns, 24 px gutters, 32-48 px margins.
- **Mobile**: 4 columns, 16 px gutters, 16-20 px margins.
- Vertical rhythm on a 4 or 8 px scale. Section padding on the web: 64-128
  px; on phones: 24-32 px between groups, 16 px margins.
- Responsive work: draw the key breakpoints (390, 768, 1440) as separate
  boards and keep the content and order the same; reflow columns, don't
  shrink everything. Make each section a component with a variant per
  breakpoint (`variant Device=Desktop`, `variant Device=Mobile w=390
  layout=column Grid.cols=1 Title.style=h2m`), and build each board from
  the same copies (`use Hero w=fill Device=Mobile`): the content is
  written once, and only what reflows is in the variant lines
  (`examples/responsive-landing.kaku`).

## Web pages

- A landing page: navigation, hero (one message, one primary action),
  social proof, features or benefits, a deeper section, pricing or a final
  call to action, footer.
- Hero headline 48-72 px on desktop, 32-40 on mobile; body text 16-20 px;
  measure 45-75 characters (`w=` of about 520-640 for 18 px text).
- One primary button per view; secondary actions as outline or text
  buttons.
- Product shots: draw a simplified UI (blocks for text, the brand colour for
  the main action) rather than leaving a grey box, or use an `image` the user
  supplies.
- Home screens of an app: one summary at the top (balance, today, progress),
  then one or two sections the user acts on (a category breakdown, recent
  items with "See all"), each a card with a heading above it.
- Dashboards: a sidebar or top navigation, a row of 3-4 key metrics, then
  charts and tables. Use real-looking numbers and labels, align numbers to
  the right in tables, and keep chart colours to the palette.

## iOS

- Status bar 54 pt high (time on the left, signal and battery on the
  right). Leave the Dynamic Island out: it is hardware.
- Navigation: a large title (34 pt bold) at about y = 96-114, 16 pt side
  margins. Standard nav bar 44 pt.
- Tab bar: 49 pt plus the 34 pt home indicator area (83 total), 2-5 tabs,
  icons about 24-28 pt over 10 pt labels, the selected tab in the accent
  colour. Home indicator 134x5 pt, 8 pt above the bottom.
- Lists: rows at least 44 pt, insets 16 pt, amounts and values
  right-aligned; grouped lists on a `#F2F2F7`-style background with white
  rounded sections in Light.
- Type: SF Pro isn't on Google Fonts: Inter is the stand-in, unless the
  user has the SF files. Body 17, subhead 15, footnote
  13, caption 12, tab label 10.
- Dark: `#000000` background, `#1C1C1E` grouped surfaces, `#2C2C2E` fills.

## Android (Material 3)

Start from `examples/ios-app-screen.kaku` and swap the chrome:

- Frame 412x917 dp. Status bar 24 dp (time left, signal and battery right);
  gesture bar 32 dp at the bottom with a 108x4 handle.
- Top app bar 64 dp: title 22 sp, or a small brand mark plus name, with
  actions or an avatar (40 dp) on the right.
- Navigation bar 80 dp, 3-5 items. Each item: 12 dp top, a 64x32 active
  indicator pill (full radius, secondary-container colour) around a 24 dp
  icon, 4 dp gap, a 12 sp medium label, 16 dp below. Inactive items show the
  icon without the pill.
- 16 dp margins, 48 dp minimum touch targets, an 8 dp grid (4 dp for small
  steps). Cards 12-16 dp radius (filled, or outlined with a 1 dp line);
  list rows 56 dp (one line), 72 dp (two lines), with a 40 dp leading tile.
- Type: Roboto (on Google Fonts). Roles: display 36-57, headline 24-32,
  title 16-22, body 14-16, label 11-14 sp.
- Colour roles to define as tokens: primary, on-primary, primary-container,
  secondary-container, surface, surface-container (low, high), on-surface,
  on-surface-variant, outline. Surfaces rise by tone (a slightly tinted,
  lighter or darker container), not by shadow. FABs 56 dp, 16 dp radius.

## Accessibility

- Touch targets 44 pt (iOS) and 48 dp (Android); 24 px minimum on the web
  with space around.
- Don't carry meaning by colour alone: pair status colours with an icon or
  a label.
- Body text at least 16 px on the web and 17 pt on iOS.

## States and flows

A screen is rarely one image. When it matters, draw the empty, loading,
error and filled states, and the key steps of a flow, as boards side by side
with the same frame size, named so they sort (`01 Sign in`, `02 Verify`,
`03 Done`). The states of a single part (an input with an error, a button
that is disabled) are variants of its component, not separate drawings
(`examples/design-system.kaku`).

Then connect them, so whoever builds the screens knows how they fit
(`kaku help notes`):

```
board "01 Sign in" 390x844 start="Sign in"
  note "Email only; the code arrives by email."
  use "Sign in screen" 0,0
    on Continue click go "02 Verify" "Sends the code; disabled until the email is valid"
    on Help click url "https://example.com/help"
  when "the user is signed in already" go "Home"
board "02 Verify" 390x844
  use "Verify screen" 0,0
    on Back click back
    note Code "Six digits; typing the last one submits"
```

- An `on` or `when` line for every way out of a screen: each button and
  link, the back gesture where it matters, timeouts (`after=3s`), keys on
  the desktop (`key=Escape close`). `go` replaces the screen, `open` shows
  a sheet or dialog over it (draw that as its own board), `close` and
  `back` return.
- A `when` line joins a screen to the boards of its other states (empty,
  error, loading, signed out), which no click leads to.
- A `note` for what the picture can't say: where the data comes from, what
  is remembered, limits and validation, what happens on failure. Not what
  it already shows (colours, sizes, the text on a button).
- What a component always does goes in the component, once
  (`on hover set State=Hover`, `note "Shows at most two lines"`); where a
  copy leads goes on the copy, with a path to the part
  (`on "Action bar/Save" click ...`).
- `kaku lint` catches a `go` to a board that doesn't exist; `kaku handoff`
  lists, among the flows, the screens nothing leads to: link them or say
  why they are on their own.
- To try the flow, the user opens the drawing in the preview (VS Code, or
  `kaku serve F.kaku` with any editor): *Flows* draws the arcs between the
  screens, and *Play*, or a flow's chip over its first screen, shows one
  screen at a time and follows the lines as they click. Tell them so when
  the screens are done; it is theirs to click through, not yours.

## From mockup to code

kaku produces the design; when the user also wants it built, use the
mockup as the spec. Start with `kaku handoff F.kaku` (`-n Board` for one
screen): what each screen is for, where its parts lead, its states and
flows, and the components' own behaviour; build every `on` and `when`
line it lists, and read a screen's `describe` for its geometry. The boards
with `layout=` map to flexbox and CSS grid
(`gap`, `padding`, `justify-content` and `align-items` mean the same), the
grid and spacing comments become layout code, the
tokens become CSS variables or theme files (`references/tokens.md`), the
components map to code components with the same names. Measure from the
`.kaku` coordinates, not from the image.

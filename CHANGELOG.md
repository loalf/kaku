# Changelog

What changed in each release of kaku: the command line, kaku-viewer, the
VS Code extension and the Claude Code plugin, which share a version number
(and, up to 0.4.1, the Figma plugin).

## Unreleased

## 0.5.1 — 2026-12-19

- Drawings with shadows and blurs render faster again, up to three times
  for a page of many shadows, and large shadows in exports at 2x or more
  several times faster. Shadows and blurs are drawn by a new filter
  library (resvg 0.51, with filtra), so their pixels can differ very
  slightly from before.
- Fixed: a crop (`--crop`, `--around`) that cut off the top or left of a
  photo could leave part of the photo blank, since 0.1.15.

## 0.5.0 — 2026-12-15

- Penpot and Figma support is removed. The `kaku build` (a `.penpot` file)
  and `kaku figma` commands are gone, and so is the Figma plugin. kaku no
  longer reads `.penpot` files: rendering, `lint`, `describe` and the other
  commands take `.kaku` drawings only. The preview (VS Code, `kaku serve`
  and kaku-viewer) no longer exports a drawing for Penpot or Figma, and
  kaku-viewer no longer opens `.penpot` files. Earlier releases still have
  all of it.

## 0.4.1 — 2026-12-15

- Drawings render about a third faster on a Mac with Apple silicon, and
  pages with many small shadows more than twice as fast, with the same
  pixels: exports, `kaku check`, the PNG preview and kaku-viewer. The
  rasteriser (tiny-skia) now blends and loads pixels with the processor's
  vector instructions, and the small blurs go through memory in order.

## 0.4.0 — 2026-12-09

- The preview (VS Code, `kaku serve` and kaku-viewer) gets the drawing as
  SVG, with its text as outlines, and draws it itself: a change, a theme
  or a token tried shows several times sooner on large drawings, and the
  drawing is sharp at any zoom without kaku drawing it again. The PNG kaku
  draws, exactly as exports look, is still there: `kaku serve --png`, the
  `kaku.preview.svg` setting off, or `KAKU_PNG_PREVIEW=1` for kaku-viewer.
- With the PNG preview zoomed in, a new picture (a token tried, say) is
  shown with its sharp close-up at once, not blurry first and then
  sharpened a little apart.
- `--outline-text` SVG is written without indentation, a third smaller or
  more, and its ids start with `kaku-`.

## 0.3.0 — 2026-12-09

- With Notes on, a note's pin stays at its layer at every zoom: where
  pins would sit on one another it is a dot, which grows into the pin
  when pointed at, instead of a pin moved along onto another layer.
- In the preview, a click on a layer from an imported file (a part of
  an imported component's copy) outlines that part in each copy, with
  its size, instead of every imported layer on the page; its tag and
  *Go to line* name the imported file and line. `kaku --layers` gives
  such a layer `imported`, the file and line it is written at.
- The preview has a *Tokens* drawer, in VS Code, `kaku serve` and
  kaku-viewer: the drawing's design tokens by type, their values in the
  theme shown and where each is written; the eye at a row's end outlines
  the layers that use it, until it is shut. A click on a token opens a
  dialog on the canvas beside the drawer, with the editor its value
  calls for (a colour picker, a corner for a radius, a gap and the
  spacing scale, an opacity over a checker, a dial, the list of text
  cases, typography by part), and which set a change is written in and
  which themes it reaches. The canvas follows as you drag or type, and
  letting go changes that value on its line: an edit of the document in
  VS Code, the file in `kaku serve` and kaku-viewer, with Undo. The
  website's examples show the drawer, read-only.
- In a large token system the drawer keeps its references: a row shows
  a reference as a chip (`→ gray.500`) and a formula as written, and a
  reference opens the list of the tokens it can name, a loop greyed out,
  until you ask for a value of its own. A formula is drawn, never
  dragged, and edited as text. A typography's font, size and weight
  each refer to a token or have a value of their own. A long
  section folds into groups by name (`color.gray`, `color.blue`), each row
  reads a reference as written and gives every theme's value on hover,
  and another theme's line is a click from being shown on the canvas.
- What is typed in a field is written on Enter or on leaving it, never
  under the typing; Escape puts it back. ⌘Z / Ctrl+Z and ⇧ undo and redo
  the drawer's writes, as far back as you like, and a drag over a slow
  drawing shows on the canvas as it goes.
- A token's dialog lists the tokens that refer to it, each a click from
  its own. Clicking a layer on the canvas lists its tokens. Contrast is measured
  against the layer painted under a text, in every theme, for text and
  background colours alike (3:1 for large text); a token that fails, or
  a font kaku can't find, has a warning sign on its row that says why.
  Where a token is written is a click from its line.
- Lint reports a token that fails in several themes once, naming the
  themes only when it fails in some of them.
- An unknown token on a shape suggests the closest names ("did you mean
  color.accent.fg?") instead of listing every token of its type; `kaku
  token --set`/`--token` do the same for a mistyped name. A word where a
  number token's value goes says what goes there.
- A font token's editor lists the fonts kaku can find, each in its own
  face and in kaku's order: the drawing's, its `fonts` folder's, Google
  Fonts' (filtered by kind) and this computer's, and a click
  uses one. A Google font can be copied into
  `fonts/`, and a font only this computer has is flagged. `kaku fonts`
  lists the same, and `--copy FAMILY` copies a Google family into the
  drawing's `fonts` folder.
- `kaku token` lists the tokens, references as written beside their
  values (`{color.gray.50} → #F6F7F8`), and with `--format json` each
  theme's value and the layers on each page that use it (`usedOn`). With
  `--set [SET:]NAME[/PART]=VALUE` it changes one where it is written,
  after checking it in every theme, and prints the change as
  `FILE:LINE: before → after` (JSON with `--format json`). `--token` with
  the same values tries one for a run, for any command.
- `kaku fonts` leaves out the system's hidden families (macOS's `.SF …`)
  and samples a family in its regular face.

- The website's examples open in the preview, as VS Code and `kaku serve`
  show them, with Notes, Flows and Play, instead of their source. Two new
  ones, Habits and the Oddclay shop, and a page on notes, flows and Play.
- The preview's page and theme pickers open its own menu, under the
  picker, with a tick on the one shown and each page's boards under it,
  instead of the browser's list, which some browsers put far from the
  picker. A long list scrolls.

## 0.2.0 — 2026-12-08

- Notes and interactions: `note` lines say what a screen, a part or a
  component is for; `on` lines say what a click, hover, press, key or
  timer does (`go`, `open`, `close`, `back`, `url`, `set`); `when` lines
  say what leads on without one; `start=` marks where a flow begins.
  Copies have their component's lines. Lint checks where they lead.
- `kaku handoff` gathers them screen by screen, in Markdown for a person
  or an agent, or JSON. A line many screens share, such as a header's
  link to the cart, is listed once, with the screens it is on.
- The preview pins the layers with lines (*Notes*), draws arcs between
  screens, those of the screen under the pointer brought forward (*Flows*),
  names each screen above it, and plays them (*Play*): one screen at a time,
  following the lines as you click, onto other pages too. With several
  flows on the page, it asks which one to play. A pin grows from where
  it is: pointed at, into a row with its first line; clicked, into a card
  with all of them and a close button. An arc to the screen next to it
  is a straight line across the gap; further along the row it runs in a
  lane over the row, above the screens' names, and back along it in one
  under the row; to another row, along the gap under its row and the
  left margin. Lanes are nested, the longer outside, so arcs never cross
  a screen and seldom one another, and a click and a key that lead to
  the same board are one arc (`key Enter · click`). A link a
  component gives three screens or more, such as a header's link to the
  cart, is a tag on the cart's name, "from 9 screens", instead of an arc
  from each; pointing at the tag draws them. Labels keep clear of the
  screens' names and flow chips.
- VS Code shows the screen a `go` or `open` leads to, what leads to a
  screen and from it, and a component's lines on its `use` lines, when
  you hover them.
- A new example, `docs/examples/habits/habits.kaku`: a small habit
  tracker's sign-in and daily check-in, with its lines, to play in the
  preview.
- A larger one, `docs/examples/oddclay/oddclay.kaku`: a shop's sign-up,
  search, cart and checkout, on a desktop and on a phone, in Light and
  Dark, with the same screens on two pages.
- The preview draws the page without its background colour, so the canvas
  shows behind the boards; exports keep it. A flow chip ("Sign up
  (desktop)") plays the flow from its screen when clicked, and the Play
  menu opens under its button, its right edge level with the button's.
- With Notes or Flows on, a fitted preview leaves room for what they draw
  around the drawing: the screens' names and flow chips over the top row,
  the arcs under the bottom one, the tags beside a board shown alone.
- The preview shows line numbers only in a layer's right-click menu: not
  on the tag of the layer under the pointer, in the notes' cards, in the
  status bar or in the compile error, nor in VS Code's hovers (an arrow
  links to the line) or `kaku serve`'s list of findings.
- `scripts/vscode-run.sh` and the extension's integration tests work in a
  checkout with a long path, such as a git worktree: VS Code's profile
  goes in the temporary folder there.
- `scripts/vscode-run.sh` builds kaku with a new `local` profile:
  optimised like release, but without link-time optimisation, so it
  rebuilds in seconds after a change instead of a minute and a half.

## 0.1.15 — 2026-12-07

- A click on a layer in the preview outlines every layer of its line with
  its size, as before 0.1.14, and selects the line in the code when the
  code is open, without opening it; *Go to line* in the right-click menu
  opens it, with the copies and exports.
- Panning a zoomed-in preview stays sharp: the sharp parts already drawn
  stay on screen, and a new one, with room around the view, replaces only
  what it overlaps. Before, the whole view went blurry until it came.
- Space grabs the canvas whenever the pointer is over it, even with a menu
  open or a picker in the toolbar focused.
- Rendering is faster where it draws only part of a drawing: zoomed-in
  previews, `--crop` and `--around`. Groups out of sight are not drawn, and
  a shadow or blur is worked out only around what can be seen: a small
  zoomed-in area of a large shadowed card, 11 s before, takes 2.5 s.
- A shadow's spread takes the same time at any size: 4× renders of shadows
  with a spread are up to 3 times faster.

## 0.1.14 — 2026-12-07

- The preview (VS Code, `kaku serve` and kaku-viewer) stays sharp when you
  zoom in on a large drawing: the part on screen is rendered again at the
  zoom's own resolution, where before the one image, shrunk to fit the
  maximum size, only grew blurry.
- A click on a layer in the preview opens its menu, as a right-click does,
  and *Go to line* is the way to the code. The double-click that jumped to
  the line is gone.
- The preview's menu exports the whole page (or the board shown) as PNG,
  JPEG or SVG, on a layer or on the empty canvas.
- Rendering a drawing with a shadow's negative or positive spread is
  faster, up to 5 times at 2× or more, for the same pixels.

## 0.1.13 — 2026-12-06

- `[part]{.style}` in a text gives that part a style's colour, font, size,
  weight, letter spacing and flags, so one text can be coloured like code
  and still wrap as one. `{.a .b}` applies two styles, and spans work in
  overrides too. lint checks the contrast of every part.
- `fit=contain` on an image shows the whole picture, as large as fits, in
  the middle of its box.
- A board with a layout and `h=fill` is never shorter than its content, so
  cards filling a grid row all take the height of the tallest card.
- Fonts from Google Fonts are downloaded whole, with every script they
  cover: Japanese fonts with their kana and kanji, Inter with Greek and
  Cyrillic. Fonts cached by earlier versions are downloaded again.
- A character a text's font lacks is drawn in a fallback font, and only
  that character: before, a ✓ in a monospaced line redrew the whole line in
  another font. `describe` names the fallback, and lint warns about a
  character no font has.
- lint no longer warns that a hidden `w=fill` shape gets no space.

## 0.1.12 — 2026-12-06

- `brew install loalf/tap/kaku` installs the release's binary instead of
  building kaku with Rust, so it takes seconds and needs no Rust toolchain.
- `import "design-system.kaku"` brings another file's palette, styles,
  components, token sets and themes into a drawing, so the screens of a
  product share one design system. Imported files can import others; a
  name defined in two files is an error. The imported components a drawing
  uses go on a page named after their file. Findings in an imported file
  name it (`design-system.kaku:42: warning: ...`, and `imported` in
  `lint --format json`), `stats` lists the imports, and `--list` lists the
  themes, imported ones included. `kaku help imports`.
- `kaku serve`, kaku-viewer and the VS Code preview redraw when a file the
  drawing imports is saved; the extension's theme picker offers imported
  themes, and its error strip opens the imported file an error is in.
- The Claude Code skill keeps a product's design system in one file that
  its other drawings import; `examples/sign-in.kaku` shows how.

## 0.1.11 — 2026-12-06

- Overrides, variant lines and `hide=`/`show=` reach shapes whose names have
  spaces, quoted: `use Row "Meta text"="20 min" hide=Status,"Action bar"`.
- `-n` takes a layer's path as lint prints it (`Screen/Bar/Tab`) besides a
  name or id, and a path that skips a layer, given to `-n`, `--around` or
  `describe -n`, is answered with the full one.
- lint warns about `align=center` or `right` on a text without a box, where
  it does nothing, and hints at a word left alone on the last line of a
  headline (24px and up). A contrast just short of the aim shows two
  decimals (`4.47:1`, not `4.5:1`).
- Errors say what to do instead: an option a copy can't change (`Bar.w=`,
  `padding=` on a copy, or on a copy in a variant line) lists what a copy
  can change and the variant to make; an unknown style points to a
  typography token of that name (`typo={web.logo}`); unknown components
  and styles are listed closest first, at most 20; a negative `gap`, a token
  that is also a group and a palette name with a space say how to fix them.
- `kaku help TOPIC` prints one part of the format docs, which are built
  into kaku: `kaku help variants` the guide's section on variants, `--spec`
  the specification's. `kaku help` lists the topics with their sizes; any
  heading's words or a section number of the specification work too, and an
  unknown word gets the closest topics. `kaku help lint` and the other
  commands still print the command's help.
- Drawings with photos render faster, and look the same: a photo used
  several times is decoded once per render instead of every time it is
  drawn. On a 14-page app design, pages with many photos take 15–40% less
  time, and every page 11 s instead of 14 s.
- The preview (in VS Code, kaku-viewer and `kaku serve`) has a right-click
  menu. On a layer, it copies a reference for an agent (`Hero/Headline
  (text) in landing.kaku:214, id …`), the layer's path or its id, exports
  the layer as PNG, JPEG or SVG, and exports the whole drawing for Penpot
  (.penpot) or Figma (.figma.json); in VS Code it also goes to the layer's
  line. Exports are at 1×, in the theme shown, saved where a save dialog
  says (VS Code, kaku-viewer) or downloaded (`kaku serve`), and a toast
  offers to show the file.

## 0.1.10 — 2026-12-05

- Large drawings render much faster, and look the same. On a 14-page app
  design of 11,000 lines, one page takes 0.37 s instead of 2.4 s, and every
  page 15 s instead of 44 s. Font files from `--fonts-dir` and `fonts`
  folders are read once instead of for every text measured, each text and
  image is measured or read once, and only the page drawn is turned into
  shapes. `lint` and `describe` are faster too.
- html2kaku (`html2kaku/`) captures a live web page as a `.kaku` drawing:
  the layers the browser drew, components for the parts that repeat, and
  design tokens from the page's CSS variables, with Light and Dark themes
  when the page has a dark mode. See its README.

## 0.1.9 — 2026-12-04

- `kaku serve drawing.kaku` shows a drawing in the browser with the VS Code
  extension's preview, redrawn whenever its file is saved: page, board and
  theme pickers, zoom and pan, layers under the pointer, and lint's findings.
  It works with any editor.
- kaku-viewer, a Mac app with the same preview (`viewer/`): a window for
  each drawing, opened from the File menu, by dropping it on the window or
  from the Finder, and redrawn whenever its file is saved. Install it with
  `brew install --cask loalf/tap/kaku-viewer`, or from the release's
  `kaku-viewer-macos.zip` (Apple silicon and Intel). It is not signed by
  Apple yet.
- The Claude Code plugin shows a large or busy drawing in VS Code, the
  desktop app and the phones instead of saying it is too large: its picture
  shrinks until it fits, as large as it can.

## 0.1.8 — 2026-12-04

- The Claude Code plugin's pane has pickers for the page or board shown and
  the theme, as the VS Code preview does, on every surface. The choice stays
  while the drawing is edited and starts again on another drawing.
- `/kaku-show` opens the pane on the drawing, takes `--theme NAME`, and finds
  a file picked with `@` (`/kaku-show @art/logo.kaku`).

## 0.1.7 — 2026-12-04

- The documentation and `kaku --help` present `.kaku` as the format at the
  centre, with Penpot and Figma as places to export a drawing to. The help's
  examples use `.kaku` drawings; `.penpot` files work as before.
- `--outline-text` draws the text of an SVG export as outlines, so the SVG
  looks the same in a viewer that lacks its fonts.
- The Claude Code plugin shows drawings as pictures in the chat, on the
  terminal, in VS Code, the desktop app and the phones: a `kaku_draw` tool
  Claude draws with instead of ASCII art, the picture under a `kaku` command
  that renders, proposals drawn above a question that offers `.kaku` files,
  a `/kaku-pane` that follows the drawing being worked on, and `/kaku-show`.
- Rendering, `lint`, `describe` and `kaku figma` read a `.kaku` drawing
  straight from memory instead of through a `.penpot` file: 25–40% faster
  on larger drawings (7–10% for PNG renders), with the same results.

## 0.1.6 — 2026-12-04

- Fonts are looked up by family. kaku asks Google Fonts once which weights a
  family has and keeps the answer in its cache. A text in a weight the family
  lacks is now drawn in the nearest one by the CSS rules, with a warning:
  semibold Lato used to come out Regular, and is now Bold. The Figma plugin
  picks the same weight. Files cached under the wrong weight by earlier
  versions are drawn as what they are, and removed once the family's weights
  are known.
- A `fonts` folder next to a drawing (or above it, up to the root of its
  repository) is searched like `--fonts-dir`, so brand fonts work in the
  terminal and the VS Code preview without options.
- A family Google Fonts doesn't have is remembered for a week instead of
  being asked for on every run, and the fonts a drawing needs are
  downloaded in parallel.
- Releases include the Figma plugin, built, as `kaku-figma.zip`: unzip it and
  import its `manifest.json` in Figma, with no need to build it from a clone.
- The Claude Code plugin moved from `plugin/` to `claude-plugin/` in the
  repository. Installs through the marketplace pick up the new path; copies of
  `plugin/skills/kaku` should be replaced with `claude-plugin/skills/kaku`.
- The Claude Code plugin and the Figma plugin now carry kaku's version, like
  the extension.
- Every push and pull request is checked: formatting, lints, the Rust, VS Code
  and Figma tests, and new snapshot tests of every drawing in the repository.

## 0.1.5 — 2026-12-03

- The VS Code extension shows the kaku logo and its name in lower case.

## 0.1.4 — 2026-12-03

- The VS Code extension is renamed `kaku-lang` and published on the VS Code
  Marketplace.

## 0.1.3 — 2026-12-03

- Boards and components lay out their contents like CSS flexbox and grid
  (`layout=row|column|grid`, `gap=`, `padding=`, `w=fill`), and components can
  have variants.
- The VS Code preview is redesigned, and `.kaku` files open in it.
- Releases carry kaku built for Linux, macOS and Windows, and the VS Code
  extension.

## 0.1.2 — 2026-12-03

- `kaku describe` describes a drawing as text: boxes, gaps, measured text,
  colours and contrast.
- `--layers` writes where each layer is in an image, and the `.kaku` line it
  came from.
- `kaku figma` writes drawings for the new Figma plugin, which turns them into
  layers, components, variables and text styles.
- kaku reads drawings from standard input, and `lint --format json` prints
  findings as JSON.
- A VS Code extension for `.kaku` drawings: highlighting, a live preview
  where a click shows the source, and lint findings as problems.
- The `kaku` skill for Claude Code, installable as a plugin.
- The Homebrew formula follows each release.

## 0.1.1 — 2026-12-02

- kaku is released under the MIT license.

## 0.1.0 — 2026-12-02

- First release: renders `.penpot` files to PNG, JPEG, WebP, PDF and SVG,
  builds `.penpot` files from `.kaku` drawings, and checks drawings with
  `lint`.

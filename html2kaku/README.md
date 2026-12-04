# html2kaku

Captures a live web page as a `.kaku` drawing: the layers the browser drew,
components for the parts that repeat, and design tokens from the page's CSS
variables, with Light and Dark themes when the page has a dark mode. From
there, `kaku figma` and `kaku build` take it into Figma and Penpot.

It exists to keep designs and the shipped site in step. Capture the site,
put the capture next to the design, and compare. Run it again later and
diff the captures to see what changed on the site.

```sh
cd html2kaku && npm install
node src/cli.ts https://example.com -o captures/home.kaku
kaku captures/home.kaku -e home.png        # render it
kaku figma captures/home.kaku              # for Figma, through the kaku import plugin
kaku build captures/home.kaku -o home.penpot
```

It needs Node 23.6 or later, which runs the TypeScript sources directly,
and Google Chrome (or `--chrome PATH` to a Chromium binary).

## What it writes

| File | What it is |
|---|---|
| `NAME.kaku` | The drawing: tokens, a `Site` page with the page as one board, and a `Components` page with the components' mains |
| `NAME-assets/` | The images it uses, named by their content (an unchanged page gives the same names) |
| `NAME.tokens.json` | The tokens in the Tokens Studio / Penpot layout (sets, `$themes`, `$metadata`), each with the CSS variable it came from |
| `NAME.report.json` | The components (copies, size, layout), how many tokens are used, the colours with no CSS variable, and warnings |
| `NAME.site.png`, `NAME.site-dark.png` | Screenshots of the page, to compare with a render of the drawing |
| `NAME.curation.json` | Read, not written, unless you pass `--curate`: names and decisions to apply (see Curation) |

The output is deterministic: the same page gives the same files byte for
byte. Diffs between two captures therefore show only what changed on the
site.

## Options

```
-o, --out FILE        the .kaku file to write (default: ./<page title>.kaku)
--width N, --height N the viewport (default 1440x900); run once per breakpoint
--selector CSS        capture only this element (a header, one section)
--hide CSS            leave out what matches (repeatable): cookie banners, chat widgets
--dark MODE           how the page goes dark: media (prefers-color-scheme, the default),
                      class:NAME (a class on <html>), attr:NAME=VALUE, or none
--min-repeat N        copies a subtree needs to become a component (default 2)
--no-components       don't look for components
--no-infer            only tokens from CSS variables; other values stay literal
--font-map FROM=TO    use font TO for CSS family FROM, e.g. --font-map "Brand Sans=Inter"
--wait MS             wait this long after loading, for pages that animate in
--lint                run `kaku lint` on the result
--debug               also write NAME.ir.json, the tree captured from the page

--curate              ask Claude to decide what the curation file doesn't decide yet
--curate-again        ask about everything again
--curation FILE       the curation file (default NAME.curation.json; share one across pages)
--no-curation         ignore the curation file
--provider P          bedrock (Claude in Amazon Bedrock, the default) or claude (the Claude API)
--region R, --aws-profile NAME   the AWS region and profile for Bedrock
--model ID, --effort LEVEL   the model (default global.anthropic.claude-opus-5-5 on Bedrock,
                      claude-opus-5-5 on the Claude API) and its effort (default medium)
--dry-run             with --curate: write the request to NAME.curation-request/, send nothing
--verify              render the page with and without the curation and check they match
```

## How a page becomes a drawing

- **Layers.** Every element that draws something becomes a shape:
  - A box with a background, border or shadow becomes a `rect`, or a `board`
    if it has children (frames, as designers build them).
  - Wrappers that draw nothing and hold a single child are left out.
  - Semantic containers (`header`, `nav`, `section`, `li`, `button`...) are
    always kept.
  - Positions are the browser's, relative to the parent board.
  - Layer names come from the element's id, its first meaningful class
    (utility classes and hashed class names are skipped) or its tag.
- **Text.** Each line or paragraph is one `text`. Bold runs are `**…**`; links
  and other inline styles take the paragraph's style, unless the link is the
  whole line. Line height, letter spacing, alignment, case and decoration
  are kept. Wrapped text keeps its wrap width; balanced text
  (`text-wrap: balance`) wraps at its widest line.
- **Images and icons.**
  - `<img>` and CSS background images are downloaded. Formats kaku can't
    read (SVG, GIF, AVIF) are turned into PNG.
  - Inline SVG icons become `path`s (arcs and transforms included).
    Gradients, masks, `<use>` and the like are rasterised.
  - Icon-font glyphs are drawn to PNG with the page's own font.
  - `::before` and `::after` are captured as if they were elements.
- **Tokens.**
  - **From CSS variables:** every custom property on `:root` (or `body`)
    becomes a token. The type comes from the value and the name: colour,
    radius, spacing, sizing, font size, family, weight and so on.
  - **Aliases:** `--text: var(--gray-900)` becomes `text={gray-900}`.
  - **Themes:** variables that change in dark mode go to `Light` and `Dark`
    sets, with `Mode/Light` and `Mode/Dark` themes. Others go to `Base`.
  - **Linking:** each shape's colours, radii and fonts link to the token
    with the same value in both modes. A variable that changes with the
    theme wins over a fixed one, and an alias wins over a primitive.
  - **No variable:** values with no variable get an inferred token
    (`color-blue-500`, `radius-8`, `font-size-18`), listed in the report.
    This is the "hardcoded" list.
  - **Typography:** distinct text styles become typography tokens, named
    after the heading level that uses them most (`typo-h1`) or their size
    (`typo-text-14-medium`).
- **Components.**
  - **Grouping:** subtrees with the same structure and look become one
    component, whatever their texts and images say: the same tags, classes,
    fills, borders, text styles and icons.
  - **Colours and charts in copies:** a copy can override a shape's solid
    colour and a text's colour, so these may differ below the first box that
    draws something (an avatar's colour in a feed row). Around a box that
    draws nothing (a link around its text), the colours are the look: a red
    link and a grey one stay two components. SVGs that differ between copies
    (a chart or a flag in each card) become images, which each copy
    overrides. The same SVG in every copy stays vector.
  - **Fixed or hugging:** if every copy has the same geometry, the component
    keeps fixed positions. If sizes differ because texts differ (buttons
    with longer labels, a name next to an avatar), the boxes that hold those
    texts get a row or column layout that hugs their content, at any depth.
    A box that keeps its right edge or its centre while it grows (a count
    against the right edge) goes in a transparent `-anchor` board that
    places it there. This only happens when the browser's geometry proves
    that the drawing gives the same result in every copy. Copies that can't
    be drawn from one main stay plain shapes.
  - **Copies:** each copy is a `use` with overrides for its texts, images
    and colours.
  - **Names:** names come from the class (`Card`), BEM-style modifiers give
    the kind (`btn btn-primary` is `Btn/Primary`), and the tag is the
    fallback (`Link`, `ListItem`).

## Curation

The capture names things after the markup (`hero-copy`, `Btn/Primary`,
`Tier2/Element3`, `color-gray-500`, `typo-text-15-bold`) and makes a
component of anything that repeats. A curation file holds the decisions a
person (or Claude) makes on top of that:

- names for the page, its boards, its components, its inferred tokens and
  its text styles;
- which repeats aren't really components (`keep: false`), so their copies
  are drawn as plain shapes;
- variant sets: components that are versions of one thing become one
  component with a `variant` line each, and the copies pick theirs
  (`use Button Kind=Ghost`).

```json
{
  "page": "Home",
  "board": "HomePage",
  "boards": { "hero": "Hero", "hero/hero-copy": "HeroCopy" },
  "components": { "7fne3az20c9c": { "name": "Card/Feature", "keep": true } },
  "variants": [
    { "name": "Button", "property": "Kind",
      "members": [{ "key": "m42j8u1lljwf4", "value": "Primary" }, { "key": "1mzt02v15noggh", "value": "Ghost" }] }
  ],
  "tokens": { "color|#FFFFFF|#FFFFFF": "color-on-brand" },
  "typography": { "ty|Inter|56|700|1.1|-1": "typo-display" }
}
```

Each decision is keyed by something that stays the same while the site
does:

- **Boards:** the layer path.
- **Components:** the structure of their markup (tags and classes),
  listed as `key` in the report. When several components share that
  structure, a hash of their look is added to tell them apart.
- **Inferred tokens:** their value.
- **Text styles:** their font, size, weight, line height and letter
  spacing.

Every run applies the file the same way, so curated captures still diff
cleanly. When the site changes, only the new or changed things come out
with automatic names.

**Claude fills it in.** `--curate` sends Claude the screenshot (in tiles),
a picture of each component and a summary of the drawing. The summary
lists the boards with their texts, the components with sample texts, the
inferred tokens and text styles, the page's CSS token names, and the
groups of components that could be variant sets. Claude answers in a
fixed JSON shape, and only about what the file doesn't decide yet. Its
answer is checked before it goes into the file:

- names kaku won't take are dropped;
- a variant set must come from one group whose shapes merge;
- a token name must not already be taken.

After the check, the file is saved and the drawing is written from it.
Review the file like code and keep it in git. Run with `--curate` again
after the site changes, and Claude is asked only about what's new.

The request goes to Claude in Amazon Bedrock unless you pass
`--provider claude`. It uses the `bedrock-runtime` endpoint, as Claude
Code does, and a global inference profile
(`global.anthropic.claude-opus-5-5`): AWS sends each request to a region
with capacity, whichever region you call from. Pass `--model` for a
profile that keeps requests in one geography (`us.`, `eu.`, `apac.`).

It needs:

- **Model access.** You don't request access first: in commercial regions
  AWS subscribes the account to a model the first time it is called. That
  first call needs `aws-marketplace:Subscribe`, `aws-marketplace:Unsubscribe`
  and `aws-marketplace:ViewSubscriptions` for whoever makes it, and a valid
  payment method on the account.
- **Permissions:** `bedrock:InvokeModelWithResponseStream` on the inference
  profile and the models behind it, and `bedrock:CallWithBearerToken` too
  when you use a bearer token.
- **A region:** `--region`, `AWS_REGION` or `AWS_DEFAULT_REGION`, and
  `us-east-1` when none is set.
- **Credentials**, the first that is set:
  - `--aws-profile`;
  - `AWS_BEARER_TOKEN_BEDROCK` (an Amazon Bedrock API key; a short-term
    one works only in the region it was made in);
  - the default AWS credential chain (`AWS_ACCESS_KEY_ID` and
    `AWS_SECRET_ACCESS_KEY`, `aws sso login`, `~/.aws`).

  If Claude Code runs on Bedrock on your machine, html2kaku can use the
  same `AWS_BEARER_TOKEN_BEDROCK` and region. A token set in Claude
  Code's `settings.json` (under `env`) is only set inside Claude Code,
  though: export it in your shell, or put it in `.env.local`.

Environment variables can also go in a `.env.local` file in the directory
you run html2kaku from (git ignores it in this folder). Variables already
set in the shell win over the file.

```sh
# .env.local
AWS_BEARER_TOKEN_BEDROCK=...
AWS_REGION=us-east-1
```

```sh
export AWS_BEARER_TOKEN_BEDROCK=...  # or AWS credentials; AWS_REGION defaults to us-east-1
node src/cli.ts https://example.com -o captures/home.kaku --curate
node src/cli.ts https://example.com -o captures/home.kaku --curate --dry-run   # see what would be sent
node src/cli.ts https://example.com -o captures/home.kaku --curate --provider claude   # the Claude API (ant auth login, or ANTHROPIC_API_KEY)
```

The request uses Claude Opus 5.5 with adaptive thinking. If the model
declines, another model answers instead:

- **On Bedrock**, the SDK sends the request again to Claude Opus 4.8
  (`global.anthropic.claude-opus-4-8`), since Bedrock has no server-side
  fallback.
- **On the Claude API**, the API passes it to its default fallback model
  (`fallbacks: "default"`).

**Checks.** With `--curate` (or `--verify`), the page is rendered with
and without the curation, and the two renders must match pixel for pixel:
names and variant sets mustn't change how anything looks. Variant sets
are only made when the members have the same shapes, with the same names
in the same places, and differ only in what a `variant` line can say:

- fills and text colours;
- sizes and radii;
- strokes (added, not taken away);
- padding and gaps;
- texts.

A set that can't be made is reported, and its components stay separate.

## Using it to check for drift

1. Capture the pages that have designs. Pass `--hide` for anything that
   isn't part of the design, and run once per breakpoint (`--width 390`).
2. Keep the captures in git, and capture again on a schedule or in CI. A
   diff of the `.kaku` and `.tokens.json` files shows what changed on the
   site:
   - a token's value;
   - a component gaining a shape;
   - a colour that lost its variable (it moves to the inferred tokens).
3. Compare with the design in one of these ways:
   - **Side by side:** bring the capture into the design file with
     `kaku figma` (or `kaku build` for Penpot) and the kaku import plugin,
     and place it next to the design.
   - **Tokens:** compare `NAME.tokens.json` with the design's variables.
     Both are in the Tokens Studio layout.
   - **Pictures:** compare `NAME.site.png` with an export of the design.
4. To bring a design back in line, copy the tokens and components from the
   capture. They are linked, so the design system updates in one place.

## What it doesn't do (yet)

- **Fonts.** kaku renders with Google Fonts or fonts in a `fonts` folder next
  to the drawing (TTF/OTF). A site's own webfonts (WOFF2) aren't copied:
  - Add their TTF/OTF files to that folder, or map them to a Google font
    with `--font-map`.
  - Text in a substitute font measures differently, so wrapped lines can
    come out longer.
- **Inline styles.** A paragraph is one text with one style: links inside
  running text get the paragraph's colour, and underlines on part of a line
  are lost.
- **Layout.** Only components get layouts; the rest of the page keeps fixed
  positions, which is what `kaku figma` produces anyway.
- **Breakpoints.** Each viewport is a separate capture.
- **Variants.** They come only from curation: on its own the capture
  writes `Btn/Primary` and `Btn/Ghost` as separate components.
- **Effects.** Transforms, `clip-path`, masks, blend modes, filters other
  than blur and `backdrop-filter` are ignored. Gradient stops are evenly
  spaced, as in kaku.
- **Cross-origin stylesheets.** Their variables keep their values but lose
  their aliases (the browser won't show their rules).

## Code

| File | What it does |
|---|---|
| `src/cli.ts` | The command line |
| `src/build.ts` | From a capture to the `.kaku` text, with a curation applied |
| `src/curation.ts` | Curation files: keys, loading, saving, applying names and decisions |
| `src/curate.ts` | Asking Claude (on Bedrock or the Claude API): the summary, the pictures, the request, checking the answer |
| `src/variants.ts` | Merging components into a variant set |
| `src/capture.ts` | Opens the page in Chrome with Playwright, captures it in light and dark mode, saves images |
| `src/page.ts` | Runs in the page: walks the DOM and returns boxes, texts, images, icons and CSS variables (`src/ir.ts` has the types) |
| `src/tokens.ts` | Token sets and themes, matching values to tokens, inferred tokens, `tokens.json` |
| `src/components.ts` | Finding repeated subtrees and the layout their copies share |
| `src/emit.ts` | Writing the `.kaku` text |
| `src/svgpath.ts`, `src/color.ts` | SVG path maths; colour names |

Check a change with `npm run typecheck` and `npm test`. The end-to-end test
captures `test/fixtures/landing.html` in Chrome and checks that the drawing
lints clean and comes out the same twice. It is skipped when Chrome isn't
available. `test/curation.test.ts` covers curation on a page built by hand,
with a made-up answer from Claude, so it needs neither Chrome nor the API.
`test/components.test.ts` covers finding components (colours, SVGs, boxes
that grow with their text) on pages built by hand.

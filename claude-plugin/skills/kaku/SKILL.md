---
name: kaku
description: Visual design with the kaku CLI, which renders .kaku text drawings to PNG, SVG and PDF, and exports them to Penpot and Figma. Use whenever someone wants something designed, drawn or mocked up as an image or a design file - brand identities, logos and style guides; design token systems with light and dark themes; UI for websites, landing pages, dashboards, iPhone, iPad and Android apps; component libraries; icons, illustrations, social posts, banners and other graphics; diagrams, flowcharts and charts - or asks to work with .kaku files (or .penpot files).
---

# Designing with kaku

`kaku` renders `.kaku` drawings (one line per shape, indentation for
nesting, design tokens, components) to PNG, JPEG, WebP, SVG or PDF, offline,
and exports them to Penpot and Figma. Its `lint` catches what is hard to see
in an image (low contrast, clipped text, shapes lost in one theme, uneven
spacing, near-miss alignment); its `describe` prints the drawing as text,
measured with the real fonts, so measuring needs no image. Judging how it
looks does. The `.kaku` file is the source of truth and the design spec:
keep the grid, spacing and decisions in its comments, and what the screens
do (where each button leads, what a part shows, the empty and error
states) in `note`, `on` and `when` lines, which `kaku handoff` gathers for
whoever builds them.

Work in a loop: write the drawing, lint it, read its description, render
it, look at it, and fix it until it is right. Read the docs sparingly, but
never skip the looking.

## Read only what the job needs

The files are in this skill's `references/` directory. Read what your job
lists, once, and nothing more; never all of `kaku.md` or `spec.md`.

| The job | Read |
|---|---|
| A quick diagram: flowchart, architecture sketch, state or sequence diagram, small chart, rough wireframe that explains something | `diagrams.md`, nothing else |
| Brand identity, logo, palette, type pairing, brand sheet | `workflow.md`, `cheatsheet.md`, `brand.md` |
| Design tokens, themes, foundations, component library | `workflow.md`, `cheatsheet.md`, `tokens.md` |
| Screens: website, landing page, dashboard, iOS, Android | `workflow.md`, `cheatsheet.md`, `screens.md` |
| Icons, illustration, social posts, banners, any other graphic | `workflow.md`, `cheatsheet.md`, `graphics.md` |
| More work in an existing `.kaku` file | `workflow.md`, from "Working in an existing file"; the file shows its syntax, so `cheatsheet.md` only for what it doesn't use yet |
| Several drawings of one product (screens, flows, pages) | as for screens, and `tokens.md` "One system, many files": one design system file that the others `import` |

`workflow.md` is the process and the checks; `cheatsheet.md` the syntax,
and the `kaku help TOPIC` that prints one section of the docs for the
rest. A job that touches a second playbook's topic (an app's dark theme, a
brand's social post) reads only that section. The example drawings are
listed in `workflow.md`: read the closest one only when starting a new
drawing of its kind.

## Setup

Run `kaku --version`. If it is missing, install it (ask first, it changes
the user's machine): `brew install loalf/tap/kaku` (macOS, Linux) or, with
Rust, `cargo install --git https://github.com/loalf/kaku`. If a flag these
docs use is missing from `kaku --help`, the installed kaku is older than the
skill: suggest upgrading. Fonts are fetched from Google Fonts on first use
and cached, so the first render needs the network.

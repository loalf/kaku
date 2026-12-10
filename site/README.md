# The kaku website

The source of https://loalf.github.io/kaku/: the docs, the examples
gallery and a home page.

```sh
just site          # build it into site/dist
just site-serve    # build it and serve it at http://127.0.0.1:8000/
```

## Where things come from

- **The look** comes from the designs in [design/](design/), drawn in
  `.kaku`. `system.kaku` holds the tokens, the text styles and the shared
  parts; `home.kaku`, `docs.kaku` and `examples.kaku` are the pages, on
  desktop and mobile, in Light and Dark. Change a design first, then follow
  it in CSS.
- **The tokens** are not copied by hand. `build.py` reads the token sets in
  `design/system.kaku` and writes them as CSS custom properties with the same
  names (`color.bg.canvas` is `--color-bg-canvas`, `type.h1` gives
  `--type-h1-size` and so on), Light by default and Dark under
  `[data-theme="dark"]` and the system's dark mode.
- **The docs pages** are cut from `README.md`, `docs/kaku.md`,
  `docs/spec.md` and `CHANGELOG.md`, by heading: `PAGES` in `build.py`
  says which sections make which page. Edit the Markdown, not the site. The
  build stops if a section `PAGES` names is gone, or if a link or anchor
  is broken.
- **The gallery** is rendered from the drawings in the repository at
  build time (`EXAMPLES` in `build.py`), so it never goes stale. The build
  uses `target/release/kaku` if you built it, else `kaku` on your `PATH`;
  `--kaku PATH` picks another, and `--no-render` uses the committed PNGs.
- **Each example opens in the preview** of VS Code and `kaku serve`, with
  Notes, Flows and Play, at `examples/<slug>/`. GitHub Pages can't run
  kaku, so the build runs `kaku serve` on each drawing and saves its
  answers (every page and board, in every theme) as files that
  `src/serve/web/host.js` reads instead. Zooming in doesn't sharpen there,
  and nothing exports. With `--no-render` the cards link to the source.
- **The home page's** text is `src/home.html`; the styles and scripts are
  `src/style.css` and `src/site.js`.

`build.py` needs only Python 3, with no packages. Every link it writes is
relative, so the site works under `/kaku/` and from a local server alike.

## Publishing

`.github/workflows/pages.yml` builds and deploys the site on every push to
`master` that changes the docs, the site or the examples, with the latest
released kaku rendering the gallery. It needs the repository's
*Settings › Pages › Source* set to **GitHub Actions**.

### As a container

`Dockerfile` builds the same site for https://trykaku.xyz/ and serves it with
nginx (`nginx.conf`); Coolify runs it. `SITE_URL` is a build argument: the
404 page and the social image need to know where the site is
(`build.py --url`). To try it:

```sh
docker build -f site/Dockerfile -t kaku-site .
docker run --rm -p 8080:80 kaku-site    # http://127.0.0.1:8080/
```

Both builds use the latest *released* kaku. A push that is also a release
builds before its binaries are out, so build the site again after a release.

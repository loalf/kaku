# The kaku website

The source of https://trykaku.xyz/: the docs, the examples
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
  Notes, Flows and Play, at `examples/<slug>/`. The site is only
  files, so the build runs `kaku serve` on each drawing and saves its
  answers (every page and board, in every theme) as files that
  `src/serve/web/host.js` reads instead. Zooming in doesn't sharpen there,
  and nothing exports. With `--no-render` the cards link to the source.
- **The film** is in [film/](film/): `kaku.mp4`, its captions, and the poster,
  which is drawn in `design/film.kaku` (`kaku site/design/film.kaku -e
  site/film/poster.jpg`). `README.md` shows the poster too, and links to the
  film on the home page.
- **The home page's** text is `src/home.html`; the styles and scripts are
  `src/style.css` and `src/site.js`.

`build.py` needs only Python 3, with no packages. Every link it writes is
relative, so the site works under any path and from a local server alike.

## Publishing

Coolify builds `Dockerfile` and serves the site with nginx (`nginx.conf`) on
every push to `master` that changes the docs, the site or the examples. Its
settings are in the private repository `loalf/coolify-host`. To try the
container:

```sh
docker build -f site/Dockerfile -t kaku-site .
docker run --rm -p 8080:80 kaku-site    # http://127.0.0.1:8080/
```

The gallery is rendered with the latest *released* kaku. The push of a
release's commit builds the site before its binaries are out, so
`release.yml` has Coolify build it again, without the cache, once they are.
It needs the repository secret `COOLIFY_DEPLOY_TOKEN`, a Coolify API token
with only the *deploy* permission.

The site used to be at https://loalf.github.io/kaku/. `redirects.py` writes
the pages that send each old address to the new one, and
`.github/workflows/pages.yml` publishes them on GitHub Pages.

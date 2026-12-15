#!/usr/bin/env python3
"""Write the pages that send https://loalf.github.io/kaku/, where the
website used to be, to https://trykaku.xyz/.

    python3 site/redirects.py OUT

GitHub Pages can't answer with a redirect, so each page that was there
becomes a small one that goes to the same page on the new site, keeping the
anchor. The list is of the pages that were published at the old address: a
new page doesn't belong here. If one of them moves on the new site, give its
new path as the value. 404.html sends on everything else.
"""

import html
import json
import sys
from pathlib import Path

OLD = "/kaku/"
NEW = "https://trykaku.xyz/"

DOCS = """introduction install first-drawing command-line lines-and-shapes
components layouts variants design-tokens colours-and-options imports
notes-and-interactions lint describe editors penpot-and-figma claude-code
specification fonts limitations changelog""".split()
EXAMPLES = """cooking-pot pricing themes habits oddclay landing-page
ios-app-screen product-list design-system brand-sheet kaku-icon""".split()

# The old path of each page: its path on the new site.
PAGES = {p: p for p in ["", "examples/", *(f"docs/{d}/" for d in DOCS), *(f"examples/{e}/" for e in EXAMPLES)]}
# Gone with Penpot and Figma support: the nearest page left.
PAGES["docs/penpot-and-figma/"] = "docs/editors/"


def page(url, script):
    # Without JavaScript the refresh does it, and loses the anchor.
    u = html.escape(url)
    return f"""<!doctype html>
<html lang="en">
<meta charset="utf-8">
<title>kaku has moved</title>
<link rel="canonical" href="{u}">
<script>{script}</script>
<noscript><meta http-equiv="refresh" content="0; url={u}"></noscript>
<p>kaku's website has moved to <a href="{u}">{u}</a>.</p>
</html>
"""


def main():
    if len(sys.argv) != 2:
        sys.exit("usage: python3 site/redirects.py OUT")
    out = Path(sys.argv[1])
    for old, new in PAGES.items():
        folder = out / old
        folder.mkdir(parents=True, exist_ok=True)
        url = NEW + new
        (folder / "index.html").write_text(
            page(url, f"location.replace({json.dumps(url)} + location.search + location.hash)"))
        if old.startswith("docs/"):  # each docs page is also there as Markdown
            (folder / "index.md").write_text(f"This page has moved to {url}index.md\n")
    (out / "404.html").write_text(page(NEW, (
        f"var p = location.pathname; location.replace({json.dumps(NEW)} + "
        f"(p.indexOf({json.dumps(OLD)}) ? '' : p.slice({len(OLD)})) + location.search + location.hash)")))
    print(f"wrote {out}: {len(PAGES)} redirects to {NEW}")


if __name__ == "__main__":
    main()

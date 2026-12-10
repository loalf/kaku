#!/usr/bin/env python3
"""Build the kaku website into site/dist.

    python3 site/build.py [--out DIR] [--url URL] [--kaku PATH] [--no-render]

Python with the standard library only: every runner and every Mac has
python3, so the site builds with nothing to install (Node would need a
Markdown package, a lockfile and npm ci). The Markdown here is the subset
the repository's docs use.

The look comes from the .kaku designs in site/design/: tokens.css is
generated from system.kaku's tokens, one CSS custom property per token
with the same name (color.bg.canvas is --color-bg-canvas), and
site/src/style.css follows the designs' components.

Pages:
  index.html               home, from site/src/home.html
  examples/index.html      the gallery: real drawings, rendered with kaku
  examples/<slug>/         each drawing in the preview of VS Code and
                           kaku serve, with Notes, Flows and Play: its
                           renders are worked out here (viewer below)
  docs/<page>/index.html   the docs, cut from README.md, docs/kaku.md,
                           docs/spec.md and CHANGELOG.md (PAGES below)
  docs/<page>/index.md     the same page as Markdown
  search.json              the search index (⌘K)

Every link is relative, so the site works under any path and from a local
server alike. The build fails on a broken internal link or
anchor, and when a section PAGES names is gone from the docs.
"""

import argparse
import datetime
import hashlib
import html
import json
import re
import shlex
import shutil
import socket
import subprocess
import sys
import time
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SITE = ROOT / "site"
REPO = "https://github.com/loalf/kaku"
HOME = "https://trykaku.xyz/"  # the address README.md links to
# Where the site is served (--url); only 404.html and og:image need it.
URL = HOME
BASE = "/"  # the path of URL

# What's new, shown above the headline while the version is current.
NEWS = {"0.1.12": "one drawing can import another"}

PRE = None  # the text between a file's title and its first section
ALL = "*"  # the whole file, after its title

# The docs: sections of the sidebar, each a list of pages. A page is cut
# from one or more sections of the Markdown files (by heading); a page made
# of one section drops that heading, its title stands for it.
PAGES = [
    ("Getting started", [
        ("introduction", "Introduction", [("README.md", PRE), ("README.md", "How it works")]),
        ("install", "Install", [("README.md", "Install")]),
        ("first-drawing", "Your first drawing", [
            ("docs/kaku.md", PRE), ("docs/kaku.md", "Example"),
            ("README.md", "Drawing with .kaku", {"skip": ["Checking a drawing"]})]),
        ("command-line", "Command line", [("README.md", "Usage")]),
    ]),
    ("The format", [
        ("lines-and-shapes", "Lines and shapes", [("docs/kaku.md", "Lines")]),
        ("components", "Components", [("docs/kaku.md", "Components")]),
        ("layouts", "Layouts", [("docs/kaku.md", "Layouts")]),
        ("variants", "Variants", [("docs/kaku.md", "Variants")]),
        ("design-tokens", "Design tokens", [("docs/kaku.md", "Design tokens")]),
        ("colours-and-options", "Colours and options", [
            ("docs/kaku.md", "Colours"), ("docs/kaku.md", "Options"),
            ("docs/kaku.md", "Styles, pages, file")]),
        ("imports", "Imports", [("docs/kaku.md", "Imports")]),
        ("notes-and-interactions", "Notes, flows and Play", [("docs/kaku.md", "Notes and interactions")]),
    ]),
    ("Checking", [
        ("lint", "Lint and check", [("docs/kaku.md", "What lint checks")]),
        ("describe", "Describe, stats and diff", [("README.md", "Checking a drawing")]),
    ]),
    ("Tools", [
        ("editors", "Editors and previews", [
            ("README.md", "VS Code"), ("README.md", "Any editor: `kaku serve`"),
            ("README.md", "kaku-viewer (macOS)")]),
        ("penpot-and-figma", "Penpot and Figma", [("README.md", "Penpot and Figma")]),
        ("claude-code", "Claude Code", [("README.md", "Claude Code")]),
    ]),
    ("Reference", [
        ("specification", "Specification", [("docs/spec.md", ALL, {"skip": ["Contents"]})]),
        ("fonts", "Fonts", [("README.md", "Fonts")]),
        ("limitations", "Limitations", [("README.md", "Limitations")]),
        ("changelog", "Changelog", [("CHANGELOG.md", ALL)]),
    ]),
]

# Links to a file the docs are cut from, without an anchor, go to this page.
FILE_PAGE = {"README.md": "introduction", "docs/kaku.md": "first-drawing",
             "docs/spec.md": "specification", "CHANGELOG.md": "changelog"}
# Anchors that go somewhere other than a docs page.
SPECIAL = {("README.md", "examples"): "examples/"}

# The gallery. src is rendered with args (and dark, for a Dark twin);
# fallback is the committed image used when kaku isn't available, and
# still one used always (a screenshot of the preview). Each opens in the
# preview on its own page (viewers), on the view -n or -p names.
EXAMPLES = [
    dict(slug="cooking-pot", src="docs/examples/cooking-pot.kaku", args=["-s", "2"],
         tag="Illustration", name="Cooking pot", home=True,
         caption="An illustration: one line per shape, mirror= and repeat=.",
         alt="A flat orange cooking pot with a lid and three wisps of steam",
         fallback="docs/examples/cooking-pot.png"),
    dict(slug="pricing", src="docs/examples/pricing.kaku", args=["-n", "Plans", "-s", "2"],
         tag="Components", name="Pricing",
         caption="A Plan component with a row layout, three copies with their own texts.",
         alt="A plan picker with three cards: Starter, Pro and Business",
         fallback="docs/examples/pricing.png"),
    dict(slug="themes", src="docs/examples/themes.kaku", args=["-s", "2"],
         dark=["--theme", "Dark"], fit="contain", tag="Tokens", name="Themes",
         caption="Colours and radius as tokens; --theme Dark renders the other theme.",
         alt="A notification card: a green tick, Build passed, 214 tests in 38 s",
         fallback="docs/examples/themes-light.png", fallback_dark="docs/examples/themes-dark.png"),
    dict(slug="landing-page", src="claude-plugin/skills/kaku/examples/landing-page.kaku",
         args=["-p", "Desktop"], tag="Screens", name="Landing page", home=True,
         caption="A 12-column desktop page in sections, placed on the grid.",
         alt="A product landing page: navigation, a hero with a screenshot, three features",
         fallback="site/design/assets/landing-page.png"),
    dict(slug="ios-app-screen", src="claude-plugin/skills/kaku/examples/ios-app-screen.kaku",
         args=["-n", "Today", "-s", "2"], tag="Screens", name="iPhone app",
         caption="iOS chrome, list rows and a tab bar from one Tab component.",
         alt="An iPhone screen listing today's events, with a tab bar",
         fallback="site/design/assets/ios-app-screen.png"),
    dict(slug="habits", src="docs/examples/habits/habits.kaku", args=["-p", "App"],
         still="site/design/assets/habits-flows.png", tag="Screens", name="Habits",
         caption="Sign-in and a daily check-in with their note and on lines: turn on Flows, then Play.",
         alt="Eight phone screens of a habit tracker, joined by the arrows of their flows",
         fallback="site/design/assets/habits-flows.png"),
    dict(slug="oddclay", src="docs/examples/oddclay/oddclay.kaku", args=["-p", "Desktop", "-n", "Home", "-s", "0.6"],
         tag="Screens", name="Oddclay shop",
         caption="A shop's sign-up, search, cart and checkout on desktop and phone, Light and Dark, with its flows.",
         alt="The home page of Oddclay, a pottery shop",
         fallback="site/design/assets/oddclay-home.png"),
    dict(slug="product-list", src="claude-plugin/skills/kaku/examples/product-list.kaku",
         args=["-n", "Products"], tag="Screens", name="Product list",
         caption="One product list component with two variants, View=Grid and View=List.",
         alt="A shop page with a grid of products",
         fallback="site/design/assets/product-list.png"),
    dict(slug="design-system", src="claude-plugin/skills/kaku/examples/design-system.kaku",
         args=["-n", "Foundations"], tag="Design systems", name="Design system",
         caption="Token layers, Light and Dark, a button and an input with their states.",
         alt="A design system sheet: colours, type scale and buttons",
         fallback="site/design/assets/design-system.png"),
    dict(slug="brand-sheet", src="claude-plugin/skills/kaku/examples/brand-sheet.kaku",
         args=["-n", "Brand sheet"], tag="Brand", name="Brand sheet", home=True,
         caption="Logo components, palette, type and applications, on one page.",
         alt="A brand sheet for Fernhill: logos, palette, typefaces and applications",
         fallback="site/design/assets/brand-sheet.png"),
    dict(slug="kaku-icon", src="docs/logo/kaku-icon.kaku", args=["-s", "2"], fit="contain",
         tag="Icons", name="The kaku icon",
         caption="A shell prompt whose cursor is a brush stroke: two paths.",
         alt="The kaku icon: a white prompt sign and a red brush-stroke cursor on black",
         fallback="docs/logo/kaku-icon-512.png"),
]

KAKU_KEYWORDS = set(
    "board component group rect ellipse circle poly line path text image use variant "
    "tokens theme style palette page file import note on when".split())
TOKEN_TYPES = set(
    "color spacing radius sizing dimension number opacity typography font-family "
    "font-weight font-size letter-spacing border-width rotation".split())


def esc(s):
    return html.escape(s, quote=False)


def attr(s):
    return html.escape(s, quote=True)


def fail(msg):
    sys.exit(f"site/build.py: {msg}")


# ---- Tokens ---------------------------------------------------------------

def tokens_css():
    """system.kaku's token sets as CSS custom properties: Core and Light on
    :root, Dark on [data-theme=dark] and, without a choice, on a dark
    system."""
    sets, current = {}, None
    for line in (SITE / "design" / "system.kaku").read_text().split("\n"):
        m = re.match(r"tokens (\w+)", line)
        if m:
            current = sets.setdefault(m.group(1), [])
            continue
        if current is None or not line.startswith("  "):
            current = None
            continue
        if line.strip().startswith("#"):
            continue
        current.append(shlex.split(line))

    def value(kind, v):
        v = re.sub(r"\{([\w.]+)\}", lambda m: f"var(--{m.group(1).replace('.', '-')})", v)
        if kind in ("spacing", "radius", "sizing", "dimension") and re.fullmatch(r"-?[\d.]+", v):
            return f"{v}px"
        if kind == "font-family" and not v.startswith("var("):
            generic = "monospace" if "Mono" in v else "serif" if "Newsreader" in v else "sans-serif"
            return f'"{v}", {generic}'
        return v

    def decls(rows):
        out = []
        for kind, name, *pairs in rows:
            var = name.replace(".", "-")
            for pair in pairs:
                k, v = pair.split("=", 1)
                if kind == "typography":
                    unit = "px" if k in ("size", "ls") else ""
                    v = value(kind, v)
                    out.append(f"  --{var}-{k}: {v}{unit if not v.startswith('var(') else ''};")
                else:
                    out.append(f"  --{var}-{k}: {value(kind, v)};")
        return "\n".join(out)

    typos = [r[1] for r in sets.get("Core", []) if r[0] == "typography"]
    classes = "\n".join(
        f".t-{t.split('.', 1)[1]} {{ font-family: var(--{t.replace('.', '-')}-font); "
        f"font-size: var(--{t.replace('.', '-')}-size); font-weight: var(--{t.replace('.', '-')}-weight); "
        f"line-height: var(--{t.replace('.', '-')}-lh); letter-spacing: var(--{t.replace('.', '-')}-ls, normal); "
        f"text-transform: var(--{t.replace('.', '-')}-case, none); }}"
        for t in typos)
    dark = decls(sets["Dark"])
    return f"""/* Generated by site/build.py from site/design/system.kaku: do not edit. */
:root {{
{decls(sets["Core"])}
{decls(sets["Light"])}
}}
:root[data-theme="dark"] {{
{dark}
  color-scheme: dark;
}}
@media (prefers-color-scheme: dark) {{
  :root:not([data-theme="light"]) {{
{dark}
    color-scheme: dark;
  }}
}}
{classes}
"""


# ---- Code -----------------------------------------------------------------

def span(cls, s):
    return f'<span class="{cls}">{esc(s)}</span>'


def hl_kaku(line):
    s = line.lstrip()
    ind = line[: len(line) - len(s)]
    if s.startswith("#") or s.startswith("//"):
        return esc(ind) + span("tm", s)
    out, first = [], True
    for m in re.finditer(r'"(?:[^"\\]|\\.)*"?|[^\s"]+|\s+', s):
        x = m.group(0)
        if x.isspace():
            out.append(x)
            continue
        if x.startswith('"'):
            out.append(span("ts", x))
        elif first and (x in KAKU_KEYWORDS or x in TOKEN_TYPES):
            out.append(span("tk", x))
        else:
            out.append(esc(x))
        first = False
    return esc(ind) + "".join(out)


def hl_sh(line):
    out, i, n = [], 0, len(line)
    while i < n:
        c = line[i]
        if c == "#" and (i == 0 or line[i - 1].isspace()):
            out.append(span("tm", line[i:]))
            break
        if c in "\"'":
            j = line.find(c, i + 1)
            j = n if j < 0 else j + 1
            out.append(span("ts", line[i:j]))
            i = j
            continue
        j = i
        while j < n and line[j] not in "\"'" and not (line[j] == "#" and (j == 0 or line[j - 1].isspace())):
            j += 1
        out.append(esc(line[i:j]))
        i = j
    return "".join(out)


def hl_console(line):
    if line.startswith("$ "):
        return span("tm", "$") + " " + hl_sh(line[2:])
    if re.search(r": (warning|error):", line):
        return span("tk", line)
    return esc(line)


def code_kind(lang, lines):
    if lang in ("sh", "shell", "bash", "zsh"):
        return "sh"
    if lang:
        return lang
    body = [l for l in lines if l.strip()]
    if any(l.startswith("$ ") for l in body):
        return "console"
    if sum(l.rstrip().endswith(";") for l in body) > len(body) * 0.3:
        return "plain"  # the grammar, in EBNF
    if any((l.split() or [""])[0] in KAKU_KEYWORDS for l in body if not l.lstrip().startswith("#")):
        return "kaku"
    return "plain"


def highlight(kind, lines):
    f = {"kaku": hl_kaku, "sh": hl_sh, "console": hl_console}.get(kind, esc)
    return "\n".join(f'<span class="l">{f(l)}</span>' for l in lines)


def code_window(lang, text):
    lines = text.split("\n")
    kind = code_kind(lang, lines)
    label = {"kaku": "drawing.kaku", "sh": "shell", "console": "terminal"}.get(kind, "")
    numbered = kind == "kaku" and len(lines) > 3
    return (f'<div class="window{" numbered" if numbered else ""}">'
            f'<div class="bar"><span class="file">{label}</span>'
            f'<button class="copy" type="button">Copy</button></div>'
            f'<pre><code>{highlight(kind, lines)}</code></pre></div>')


# ---- Markdown ---------------------------------------------------------------

def slug(text):
    """GitHub's heading anchors."""
    t = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", text)
    t = t.replace("`", "").replace("*", "").lower()
    t = re.sub(r"[^\w\- ]", "", t)
    return t.replace(" ", "-")


class Slugger:
    def __init__(self):
        self.seen = {}

    def __call__(self, text):
        s = slug(text)
        n = self.seen.get(s, 0)
        self.seen[s] = n + 1
        return s if n == 0 else f"{s}-{n}"


LIST = re.compile(r"^(\s*)([-*+]|\d+[.)]) +")
HEADING = re.compile(r"^(#{1,6}) +(.*?)\s*$")


def indent(line):
    return len(line) - len(line.lstrip(" "))


class Markdown:
    def __init__(self, link):
        self.link = link  # url -> url
        self.slugger = Slugger()
        self.heads = []  # (level, inline html, id)

    def starts_block(self, line):
        return bool(line.startswith("```") or HEADING.match(line) or LIST.match(line)
                    or line.startswith("|") or line.startswith(">"))

    def blocks(self, lines):
        out, i, n = [], 0, len(lines)
        while i < n:
            line = lines[i]
            if not line.strip():
                i += 1
                continue
            m = re.match(r"^```(\S*)", line)
            if m:
                j = i + 1
                while j < n and not lines[j].startswith("```"):
                    j += 1
                out.append(code_window(m.group(1), "\n".join(lines[i + 1:j])))
                i = j + 1
                continue
            m = HEADING.match(line)
            if m:
                out.append(self.heading(len(m.group(1)), m.group(2)))
                i += 1
                continue
            if line.startswith("|") and i + 1 < n and re.match(r"^\|?\s*:?-{3,}", lines[i + 1]):
                j = i
                while j < n and lines[j].startswith("|"):
                    j += 1
                out.append(self.table(lines[i:j]))
                i = j
                continue
            if LIST.match(line):
                j = self.list_end(lines, i)
                out.append(self.list(lines[i:j]))
                i = j
                continue
            if re.match(r"^<[a-zA-Z/!]", line):
                j = i
                while j < n and lines[j].strip():
                    j += 1
                out.append("\n".join(lines[i:j]))
                i = j
                continue
            if re.match(r"^(-{3,}|\*{3,})\s*$", line):
                out.append("<hr>")
                i += 1
                continue
            if line.startswith(">"):
                j = i
                while j < n and lines[j].startswith(">"):
                    j += 1
                inner = [re.sub(r"^> ?", "", x) for x in lines[i:j]]
                out.append(f'<blockquote class="callout">{self.blocks(inner)}</blockquote>')
                i = j
                continue
            j = i + 1
            while j < n and lines[j].strip() and not self.starts_block(lines[j]):
                j += 1
            out.append("<p>" + self.inline(" ".join(x.strip() for x in lines[i:j])) + "</p>")
            i = j
        return "\n".join(out)

    def heading(self, level, text):
        hid = self.slugger(text)
        inner = self.inline(text)
        self.heads.append((level, inner, hid))
        return (f'<h{level} id="{hid}">{inner}'
                f'<a class="anchor" href="#{hid}" aria-label="Link to this section">#</a></h{level}>')

    def list_end(self, lines, i):
        base, n, j = indent(lines[i]), len(lines), i + 1
        while j < n:
            line = lines[j]
            if not line.strip():
                k = j
                while k < n and not lines[k].strip():
                    k += 1
                if k < n and (indent(lines[k]) > base or (LIST.match(lines[k]) and indent(lines[k]) == base)):
                    j = k
                    continue
                break
            if indent(line) > base or LIST.match(line) or not self.starts_block(line):
                j += 1
                continue
            break
        return j

    def list(self, lines):
        base = indent(lines[0])
        m = LIST.match(lines[0])
        ordered = m.group(2)[0].isdigit()
        items, tight = [], True
        for line in lines:
            m = LIST.match(line)
            if m and indent(line) == base:
                items.append([line[m.end():]])
                width = m.end()
                continue
            items[-1].append(line[min(indent(line), width):] if line.strip() else "")
        for it in items:
            while it and not it[-1].strip():
                it.pop()
            if any(not x.strip() for x in it):
                tight = False
        if any(not l.strip() for l in lines):
            tight = False
        html_items = []
        for it in items:
            body = self.blocks(it)
            if tight:
                body = body.replace("<p>", "").replace("</p>", "")
            html_items.append(f"<li>{body}</li>")
        tag = "ol" if ordered else "ul"
        start = int(re.match(r"\s*(\d+)", lines[0]).group(1)) if ordered else 1
        start_attr = f' start="{start}"' if ordered and start != 1 else ""
        return f"<{tag}{start_attr}>" + "\n".join(html_items) + f"</{tag}>"

    def table(self, rows):
        def cells(r):
            r = r.strip()
            if r.startswith("|"):
                r = r[1:]
            if r.endswith("|") and not r.endswith("\\|"):
                r = r[:-1]
            return [c.strip().replace("\\|", "|") for c in re.split(r"(?<!\\)\|", r)]

        head = cells(rows[0])
        body = [cells(r) for r in rows[2:]]
        th = "".join(f"<th>{self.inline(c)}</th>" for c in head)
        trs = "".join("<tr>" + "".join(f"<td>{self.inline(c)}</td>" for c in r) + "</tr>" for r in body)
        return f'<div class="table"><table><thead><tr>{th}</tr></thead><tbody>{trs}</tbody></table></div>'

    def inline(self, t):
        keep = []

        def stash(s):
            keep.append(s)
            return f"\x00{len(keep) - 1}\x00"

        def code(m):
            c = m.group(2)
            if c.startswith(" ") and c.endswith(" ") and c.strip():
                c = c[1:-1]
            return stash(f"<code>{esc(c)}</code>")

        t = re.sub(r"(`+)(.+?)\1", code, t)
        t = re.sub(r"\\([\\`*_{}\[\]()#+\-.!|<>~])", lambda m: stash(esc(m.group(1))), t)
        t = esc(t)
        t = re.sub(r"!\[([^\]]*)\]\(([^)\s]+)\)", lambda m: stash(
            f'<img src="{attr(self.link(html.unescape(m.group(2))))}" alt="{attr(m.group(1))}">'), t)
        t = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", lambda m: stash(
            f'<a href="{attr(self.link(html.unescape(m.group(2))))}">{m.group(1)}</a>'), t)
        t = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", t)
        t = re.sub(r"(?<![\w*])\*(?![\s*])(.+?)(?<![\s*])\*(?![\w*])", r"<em>\1</em>", t)
        while "\x00" in t:
            t = re.sub(r"\x00(\d+)\x00", lambda m: keep[int(m.group(1))], t)
        return t


# ---- Sources ----------------------------------------------------------------

def headings(lines):
    """(index, level, title) of the headings outside code fences."""
    out, fence = [], False
    for i, line in enumerate(lines):
        if line.startswith("```"):
            fence = not fence
            continue
        m = None if fence else HEADING.match(line)
        if m:
            out.append((i, len(m.group(1)), m.group(2)))
    return out


class Source:
    """A Markdown file the docs are cut from, its lines and their anchors."""

    def __init__(self, rel):
        self.rel = rel
        self.lines = (ROOT / rel).read_text().split("\n")
        self.heads = headings(self.lines)
        slugger = Slugger()
        self.anchor = {i: slugger(t) for i, _, t in self.heads}
        h1 = [i for i, lvl, _ in self.heads if lvl == 1]
        self.start = h1[0] + 1 if h1 else 0

    def span(self, title):
        for n, (i, lvl, t) in enumerate(self.heads):
            if t == title:
                end = next((j for j, l2, _ in self.heads[n + 1:] if l2 <= lvl), len(self.lines))
                return i, end, lvl
        fail(f"{self.rel} has no section '{title}' (named in PAGES)")

    def preamble(self):
        end = next((i for i, _, _ in self.heads if i >= self.start), len(self.lines))
        return self.start, end

    def link(self, target):
        """A link in this file, as repo:path#anchor (external ones unchanged)."""
        if re.match(r"^[a-z]+:", target):
            return target
        path, _, frag = target.partition("#")
        if path:
            base = (ROOT / self.rel).parent
            path = (base / path).resolve().relative_to(ROOT).as_posix() + ("/" if path.endswith("/") else "")
        else:
            path = self.rel
        return f"repo:{path}" + (f"#{frag}" if frag else "")


SOURCES = {}


def source(rel):
    if rel not in SOURCES:
        SOURCES[rel] = Source(rel)
    return SOURCES[rel]


def assemble(parts):
    """A page's Markdown, and for each of its lines the source line it came
    from. Headings move to h2 for the page's top sections."""
    chunks = []  # (source, [line indices], level shift, drop first line)
    single = len(parts) == 1 and parts[0][1] not in (PRE, ALL)
    for part in parts:
        rel, what = part[0], part[1]
        opts = part[2] if len(part) > 2 else {}
        src = source(rel)
        if what is PRE:
            a, b = src.preamble()
            idx, shift = list(range(a, b)), 0
        elif what == ALL:
            idx, shift = list(range(src.start, len(src.lines))), 0
        else:
            a, b, lvl = src.span(what)
            idx = list(range(a + 1, b)) if single else list(range(a, b))
            shift = 2 - (lvl + 1) if single else 2 - lvl
        for title in opts.get("skip", []):
            a, b, _ = src.span(title)
            idx = [i for i in idx if not a <= i < b]
        chunks.append((src, idx, shift))
    out = []  # (source, index, text)
    for src, idx, shift in chunks:
        fence = False
        for i in idx:
            line = src.lines[i]
            if line.startswith("```"):
                fence = not fence
            elif not fence:
                m = HEADING.match(line)
                if m:
                    level = max(2, min(6, len(m.group(1)) + shift))
                    line = "#" * level + " " + m.group(2)
                line = re.sub(r"(?<!!)\]\(([^)\s]+)\)", lambda m: "](" + src.link(m.group(1)) + ")", line)
            out.append((src, i, line))
        out.append((None, None, ""))
    return out


# ---- Pages ------------------------------------------------------------------

class Site:
    def __init__(self, out, kaku, render):
        self.out = out
        self.kaku = kaku
        self.render = render
        self.viewable = set()
        self.version = re.search(r'^version\s*=\s*"([^"]+)"', (ROOT / "Cargo.toml").read_text(), re.M).group(1)
        self.pages = []  # dicts: slug, title, section, lines
        for section, pages in PAGES:
            for slug_, title, parts in pages:
                self.pages.append(dict(slug=slug_, title=title, section=section, lines=assemble(parts), parts=parts,
                                       sources=list(dict.fromkeys(p[0] for p in parts))))
        # Where each source heading ended up: (file, anchor) -> (page, id).
        self.anchors = {}
        for page in self.pages:
            slugger, fence = Slugger(), False
            for src, i, line in page["lines"]:
                if line.startswith("```"):
                    fence = not fence
                    continue
                m = None if fence else HEADING.match(line)
                if m and src is not None:
                    self.anchors[(src.rel, src.anchor[i])] = (page["slug"], slugger(m.group(2)))
            # The heading a single-section page dropped: the page itself.
            for part in page["parts"]:
                if part[1] not in (PRE, ALL):
                    src = source(part[0])
                    self.anchors.setdefault((src.rel, src.anchor[src.span(part[1])[0]]), (page["slug"], None))

    # -- links

    def resolve(self, url, page_slug, root):
        if url.startswith(HOME):  # a link to this site
            return root + url[len(HOME):]
        if not url.startswith("repo:"):
            return url
        path, _, frag = url[5:].partition("#")
        if path.startswith("site/film/"):
            return f"{root}assets/film/{path[len('site/film/'):]}"
        if path in FILE_PAGE:
            if not frag:
                return self.page_url(FILE_PAGE[path], None, page_slug, root)
            if (path, frag) in SPECIAL:
                return root + SPECIAL[(path, frag)]
            if (path, frag) in self.anchors:
                target, hid = self.anchors[(path, frag)]
                return self.page_url(target, hid, page_slug, root)
            return f"{REPO}/blob/master/{path}#{frag}"
        kind = "tree" if path.endswith("/") or (ROOT / path).is_dir() else "blob"
        return f"{REPO}/{kind}/master/{path.rstrip('/')}" + (f"#{frag}" if frag else "")

    def page_url(self, target, hid, current, root):
        if target == current:
            return f"#{hid}" if hid else "#"
        return f"{root}docs/{target}/" + (f"#{hid}" if hid else "")

    # -- shared parts

    def head(self, title, desc, root):
        return f"""<!doctype html>
<html lang="en" data-root="{root}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{esc(title)}</title>
<meta name="description" content="{attr(desc)}">
<meta property="og:title" content="{attr(title)}">
<meta property="og:description" content="{attr(desc)}">
<meta property="og:image" content="{URL}assets/kaku-icon-512.png">
<meta name="theme-color" content="#FBF7EF" media="(prefers-color-scheme: light)">
<meta name="theme-color" content="#101013" media="(prefers-color-scheme: dark)">
<link rel="icon" href="{root}assets/kaku-icon-32.png" sizes="32x32">
<link rel="apple-touch-icon" href="{root}assets/kaku-icon-180.png">
<script>try{{var t=localStorage.getItem("kaku-theme");if(t)document.documentElement.dataset.theme=t}}catch(e){{}}</script>
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Instrument+Sans:wght@400;500;600&amp;family=JetBrains+Mono:wght@400;500&amp;family=Newsreader:wght@500;600&amp;display=swap">
<link rel="stylesheet" href="{root}assets/tokens.css">
<link rel="stylesheet" href="{root}assets/style.css">
<script src="{root}assets/site.js" defer></script>
</head>
"""

    def logo(self, root):
        return (f'<a class="logo" href="{root}" aria-label="kaku, home">'
                f'<img src="{root}assets/kaku-icon-64.png" width="30" height="30" alt="">'
                f'<span>kaku</span></a>')

    def nav(self, root, active):
        links = [("Docs", "docs/introduction/"), ("Format", "docs/lines-and-shapes/"),
                 ("Examples", "examples/"), ("Tools", "docs/editors/"), ("Changelog", "docs/changelog/")]
        items = "".join(
            f'<a href="{root}{href}"{" aria-current=\"page\"" if name == active else ""}>{name}</a>'
            for name, href in links)
        return f"""<header class="nav">
<div class="wrap nav-in">
<div class="nav-left">{self.logo(root)}<nav class="nav-links" aria-label="Main">{items}</nav></div>
<div class="nav-right">
<button class="search-btn" type="button" data-search aria-label="Search the docs">{ICON_SEARCH}<span>Search the docs</span><kbd>⌘K</kbd></button>
<a class="badge" href="{root}docs/changelog/">v{self.version}</a>
<a class="btn btn-secondary btn-small nav-github" href="{REPO}">GitHub</a>
<button class="icon-btn theme-toggle" type="button" aria-label="Switch between light and dark">{ICON_THEME}</button>
<button class="icon-btn menu-btn" type="button" aria-label="Menu" aria-expanded="false" aria-controls="menu">{ICON_MENU}</button>
</div>
</div>
<div class="menu-panel" id="menu" hidden>
<nav class="wrap" aria-label="Main">{items}<a href="{REPO}">GitHub</a>
<button class="search-btn" type="button" data-search>{ICON_SEARCH}<span>Search the docs</span></button></nav>
</div>
</header>
"""

    def footer(self, root):
        def col(head, links):
            return (f'<div><p class="eyebrow eyebrow-muted">{head}</p>'
                    + "".join(f'<a href="{href}">{name}</a>' for name, href in links) + "</div>")

        return f"""<footer class="footer">
<div class="wrap">
<div class="foot-top">
<div class="foot-brand">{self.logo(root)}<p>A text format for drawings, and the tool that draws them.</p></div>
<div class="foot-cols">
{col("Docs", [("Getting started", root + "docs/introduction/"), ("The .kaku format", root + "docs/lines-and-shapes/"), ("Specification", root + "docs/specification/"), ("Command line", root + "docs/command-line/")])}
{col("Tools", [("VS Code", root + "docs/editors/#vs-code"), ("Penpot and Figma", root + "docs/penpot-and-figma/"), ("Claude Code", root + "docs/claude-code/"), ("kaku-viewer", root + "docs/editors/#kaku-viewer-macos")])}
{col("Project", [("GitHub", REPO), ("All releases", REPO + "/releases"), ("Changelog", root + "docs/changelog/"), ("Contributing", REPO + "/blob/master/CONTRIBUTING.md")])}
</div>
</div>
<div class="foot-bottom"><p>MIT licensed. kaku {self.version}.</p><p>This site was designed in <a href="{REPO}/tree/master/site/design">.kaku files</a>.</p></div>
</div>
</footer>
<dialog class="search" id="search" aria-label="Search the docs">
<div class="search-box">{ICON_SEARCH}<input type="search" placeholder="Search the docs" aria-label="Search the docs" autocomplete="off" spellcheck="false"><kbd>Esc</kbd></div>
<ul class="search-results" role="listbox"></ul>
</dialog>
"""

    def document(self, title, desc, root, active, body, cls=""):
        return (self.head(title, desc, root) + f'<body class="{cls}">\n<a class="skip" href="#main">Skip to the content</a>\n'
                + self.nav(root, active) + body + self.footer(root) + "</body>\n</html>\n")

    # -- docs

    def docs(self):
        index = []
        flat = self.pages
        for n, page in enumerate(flat):
            root = "../../"
            md = Markdown(lambda u, s=page["slug"]: self.resolve(u, s, root))
            text = "\n".join(line for _, _, line in page["lines"])
            content = md.blocks(text.split("\n"))
            first = re.match(r"<p>(.*?)</p>", content, re.S)
            # The opening paragraph is the lead, unless it introduces what follows.
            if (first and len(re.sub(r"<[^>]+>", "", first.group(1))) < 420
                    and not first.group(1).rstrip().endswith(":") and not first.group(1).startswith("<code>")):
                content = '<p class="lead">' + content[3:]
            heads = [h for h in md.heads if h[0] == 2]
            if len([h for h in md.heads if h[0] in (2, 3)]) <= 14:
                heads = [h for h in md.heads if h[0] in (2, 3)]
            toc = "".join(
                f'<li class="toc-{lvl}"><a href="#{hid}">{re.sub(r"<a class=.anchor.*", "", inner)}</a></li>'
                for lvl, inner, hid in heads)
            side = []
            for section, pages in PAGES:
                items = "".join(
                    f'<li><a href="{root}docs/{s}/"{" aria-current=\"page\"" if s == page["slug"] else ""}>{t}</a></li>'
                    for s, t, _ in pages)
                side.append(f'<div class="side-group"><p class="eyebrow eyebrow-muted">{section}</p><ul>{items}</ul></div>')
            prev = flat[n - 1] if n > 0 else None
            nxt = flat[n + 1] if n + 1 < len(flat) else None
            pager = '<nav class="pager" aria-label="Previous and next">'
            pager += (f'<a class="pager-prev" href="{root}docs/{prev["slug"]}/"><span>← Previous</span><strong>{prev["title"]}</strong></a>'
                      if prev else "<span></span>")
            pager += (f'<a class="pager-next" href="{root}docs/{nxt["slug"]}/"><span>Next →</span><strong>{nxt["title"]}</strong></a>'
                      if nxt else "<span></span>")
            pager += "</nav>"
            changed = last_changed(page["sources"])
            edit = f'{REPO}/edit/master/{page["sources"][0]}'
            crumb = f'{page["section"]} <span aria-hidden="true">/</span> {page["title"]}'
            active = {"The format": "Format", "Tools": "Tools"}.get(page["section"], "Docs")
            if page["slug"] == "changelog":
                active = "Changelog"
            body = f"""<div class="docs-bar"><button class="docs-menu" type="button" aria-expanded="false" aria-controls="sidebar" aria-label="All pages">{ICON_MENU_SMALL}</button><span>{crumb}</span></div>
<main id="main" class="wrap docs">
<aside class="sidebar" id="sidebar" aria-label="Docs">{"".join(side)}</aside>
<article class="article">
<header class="doc-head"><p class="crumb">{crumb}</p><h1>{page["title"]}</h1></header>
{content}
{pager}
<div class="doc-foot"><a href="{edit}">Edit this page on GitHub</a>{f"<span>Last changed {changed}</span>" if changed else ""}</div>
</article>
<aside class="toc" aria-label="On this page">{f'<p class="eyebrow eyebrow-muted">On this page</p><ul>{toc}</ul>' if toc else ""}<a class="toc-md" href="index.md">View as Markdown</a></aside>
</main>
<div class="scrim" hidden></div>
"""
            lead = re.sub(r"<[^>]+>", "", first.group(1)) if first else page["title"]
            desc = html.unescape(re.sub(r"\s+", " ", lead))[:200]
            doc = self.document(f'{page["title"]} · kaku', desc, root, active, body, "docs-page")
            target = self.out / "docs" / page["slug"]
            target.mkdir(parents=True, exist_ok=True)
            (target / "index.html").write_text(doc)
            (target / "index.md").write_text(f'# {page["title"]}\n\n' + text.strip() + "\n")
            index.extend(search_entries(page, content))
        return index

    # -- examples

    def images(self):
        """Render the gallery; returns slug -> (light file, dark file or None)."""
        out = self.out / "examples" / "img"
        out.mkdir(parents=True, exist_ok=True)
        done = {}
        for ex in EXAMPLES:
            files = []
            for theme, extra, fallback in (("", [], ex["fallback"]),
                                           ("-dark", ex.get("dark"), ex.get("fallback_dark"))):
                if extra is None:
                    files.append(None)
                    continue
                name = f'{ex["slug"]}{theme}.webp'
                if ex.get("still") and not theme:
                    # A picture of the preview: no render shows its flows.
                    name = f'{ex["slug"]}.png'
                    shutil.copy(ROOT / ex["still"], out / name)
                elif self.render:
                    cmd = [self.kaku, str(ROOT / ex["src"]), *ex["args"], *extra,
                           "--preview=1400", "-e", str(out / name)]
                    r = subprocess.run(cmd, capture_output=True, text=True)
                    if r.returncode != 0:
                        fail(f"rendering {ex['src']} failed:\n{r.stderr}")
                else:
                    name = f'{ex["slug"]}{theme}.png'
                    shutil.copy(ROOT / fallback, out / name)
                files.append(name)
            done[ex["slug"]] = files
            print(f"  {ex['slug']}: {', '.join(f for f in files if f)}")
        return done

    def viewers(self):
        """A page for each example with the preview of VS Code and kaku serve.

        The preview asks its host for renders, lists and lint's findings;
        on the website there is no kaku to ask, so this runs kaku serve on
        each drawing, asks it everything the page could (each page and
        board, in each theme), and writes the answers as files, which
        host.js reads instead (its config's `data`). Returns the slugs
        with a page; without rendering, none, and the cards link to the
        source."""
        if not self.render:
            return set()
        web = ROOT / "src" / "serve" / "web"
        assets = self.out / "assets" / "preview"
        assets.mkdir(parents=True)
        for f in ("preview.css", "host.css", "host.js", "layers.js", "viewport.js", "tokens.js", "preview.js"):
            shutil.copy(web / f, assets / f)
        shutil.copy(SITE / "src" / "viewer.css", assets / "viewer.css")
        body = (web / "preview.html").read_text()
        for ex in EXAMPLES:
            folder = self.out / "examples" / ex["slug"]
            data = folder / "data"
            data.mkdir(parents=True)
            index, size = self.snapshot(ex, data)
            config = {"file": Path(ex["src"]).name, "path": f"site:{ex['slug']}", "data": "data/",
                      "source": f"{REPO}/blob/master/{ex['src']}", "kaku": True, "saves": False}
            start = self.start_target(ex, index.pop("targets"))
            if start:
                config["target"] = start
            (data / "index.json").write_text(json.dumps(index, separators=(",", ":")))
            config = json.dumps(config).replace("<", "\\u003c")
            root = "../../"
            (folder / "index.html").write_text(f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{esc(ex["name"])} · kaku examples</title>
<meta name="description" content="{attr(ex["caption"])}">
<link rel="icon" href="{root}assets/kaku-icon-32.png" sizes="32x32">
<link rel="stylesheet" href="{root}assets/preview/preview.css">
<link rel="stylesheet" href="{root}assets/preview/host.css">
<link rel="stylesheet" href="{root}assets/preview/viewer.css">
<script id="kaku-config" type="application/json">{config}</script>
</head>
<body>
<nav class="site-strip" aria-label="kaku">
<a class="site-back" href="../">← Examples</a>
<span class="site-name">{esc(ex["name"])}</span>
<span class="site-caption">{esc(ex["caption"])}</span>
<a class="site-source" href="{REPO}/blob/master/{ex["src"]}">{esc(Path(ex["src"]).name)} on GitHub</a>
</nav>
{body}<script src="{root}assets/preview/host.js"></script>
<script src="{root}assets/preview/layers.js"></script>
<script src="{root}assets/preview/viewport.js"></script>
<script src="{root}assets/preview/tokens.js"></script>
<script src="{root}assets/preview/preview.js"></script>
</body>
</html>
""")
            print(f"  {ex['slug']}: viewer, {size // 1024} KB")
        return {ex["slug"] for ex in EXAMPLES}

    def snapshot(self, ex, data):
        """Ask kaku serve about `ex` and write its answers into `data`."""
        with socket.socket() as so:
            so.bind(("127.0.0.1", 0))
            port = so.getsockname()[1]
        proc = subprocess.Popen([self.kaku, "serve", str(ROOT / ex["src"]), "--port", str(port), "--no-open"],
                                stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
        files, size = {}, 0

        def ask(path, **params):
            q = urllib.parse.urlencode({k: v for k, v in params.items() if v})
            with urllib.request.urlopen(f"http://127.0.0.1:{port}{path}" + (f"?{q}" if q else ""), timeout=120) as r:
                return r.read()

        def keep(body):
            # Named by content: the first page and the default theme are
            # also asked for by name, and are written once.
            nonlocal size
            name = hashlib.sha1(body).hexdigest()[:16] + ".json"
            if name not in files:
                (data / name).write_bytes(body)
                files[name] = True
                size += len(body)
            return name

        try:
            for _ in range(100):
                try:
                    lists = ask("/api/lists")
                    break
                except OSError:
                    if proc.poll() is not None:
                        fail(f"kaku serve {ex['src']} stopped:\n{proc.stderr.read()}")
                    time.sleep(0.1)
            else:
                fail(f"kaku serve {ex['src']} didn't answer")
            listed = json.loads(lists)
            if not listed.get("targets"):
                fail(f"{ex['src']} doesn't compile")
            themes = [""] + (listed.get("themes") or [])
            index = {"lists": keep(lists), "lint": {}, "tokens": {}, "render": {}, "targets": listed["targets"]}
            for theme in themes:
                index["lint"][theme] = keep(ask("/api/lint", theme=theme))
                # The Tokens drawer, read-only: only for drawings with tokens.
                tokens = ask("/api/tokens", theme=theme)
                if json.loads(tokens).get("tokens"):
                    index["tokens"][theme] = keep(tokens)
                for t in [""] + [t["id"] for t in listed["targets"]]:
                    body = ask("/api/render", target=t, theme=theme)
                    if not json.loads(body).get("ok"):
                        fail(f"kaku serve couldn't render {ex['src']} ({t or 'first page'}, {theme or 'default theme'})")
                    index["render"][f"{t}|{theme}"] = keep(body)
        finally:
            proc.terminate()
            proc.wait()
        return index, size

    @staticmethod
    def start_target(ex, targets):
        """The id of the view the gallery's image is of (its -n or -p), if any."""
        args = ex["args"]
        for flag, kinds in (("-n", ("board", "page")), ("-p", ("page",))):
            if flag in args:
                name = args[args.index(flag) + 1]
                for t in targets:
                    if t["kind"] in kinds and t["name"] == name:
                        return t["id"]
        return None

    def card(self, ex, root, imgs):
        light, dark = imgs[ex["slug"]]
        fit = ex.get("fit", "cover")
        src = f"{root}examples/img/"
        art = f'<img src="{src}{light}" alt="{attr(ex["alt"])}" loading="lazy"{" class=\"only-light\"" if dark else ""}>'
        if dark:
            art += f'<img src="{src}{dark}" alt="{attr(ex["alt"])}, dark theme" loading="lazy" class="only-dark">'
        href = f"{root}examples/{ex['slug']}/" if ex["slug"] in self.viewable else f"{REPO}/blob/master/{ex['src']}"
        return (f'<a class="card example" href="{href}" data-tag="{attr(ex["tag"])}">'
                f'<div class="frame fit-{fit}">{art}</div>'
                f'<div class="meta"><p class="eyebrow eyebrow-muted">{esc(ex["tag"])}</p>'
                f'<p class="name">{esc(ex["name"])}</p><p class="caption">{esc(ex["caption"])}</p></div></a>')

    def examples(self, imgs):
        root = "../"
        tags = list(dict.fromkeys(ex["tag"] for ex in EXAMPLES))
        chips = '<button class="chip" type="button" aria-pressed="true" data-filter="">All</button>' + "".join(
            f'<button class="chip" type="button" aria-pressed="false" data-filter="{attr(t)}">{esc(t)}</button>' for t in tags)
        cards = "\n".join(self.card(ex, root, imgs) for ex in EXAMPLES)
        body = f"""<main id="main" class="gallery-page">
<div class="wrap">
<header class="page-head">
<p class="eyebrow">Examples</p>
<h1 class="h1">Drawn with kaku</h1>
<p class="t-lead page-lead">Every drawing here is a .kaku file in the repository. Open one to see it as the VS Code preview shows it, with its notes and flows to play; change a line, and render it again: <code>kaku drawing.kaku</code>.</p>
</header>
<div class="chips" role="group" aria-label="Show">{chips}</div>
<div class="examples-grid" data-gallery>
{cards}
</div>
</div>
</main>
"""
        doc = self.document("Examples · kaku", "Drawings made with kaku, each a .kaku file in the repository.",
                            root, "Examples", body, "examples-page")
        (self.out / "examples" / "index.html").write_text(doc)

    def home(self, imgs):
        root = ""
        pot = (ROOT / "docs/examples/cooking-pot.kaku").read_text().rstrip("\n").split("\n")
        news = ""
        if self.version in NEWS:
            news = (f'<a class="news" href="docs/changelog/"><span class="news-tag">New</span>'
                    f'<span>{self.version}: {esc(NEWS[self.version])}</span></a>')
        cards = "\n".join(self.card(ex, root, imgs) for ex in EXAMPLES if ex.get("home"))
        light = imgs["cooking-pot"][0]
        t = (SITE / "src" / "home.html").read_text()
        for k, v in {"news": news, "pot_code": highlight("kaku", pot), "pot_lines": str(len(pot)),
                     "pot_img": f"examples/img/{light}", "gallery": cards, "repo": REPO,
                     "habits": "examples/habits/" if "habits" in self.viewable
                     else f"{REPO}/blob/master/docs/examples/habits/habits.kaku",
                     "copy": ICON_COPY}.items():
            t = t.replace("{{" + k + "}}", v)
        doc = self.document("kaku · see it before you build it",
                            "Claude Code draws the screens of your web or mobile app as pictures in the chat; "
                            "once they are right, the .kaku drawing is the spec it builds from.",
                            root, "", t, "home-page")
        (self.out / "index.html").write_text(doc)

    def not_found(self):
        body = f"""<main id="main" class="wrap notfound">
<p class="eyebrow">404</p>
<h1 class="h1">Nothing drawn here</h1>
<p class="t-lead">This page doesn't exist, or it moved. The docs start at <a href="{BASE}docs/introduction/">the introduction</a>.</p>
</main>
"""
        (self.out / "404.html").write_text(self.document("Not found · kaku", "Page not found.", BASE, "", body))

    def build(self):
        if self.out.exists():
            shutil.rmtree(self.out)
        assets = self.out / "assets"
        assets.mkdir(parents=True)
        (assets / "tokens.css").write_text(tokens_css())
        for f in ("style.css", "site.js"):
            shutil.copy(SITE / "src" / f, assets / f)
        for size in (32, 64, 180, 512):
            shutil.copy(ROOT / f"docs/logo/kaku-icon-{size}.png", assets / f"kaku-icon-{size}.png")
        for f in sorted((SITE / "design" / "assets").glob("tabooki-*.png")):
            shutil.copy(f, assets / f.name)
        shutil.copytree(SITE / "film", assets / "film", ignore=shutil.ignore_patterns(".*"))
        (self.out / ".nojekyll").write_text("")
        print("rendering the gallery" + ("" if self.render else " (committed images, --no-render)"))
        imgs = self.images()
        self.viewable = self.viewers()
        index = self.docs()
        self.examples(imgs)
        self.home(imgs)
        self.not_found()
        (self.out / "search.json").write_text(json.dumps(index, ensure_ascii=False, separators=(",", ":")))
        check_links(self.out)
        print(f"wrote {self.out.relative_to(ROOT) if self.out.is_relative_to(ROOT) else self.out}: "
              f"{len(self.pages)} docs pages, {len(EXAMPLES)} examples, {len(index)} search entries")


def last_changed(sources):
    try:
        r = subprocess.run(["git", "log", "-1", "--format=%cs", "--", *sources],
                           capture_output=True, text=True, cwd=ROOT)
        d = datetime.date.fromisoformat(r.stdout.strip())
        return f"{d.day} {d:%B %Y}"
    except (OSError, ValueError):
        return ""


def plain(s):
    s = re.sub(r'<a class="anchor".*?</a>', "", s)
    s = re.sub(r"<[^>]+>", " ", s)
    return re.sub(r"\s+", " ", html.unescape(s)).strip()


def search_entries(page, content):
    url = f'docs/{page["slug"]}/'
    out = []
    parts = re.split(r'(?=<h[23] id=")', content)
    for n, part in enumerate(parts):
        m = re.match(r'<h([23]) id="([^"]+)">(.*?)</h\1>', part, re.S)
        if m:
            title, link, body = plain(m.group(3)), url + "#" + m.group(2), part[m.end():]
        else:
            title, link, body = page["title"], url, part
        text = plain(re.sub(r'<div class="bar">.*?</div>', " ", body))
        if not text and not m:
            continue
        out.append(dict(p=page["title"], s=title if m else "", u=link, x=text[:6000]))
    return out


def check_links(out):
    """Every internal href and src resolves to a file, and every #anchor to
    an id there."""
    ids, errors = {}, []

    def ids_of(f):
        if f not in ids:
            ids[f] = set(re.findall(r'\bid="([^"]+)"', f.read_text())) if f.suffix == ".html" else set()
        return ids[f]

    for f in out.rglob("*.html"):
        if f.name == "404.html":
            continue
        for url in re.findall(r'\b(?:href|src)="([^"]+)"', f.read_text()):
            url = html.unescape(url)
            if re.match(r"^[a-z]+:|^//", url):
                continue
            path, _, frag = url.partition("#")
            target = (f.parent / path).resolve() if path else f
            if path.endswith("/") or target.is_dir():
                target = target / "index.html"
            if not target.exists():
                errors.append(f"{f.relative_to(out)}: {url}: no such file")
            elif frag and frag not in ids_of(target):
                errors.append(f"{f.relative_to(out)}: {url}: no such anchor")
    if errors:
        fail("broken links:\n  " + "\n  ".join(sorted(set(errors))))


ICON_SEARCH = ('<svg class="i-search" width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">'
               '<circle cx="7" cy="7" r="5" fill="none" stroke="currentColor" stroke-width="1.5"/>'
               '<path d="M10.5 10.5 14.5 14.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>')
ICON_THEME = ('<svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">'
              '<circle cx="8" cy="8" r="7" fill="none" stroke="currentColor" stroke-width="1.5"/>'
              '<path d="M8 1a7 7 0 0 1 0 14z" fill="currentColor"/></svg>')
ICON_MENU = ('<svg width="18" height="14" viewBox="0 0 18 14" aria-hidden="true">'
             '<rect y="0" width="18" height="2" rx="1" fill="currentColor"/>'
             '<rect y="6" width="18" height="2" rx="1" fill="currentColor"/>'
             '<rect y="12" width="18" height="2" rx="1" fill="currentColor"/></svg>')
ICON_MENU_SMALL = ('<svg width="16" height="12" viewBox="0 0 16 12" aria-hidden="true">'
                   '<rect y="0" width="16" height="2" rx="1" fill="currentColor"/>'
                   '<rect y="5" width="16" height="2" rx="1" fill="currentColor"/>'
                   '<rect y="10" width="16" height="2" rx="1" fill="currentColor"/></svg>')
ICON_COPY = ('<svg width="32" height="32" viewBox="0 0 32 32" aria-hidden="true">'
             '<rect x="12" y="7" width="11" height="13" rx="2" fill="none" stroke="currentColor" stroke-opacity=".6" stroke-width="1.5"/>'
             '<rect x="9" y="11" width="11" height="13" rx="2" style="fill:var(--color-code-bar)" stroke="currentColor" stroke-width="1.5"/>'
             '<path class="tick" d="M10 16.5l4 4 8-9" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>')


def main():
    global URL, BASE
    ap = argparse.ArgumentParser(description="Build the kaku website.")
    ap.add_argument("--out", default=str(SITE / "dist"), help="output folder (default site/dist)")
    ap.add_argument("--url", default=URL, help="where the site is served (default %(default)s)")
    ap.add_argument("--kaku", help="the kaku to render the gallery with "
                    "(default: target/release/kaku if built, else kaku on PATH)")
    ap.add_argument("--no-render", action="store_true",
                    help="use the committed images instead of rendering the gallery")
    a = ap.parse_args()
    URL = a.url.rstrip("/") + "/"
    BASE = urllib.parse.urlsplit(URL).path
    kaku = a.kaku
    if not kaku:
        built = ROOT / "target" / "release" / "kaku"
        kaku = str(built) if built.exists() else shutil.which("kaku")
    render = not a.no_render
    if render and not kaku:
        print("kaku not found: using the committed images for the gallery", file=sys.stderr)
        render = False
    Site(Path(a.out).resolve(), kaku, render).build()


if __name__ == "__main__":
    main()

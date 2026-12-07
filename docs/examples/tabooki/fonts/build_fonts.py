#!/usr/bin/env python3
"""Build the fonts kaku renders tabooki.kaku with.

kaku downloads Google Fonts' Latin subset of each family, and when a text
holds a character that font lacks, it draws the whole line in a fallback
font. These files fix that:

- Zen Maru Gothic and Dela Gothic One: the full Google Fonts files, cut down
  to Latin plus the characters tabooki.kaku uses (★, ′, タブーキ, 食べ放題…).
- ≈ ≤ ≥ are in no Zen Maru Gothic file. On the phone they come from the
  system font (SF), so they are copied in from Inter, kaku's stand-in for SF.
- Rethink Sans (used on the Marca explorations): static instances of the
  variable font, with the Japanese characters copied in from Zen Maru Gothic,
  as a browser would fall back for them.

All are SIL Open Font License 1.1 fonts with no Reserved Font Name, so the
modified copies keep their names (OFL-*.txt beside them).

Run again after adding text with new characters:
    python3 -m venv /tmp/fv && /tmp/fv/bin/pip install fonttools
    /tmp/fv/bin/python docs/design/kaku/fonts/build_fonts.py
"""
import os
import re
import sys
import tempfile
import urllib.request

from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

HERE = os.path.dirname(os.path.abspath(__file__))
KAKU = os.path.join(HERE, '..', 'tabooki.kaku')
GF = 'https://raw.githubusercontent.com/google/fonts/main/ofl/'
LATIN = list(range(0x20, 0x7F)) + list(range(0xA0, 0x180)) + list(range(0x2000, 0x2070)) + [0x20AC] + list(range(0x2190, 0x219A))
FROM_SF = '≈≤≥'
TMP = tempfile.mkdtemp()


def fetch(path):
    out = os.path.join(TMP, path.replace('/', '_'))
    if not os.path.exists(out):
        urllib.request.urlretrieve(GF + path.replace('[', '%5B').replace(']', '%5D'), out)
    return out


def chars_by_family():
    """The characters each family has to draw in tabooki.kaku."""
    src = open(KAKU).read()
    typo = {}
    for m in re.finditer(r'typography (\S+) font=\{font\.(\S+?)\}', src):
        typo[m.group(1)] = m.group(2)
    fam = {'olla-ui': 'Zen Maru Gothic', 'olla-display': 'Mochiy Pop One'}
    out = {}
    for m in re.finditer(r'^\s*text (?:"(?:[^"\\]|\\.)*"|\S+) .*?"((?:[^"\\]|\\.)*)"(.*)$', src, re.M):
        rest = m.group(2)
        f = re.search(r' font=(?:"([^"]+)"|\{font\.([^}]+)\}|(\S+))', rest)
        t = re.search(r' typo=\{([^}]+)\}', rest)
        if f:
            name = f.group(1) or fam.get(f.group(2)) or f.group(3)
        elif t:
            name = fam[typo[t.group(1)]]
        else:
            continue
        out.setdefault(name, set()).update(m.group(1).replace('\\n', ''))
    return out


def subset(font, chars):
    s = Subsetter(Options(layout_features=['*'], name_IDs=['*'], name_languages=['*'], notdef_outline=True))
    s.populate(unicodes=sorted(set(LATIN) | {ord(c) for c in chars}))
    s.subset(font)


def copy_glyphs(dst, src, chars):
    """Add src's glyphs for chars to dst, scaled to dst's units per em."""
    scale = dst['head'].unitsPerEm / src['head'].unitsPerEm
    scmap, dcmap = src.getBestCmap(), dst.getBestCmap()
    sglyphs = src.getGlyphSet()
    order = list(dst.getGlyphOrder())
    for ch in chars:
        cp = ord(ch)
        if cp in dcmap or cp not in scmap:
            continue
        name = 'u%04X' % cp
        rec = DecomposingRecordingPen(sglyphs)
        sglyphs[scmap[cp]].draw(rec)
        pen = TTGlyphPen(None)
        rec.replay(TransformPen(pen, (scale, 0, 0, scale, 0, 0)))
        dst['glyf'][name] = pen.glyph()
        adv = round(src['hmtx'][scmap[cp]][0] * scale)
        dst['hmtx'][name] = (adv, 0)
        if 'vmtx' in dst:  # Japanese fonts also have vertical metrics
            dst['vmtx'][name] = (dst['head'].unitsPerEm, 0)
        order.append(name)
        for t in dst['cmap'].tables:
            if t.isUnicode():
                t.cmap[cp] = name
    dst.setGlyphOrder(order)
    dst['glyf'].glyphOrder = order
    for name in order:  # recompute bounding boxes and left side bearings
        g = dst['glyf'][name]
        g.recalcBounds(dst['glyf'])
        if hasattr(g, 'xMin'):
            dst['hmtx'][name] = (dst['hmtx'][name][0], g.xMin)


def static(var_path, wght, **axes):
    return instancer.instantiateVariableFont(TTFont(var_path), dict(wght=wght, **axes), updateFontNames=False)


def main():
    chars = chars_by_family()
    inter = fetch('inter/Inter[opsz,wght].ttf')
    zen = {}
    for style, w in (('Regular', 400), ('Medium', 500), ('Bold', 700)):
        f = TTFont(fetch('zenmarugothic/ZenMaruGothic-%s.ttf' % style))
        subset(f, chars.get('Zen Maru Gothic', set()) | chars.get('Rethink Sans', set()))
        copy_glyphs(f, static(inter, w, opsz=14), FROM_SF)
        f.save(os.path.join(HERE, 'ZenMaruGothic-%s.ttf' % style))
        zen[w] = f
    f = TTFont(fetch('delagothicone/DelaGothicOne-Regular.ttf'))
    subset(f, chars.get('Dela Gothic One', set()))
    f.save(os.path.join(HERE, 'DelaGothicOne-Regular.ttf'))
    rethink = fetch('rethinksans/RethinkSans[wght].ttf')
    jp = {c for c in chars.get('Rethink Sans', set()) if ord(c) >= 0x3000}
    for style, w in (('Regular', 400), ('SemiBold', 600), ('Bold', 700)):
        f = static(rethink, w)
        copy_glyphs(f, zen[500 if w < 700 else 700], jp)
        f.save(os.path.join(HERE, 'RethinkSans-%s.ttf' % style))
    for fam in ('zenmarugothic', 'delagothicone', 'rethinksans', 'inter'):
        urllib.request.urlretrieve(GF + fam + '/OFL.txt', os.path.join(HERE, 'OFL-%s.txt' % fam))
    print('fonts written to', HERE)


if __name__ == '__main__':
    sys.exit(main())

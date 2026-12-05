//! Looking at part of a render: crops (`--crop`, `--around`) and comparing
//! a render with an earlier one (`--diff`).

use std::collections::HashMap;

use anyhow::{Result, bail};
use image::RgbaImage;

use crate::geom::Rect;
use crate::kaku::Origin;
use crate::model::{Page, Shape};

/// Parse `X,Y,WxH` (or `X,Y,W,H`), in canvas coordinates.
pub fn parse_crop(s: &str) -> std::result::Result<Rect, String> {
    let nums: Vec<&str> = s
        .split([',', 'x', ' '])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let bad = || format!("'{s}' is not X,Y,WxH (e.g. 120,40,200x80)");
    let [x, y, w, h] = nums.as_slice() else {
        return Err(bad());
    };
    let v: Vec<f64> = [x, y, w, h]
        .iter()
        .map(|n| n.parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect::<Option<_>>()
        .ok_or_else(bad)?;
    if v[2] <= 0.0 || v[3] <= 0.0 {
        return Err(format!("'{s}': width and height must be positive"));
    }
    Ok(Rect::new(v[0], v[1], v[2], v[3]))
}

/// `X,Y,WxH` with whole numbers, as `--crop` takes it.
pub fn crop_str(r: Rect) -> String {
    format!("{},{},{}x{}", r.x, r.y, r.width, r.height)
}

/// A visible layer and its path of names from the top of the page
/// (`Board/Group/Layer`, as lint prints it).
pub struct Layer<'a> {
    pub shape: &'a Shape,
    pub path: String,
    depth: usize,
}

/// The page's visible layers, top to bottom of the tree.
pub fn layers(page: &Page) -> Vec<Layer<'_>> {
    fn walk<'a>(
        page: &'a Page,
        s: &'a Shape,
        prefix: &str,
        depth: usize,
        out: &mut Vec<Layer<'a>>,
    ) {
        if s.hidden {
            return;
        }
        let path = if prefix.is_empty() {
            s.name.clone()
        } else {
            format!("{prefix}/{}", s.name)
        };
        for c in page.children(&s.id) {
            walk(page, c, &path, depth + 1, out);
        }
        out.push(Layer {
            shape: s,
            path,
            depth,
        });
    }
    let mut out = Vec::new();
    for s in page.root_shapes() {
        walk(page, s, "", 0, &mut out);
    }
    out
}

/// The visible layers in paint order: each layer before its children, and
/// later siblings after earlier ones, so the last layer under a point is the
/// one on top. With `root`, only that layer and its descendants (their paths
/// still start at the top of the page).
pub fn paint_order<'a>(page: &'a Page, root: Option<&str>) -> Vec<Layer<'a>> {
    fn walk<'a>(
        page: &'a Page,
        s: &'a Shape,
        prefix: &str,
        depth: usize,
        root: Option<&str>,
        out: &mut Vec<Layer<'a>>,
    ) {
        if s.hidden {
            return;
        }
        let path = if prefix.is_empty() {
            s.name.clone()
        } else {
            format!("{prefix}/{}", s.name)
        };
        // Inside the root (or with none), every layer counts.
        let root = root.filter(|id| *id != s.id);
        if root.is_none() {
            out.push(Layer {
                shape: s,
                path: path.clone(),
                depth,
            });
        }
        for c in page.children(&s.id) {
            walk(page, c, &path, depth + 1, root, out);
        }
    }
    let mut out = Vec::new();
    for s in page.root_shapes() {
        walk(page, s, "", 0, root, &mut out);
    }
    out
}

/// The layers a path that matches none may mean: those named like its
/// last part whose paths hold its other parts in order (`Screen/Bar/Tab`
/// for `Screen/Tab`).
pub fn path_candidates<'a, 'p>(layers: &'a [Layer<'p>], sel: &str) -> Vec<&'a Layer<'p>> {
    let parts: Vec<&str> = sel.split('/').collect();
    let [first, .., last] = parts.as_slice() else {
        return Vec::new();
    };
    layers
        .iter()
        .filter(|l| l.shape.name == *last)
        .filter(|l| {
            let mut have = l.path.split('/');
            have.next() == Some(*first)
                && parts[1..parts.len() - 1]
                    .iter()
                    .all(|p| have.any(|h| h == *p))
        })
        .collect()
}

/// The layer `sel` names: an id, a path (`Board/Group/Layer`) or a name
/// used by only one layer.
pub fn find_layer<'a, 'p>(layers: &'a [Layer<'p>], sel: &str) -> Result<&'a Layer<'p>> {
    if let Some(l) = layers
        .iter()
        .find(|l| l.shape.id.eq_ignore_ascii_case(sel) || l.path == sel)
    {
        return Ok(l);
    }
    let named: Vec<&Layer> = layers.iter().filter(|l| l.shape.name == sel).collect();
    // Of several, the one board at the top level: a component's set of
    // variants, whose mains have its name too.
    let top: Vec<&&Layer> = named
        .iter()
        .filter(|l| l.shape.parent_id.as_deref() == Some(crate::model::ROOT_ID))
        .collect();
    match named.as_slice() {
        [] => match path_candidates(layers, sel).as_slice() {
            [] => bail!("no visible layer with id, path or name '{sel}'"),
            found => bail!(
                "no visible layer with path '{sel}': a path names every layer on the way, as in {}",
                found
                    .iter()
                    .take(5)
                    .map(|l| l.path.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        },
        [one] => Ok(one),
        _ if top.len() == 1 => Ok(top[0]),
        many => {
            let mut lines: Vec<String> = many
                .iter()
                .take(10)
                .map(|l| format!("  {}", l.path))
                .collect();
            if many.len() > 10 {
                lines.push(format!("  ... and {} more", many.len() - 10));
            }
            bail!(
                "{} layers are named '{sel}'; give a path or an id instead:\n{}",
                many.len(),
                lines.join("\n")
            )
        }
    }
}

/// A rectangle of pixels: `x0..x1`, `y0..y1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PxRect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

impl PxRect {
    fn pixel(x: u32, y: u32) -> PxRect {
        PxRect {
            x0: x,
            y0: y,
            x1: x + 1,
            y1: y + 1,
        }
    }

    fn union(self, o: PxRect) -> PxRect {
        PxRect {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }

    pub fn width(&self) -> u32 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> u32 {
        self.y1 - self.y0
    }

    /// Grown by `m` pixels on every side, within `w` x `h`.
    fn grow(self, m: u32, w: u32, h: u32) -> PxRect {
        PxRect {
            x0: self.x0.saturating_sub(m),
            y0: self.y0.saturating_sub(m),
            x1: (self.x1 + m).min(w),
            y1: (self.y1 + m).min(h),
        }
    }
}

/// What changed between two images of the same size.
pub struct Changes {
    /// Areas of changed pixels; changes less than about 16 px apart are
    /// merged into one area. Top to bottom, then left to right.
    pub areas: Vec<PxRect>,
    pub pixels: u64,
}

/// Compare `old` and `new` (same size) pixel by pixel.
pub fn changes(old: &RgbaImage, new: &RgbaImage) -> Changes {
    const CELL: u32 = 8;
    // Cells this far apart (in cells) belong to the same area.
    const REACH: i64 = 2;
    let (w, h) = new.dimensions();
    let (gw, gh) = (w.div_ceil(CELL), h.div_ceil(CELL));
    let mut cells: Vec<Option<PxRect>> = vec![None; (gw * gh) as usize];
    let mut pixels = 0u64;
    let (a, b) = (old.as_raw(), new.as_raw());
    for (i, (pa, pb)) in a
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .enumerate()
    {
        if pa != pb {
            pixels += 1;
            let (x, y) = (i as u32 % w, i as u32 / w);
            let c = &mut cells[((y / CELL) * gw + x / CELL) as usize];
            let p = PxRect::pixel(x, y);
            *c = Some(c.map_or(p, |r| r.union(p)));
        }
    }

    let mut seen = vec![false; cells.len()];
    let mut areas = Vec::new();
    for start in 0..cells.len() {
        let Some(first) = cells[start] else { continue };
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut area = first;
        let mut stack = vec![start];
        while let Some(i) = stack.pop() {
            let (cx, cy) = ((i as u32 % gw) as i64, (i as u32 / gw) as i64);
            for ny in (cy - REACH).max(0)..=(cy + REACH).min(gh as i64 - 1) {
                for nx in (cx - REACH).max(0)..=(cx + REACH).min(gw as i64 - 1) {
                    let j = (ny * gw as i64 + nx) as usize;
                    if let Some(r) = cells[j]
                        && !seen[j]
                    {
                        seen[j] = true;
                        area = area.union(r);
                        stack.push(j);
                    }
                }
            }
        }
        areas.push(area);
    }
    areas.sort_by_key(|r| (r.y0, r.x0));
    Changes { areas, pixels }
}

/// Each area in `areas` (plus a margin), before on the left and after on
/// the right, one area per row, with grey gaps between them.
pub fn before_after(old: &RgbaImage, new: &RgbaImage, areas: &[PxRect]) -> RgbaImage {
    const GAP: u32 = 8;
    const MARGIN: u32 = 8;
    let (w, h) = new.dimensions();
    let rows: Vec<PxRect> = areas.iter().map(|r| r.grow(MARGIN, w, h)).collect();
    let width = rows.iter().map(|r| r.width() * 2 + GAP).max().unwrap_or(1);
    let height = rows
        .iter()
        .map(|r| r.height() + GAP)
        .sum::<u32>()
        .saturating_sub(GAP)
        .max(1);
    let mut out = RgbaImage::from_pixel(width, height, image::Rgba([128, 128, 128, 255]));
    let mut top = 0;
    for r in rows {
        for y in 0..r.height() {
            for x in 0..r.width() {
                out.put_pixel(x, top + y, *old.get_pixel(r.x0 + x, r.y0 + y));
                out.put_pixel(
                    r.width() + GAP + x,
                    top + y,
                    *new.get_pixel(r.x0 + x, r.y0 + y),
                );
            }
        }
        top += r.height() + GAP;
    }
    out
}

/// `r`, in pixels of an image whose top-left corner is canvas point
/// (`x`, `y`) at `scale`, in whole canvas units (rounded outwards).
pub fn to_canvas(r: PxRect, x: f64, y: f64, scale: f64) -> Rect {
    let x0 = (x + r.x0 as f64 / scale).floor();
    let y0 = (y + r.y0 as f64 / scale).floor();
    let x1 = (x + r.x1 as f64 / scale).ceil();
    let y1 = (y + r.y1 as f64 / scale).ceil();
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// The layers that best match a changed area `r` (canvas coordinates):
/// those whose bounds overlap it most (intersection over union), deeper
/// layers first on ties. At most `n`, as `path` or `path (line N)`.
pub fn layers_at(
    layers: &[Layer],
    origins: &HashMap<String, Origin>,
    r: Rect,
    n: usize,
) -> Vec<String> {
    let mut scored: Vec<(f64, usize, &Layer)> = layers
        .iter()
        .filter_map(|l| {
            let b = l.shape.points_rect();
            let ix = (b.x2().min(r.x2()) - b.x.max(r.x)).max(0.0);
            let iy = (b.y2().min(r.y2()) - b.y.max(r.y)).max(0.0);
            let inter = ix * iy;
            // Lines and points have no area: count them by their length.
            let inter = if inter == 0.0 && (b.width == 0.0 || b.height == 0.0) && ix + iy > 0.0 {
                (ix + iy) * 0.5
            } else {
                inter
            };
            if inter <= 0.0 {
                return None;
            }
            let union = b.width * b.height + r.width * r.height - inter;
            Some((inter / union.max(1e-9), l.depth, l))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)));
    // Leave out layers that only brush the area (the background behind a
    // small change, a group around it) when a better match exists.
    let best = scored.first().map_or(0.0, |s| s.0);
    scored
        .into_iter()
        .filter(|s| s.0 >= best * 0.15)
        .take(n)
        .map(|(_, _, l)| match origins.get(&l.shape.id) {
            Some(o) => format!("{} (line {})", l.path, o.line),
            None => l.path.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kaku::tests_support::build;

    #[test]
    fn paint_order_puts_what_is_on_top_last() {
        let built = build(
            "board A 100x100\n  group G\n    rect R1 0,0 10x10\n    rect R2 5,5 10x10 hidden\n  rect R3 0,0 20x20\nboard B 50x50\n  rect R4 0,0 5x5\n",
        )
        .unwrap();
        let doc = built.into_document();
        let page = doc.load_page(doc.pages().next().unwrap()).unwrap();
        let paths = |root: Option<&str>| -> Vec<String> {
            paint_order(&page, root)
                .into_iter()
                .map(|l| l.path)
                .collect()
        };
        assert_eq!(paths(None), ["A", "A/G", "A/G/R1", "A/R3", "B", "B/R4"]);
        let b = page
            .root_shapes()
            .into_iter()
            .find(|s| s.name == "B")
            .unwrap();
        assert_eq!(paths(Some(&b.id)), ["B", "B/R4"]);
    }

    #[test]
    fn a_path_that_skips_a_layer_gets_the_full_one() {
        let built = build(
            "board Screen 100x100\n  group Bar\n    group Tabs\n      rect Tab 0,0 10x10\n  rect Tab 20,0 10x10\nboard Other 50x50\n  rect Tab 0,0 5x5\n",
        )
        .unwrap();
        let doc = built.into_document();
        let page = doc.load_page(doc.pages().next().unwrap()).unwrap();
        let layers = paint_order(&page, None);
        let near = |sel: &str| -> Vec<String> {
            path_candidates(&layers, sel)
                .into_iter()
                .map(|l| l.path.clone())
                .collect()
        };
        assert_eq!(near("Screen/Tabs/Tab"), ["Screen/Bar/Tabs/Tab"]);
        assert_eq!(near("Screen/Tab"), ["Screen/Bar/Tabs/Tab", "Screen/Tab"]);
        assert!(near("Tab").is_empty());
        let err = find_layer(&layers, "Screen/Tabs/Tab").err().unwrap();
        assert_eq!(
            err.to_string(),
            "no visible layer with path 'Screen/Tabs/Tab': a path names every layer on the way, as in Screen/Bar/Tabs/Tab"
        );
    }

    #[test]
    fn parses_crops() {
        assert_eq!(
            parse_crop("10,20,30x40"),
            Ok(Rect::new(10.0, 20.0, 30.0, 40.0))
        );
        assert_eq!(
            parse_crop("-10,-20,30,40"),
            Ok(Rect::new(-10.0, -20.0, 30.0, 40.0))
        );
        assert_eq!(
            parse_crop("10,20 30x40"),
            Ok(Rect::new(10.0, 20.0, 30.0, 40.0))
        );
        assert!(parse_crop("10,20,30").is_err());
        assert!(parse_crop("10,20,0x40").is_err());
        assert!(parse_crop("a,b,cxd").is_err());
    }

    #[test]
    fn groups_nearby_changes_into_areas() {
        let old = RgbaImage::new(100, 60);
        let mut new = old.clone();
        // Two dots 10 px apart: one area. A dot far away: another.
        new.put_pixel(10, 10, image::Rgba([255, 0, 0, 255]));
        new.put_pixel(20, 12, image::Rgba([255, 0, 0, 255]));
        new.put_pixel(90, 50, image::Rgba([0, 0, 255, 255]));
        let c = changes(&old, &new);
        assert_eq!(c.pixels, 3);
        assert_eq!(
            c.areas,
            [
                PxRect {
                    x0: 10,
                    y0: 10,
                    x1: 21,
                    y1: 13
                },
                PxRect {
                    x0: 90,
                    y0: 50,
                    x1: 91,
                    y1: 51
                },
            ]
        );
        assert!(changes(&old, &old).areas.is_empty());

        let img = before_after(&old, &new, &c.areas);
        // Each area grown by 8 px on every side, within the 100x60 image:
        // rows of 27x19 and 17x17, side by side twice, with 8 px gaps.
        assert_eq!(img.dimensions(), (27 * 2 + 8, 19 + 8 + 17));
    }

    #[test]
    fn maps_pixels_to_canvas() {
        let r = PxRect {
            x0: 10,
            y0: 10,
            x1: 21,
            y1: 13,
        };
        assert_eq!(
            to_canvas(r, 100.0, 50.0, 1.0),
            Rect::new(110.0, 60.0, 11.0, 3.0)
        );
        // Half scale: each pixel is 2 canvas units.
        assert_eq!(
            to_canvas(r, 0.0, 0.0, 0.5),
            Rect::new(20.0, 20.0, 22.0, 6.0)
        );
    }
}

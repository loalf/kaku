//! Turning the generated SVG into the requested output format.

use std::borrow::Cow;
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use clap::ValueEnum;
use resvg::{tiny_skia, usvg};

use crate::fonts::Fonts;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    Png,
    Jpeg,
    Webp,
    Pdf,
    Svg,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
            Format::Webp => "webp",
            Format::Pdf => "pdf",
            Format::Svg => "svg",
        }
    }

    pub fn from_path(p: &Path) -> Option<Format> {
        match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => Some(Format::Png),
            "jpg" | "jpeg" => Some(Format::Jpeg),
            "webp" => Some(Format::Webp),
            "pdf" => Some(Format::Pdf),
            "svg" => Some(Format::Svg),
            _ => None,
        }
    }
}

/// Largest raster we are willing to allocate (in pixels per side).
const MAX_DIMENSION: f64 = 32_000.0;

/// Encode `svg` as `format`. `fast` trades file size for speed where the
/// format allows it (PNG: light compression), for previews.
pub fn encode(svg: &str, format: Format, scale: f64, fast: bool, fonts: Fonts) -> Result<Vec<u8>> {
    match format {
        Format::Svg => Ok(svg.as_bytes().to_vec()),
        Format::Pdf => to_pdf(svg, scale, &fonts),
        Format::Png if fast => {
            let pixmap = rasterize(svg, scale, fonts)?;
            encode_png_fast(&pixmap)
        }
        Format::Png | Format::Jpeg | Format::Webp => {
            let pixmap = rasterize(svg, scale, fonts)?;
            encode_raster(&pixmap, format)
        }
    }
}

/// `svg` with its text drawn as outlines in its fonts, for viewers that do
/// not have them. The text can no longer be selected or searched.
pub fn outline_text(svg: &str, fonts: Fonts) -> Result<String> {
    let opts = usvg::WriteOptions {
        coordinates_precision: 2,
        transforms_precision: 4,
        ..Default::default()
    };
    Ok(parse(svg, fonts)?.to_string(&opts))
}

/// A usvg font resolver that leaves kaku's own texts alone. kaku already
/// put each of their characters in a tspan in a font that has it
/// (`render::text`), and usvg shapes each tspan with the whole line's text:
/// with its own fallback, a font that has every character of the line (the
/// system's LastResort has all of them, as boxes) would draw all of the
/// tspan. A character no font has stays a box of its text's font, the same
/// on every computer, and lint says so. Texts in fonts kaku didn't load
/// (imported SVG) fall back as usual.
macro_rules! font_resolver {
    ($usvg:ident, $own:expr) => {{
        let own: std::collections::HashSet<String> = $own;
        let fallback = $usvg::FontResolver::default_fallback_selector();
        $usvg::FontResolver {
            select_font: $usvg::FontResolver::default_font_selector(),
            select_fallback: Box::new(move |c, used, db| {
                let kakus = used.first().is_some_and(|&base| {
                    db.face(base)
                        .and_then(|f| f.families.first())
                        .is_some_and(|(name, _)| own.contains(name))
                });
                if kakus { None } else { fallback(c, used, db) }
            }),
        }
    }};
}

/// Parse `svg` with `fonts` (and the system's, when it names a font they lack).
fn parse(svg: &str, mut fonts: Fonts) -> Result<usvg::Tree> {
    let own = fonts.own_families();
    if fonts.needs_system_fonts(svg) {
        fonts.load_system_fonts();
    }
    let opts = usvg::Options {
        fontdb: Arc::new(fonts.db),
        font_family: "Source Sans Pro".into(),
        font_resolver: font_resolver!(usvg, own),
        ..Default::default()
    };
    usvg::Tree::from_str(svg, &opts).context("internal error: generated SVG is invalid")
}

fn rasterize(svg: &str, scale: f64, fonts: Fonts) -> Result<tiny_skia::Pixmap> {
    let tree = parse(&split_morphology(svg), fonts)?;
    let size = tree.size();
    let w = (size.width() as f64 * scale).ceil();
    let h = (size.height() as f64 * scale).ceil();
    if w > MAX_DIMENSION || h > MAX_DIMENSION {
        bail!(
            "output would be {w}x{h} px, larger than the {MAX_DIMENSION} px limit; \
             export a smaller node or lower --export-scale"
        );
    }
    let mut pixmap = tiny_skia::Pixmap::new(w.max(1.0) as u32, h.max(1.0) as u32)
        .ok_or_else(|| anyhow!("cannot allocate a {w}x{h} image"))?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale as f32, scale as f32),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

/// `svg` with each feMorphology (a shadow's spread) done as two passes, one
/// across and one down. resvg tries every pixel's whole window, so a radius
/// of r costs r² per pixel at one pass and r at two, for the same pixels:
/// the minimum or maximum over a rectangle is that of the minima or maxima
/// of its rows. A radius of 0.0001 in the other direction rounds to none in
/// resvg, which is only used here, to draw: the SVG kaku writes is not changed.
fn split_morphology(svg: &str) -> Cow<'_, str> {
    const OPEN: &str = "<feMorphology ";
    if !svg.contains(OPEN) {
        return Cow::Borrowed(svg);
    }
    let mut out = String::with_capacity(svg.len() + 256);
    let mut rest = svg;
    while let Some(at) = rest.find(OPEN) {
        out.push_str(&rest[..at]);
        let end = rest[at..].find("/>").map_or(rest.len(), |e| at + e + 2);
        let tag = &rest[at..end];
        let attrs = split_attrs(
            tag.trim_start_matches("<feMorphology")
                .trim_end_matches("/>"),
        );
        let get = |name: &str| {
            attrs
                .iter()
                .find_map(|a| a.strip_prefix(name)?.strip_prefix("=\""))
                .and_then(|v| v.strip_suffix('"'))
        };
        let radius = get("radius").and_then(|r| r.trim().parse::<f64>().ok());
        match (radius, tag.ends_with("/>")) {
            (Some(r), true) if r >= 1.0 => {
                let operator = get("operator").unwrap_or("erode");
                let input = get("in").map_or(String::new(), |i| format!(" in=\"{i}\""));
                let result = get("result").map_or(String::new(), |i| format!(" result=\"{i}\""));
                out.push_str(&format!(
                    "<feMorphology radius=\"{r} 0.0001\" operator=\"{operator}\"{input}/>\
                     <feMorphology radius=\"0.0001 {r}\" operator=\"{operator}\"{result}/>"
                ));
            }
            _ => out.push_str(tag),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// The `name="value"` attributes in `attrs`.
fn split_attrs(attrs: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = attrs.trim();
    while let Some(eq) = rest.find("=\"") {
        let Some(close) = rest[eq + 2..].find('"') else {
            break;
        };
        let end = eq + 2 + close + 1;
        out.push(rest[..end].trim());
        rest = rest[end..].trim_start();
    }
    out
}

/// Un-premultiply tiny-skia's RGBA.
fn rgba(pixmap: &tiny_skia::Pixmap) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixmap.data().len());
    for p in pixmap.pixels() {
        let c = p.demultiply();
        out.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    out
}

/// PNG with fast, light compression: several times quicker to write than
/// tiny-skia's default, for somewhat larger files.
fn encode_png_fast(pixmap: &tiny_skia::Pixmap) -> Result<Vec<u8>> {
    png_fast(pixmap.width(), pixmap.height(), &rgba(pixmap))
}

/// Straight (not premultiplied) RGBA pixels as a fast-compressed PNG.
pub fn png_fast(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let err = |e: png::EncodingError| anyhow!("PNG encoding failed: {e}");
    let mut writer = encoder.write_header().map_err(err)?;
    writer.write_image_data(rgba).map_err(err)?;
    writer.finish().map_err(err)?;
    Ok(out)
}

fn encode_raster(pixmap: &tiny_skia::Pixmap, format: Format) -> Result<Vec<u8>> {
    let (w, h) = (pixmap.width(), pixmap.height());
    let mut out = Cursor::new(Vec::new());
    match format {
        Format::Png => {
            return pixmap
                .encode_png()
                .map_err(|e| anyhow!("PNG encoding failed: {e}"));
        }
        Format::Jpeg => {
            // JPEG has no alpha: composite over white like Penpot does.
            let mut rgb = Vec::with_capacity((w * h * 3) as usize);
            for p in pixmap.pixels() {
                let a = p.alpha() as u32;
                for c in [p.red(), p.green(), p.blue()] {
                    rgb.push((c as u32 + (255 - a)).min(255) as u8);
                }
            }
            let img = image::RgbImage::from_raw(w, h, rgb).unwrap();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92)
                .encode_image(&img)
                .context("JPEG encoding failed")?;
        }
        Format::Webp => {
            let img = image::RgbaImage::from_raw(w, h, rgba(pixmap)).unwrap();
            img.write_with_encoder(image::codecs::webp::WebPEncoder::new_lossless(&mut out))
                .context("WebP encoding failed")?;
        }
        _ => unreachable!(),
    }
    Ok(out.into_inner())
}

fn to_pdf(svg: &str, scale: f64, fonts: &Fonts) -> Result<Vec<u8>> {
    use svg2pdf::usvg as usvg45;
    let mut db = usvg45::fontdb::Database::new();
    for f in &fonts.files {
        db.load_font_file(f).ok();
    }
    // Downloaded fonts are cached on disk, so `files` covers them; the
    // system fonts provide fallbacks when those lack a glyph.
    if fonts.system_loaded || fonts.needs_system_fonts(svg) {
        db.load_system_fonts();
    }
    if db
        .faces()
        .any(|f| f.families.iter().any(|(n, _)| n == "Source Sans Pro"))
    {
        db.set_sans_serif_family("Source Sans Pro");
    }
    let opts = usvg45::Options {
        fontdb: Arc::new(db),
        font_family: "Source Sans Pro".into(),
        font_resolver: font_resolver!(usvg45, fonts.own_families()),
        ..Default::default()
    };
    let tree =
        usvg45::Tree::from_str(svg, &opts).context("internal error: generated SVG is invalid")?;
    let page = svg2pdf::PageOptions {
        dpi: (72.0 / scale) as f32,
    };
    svg2pdf::to_pdf(&tree, svg2pdf::ConversionOptions::default(), page)
        .map_err(|e| anyhow!("PDF conversion failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::FontOptions;
    use std::path::PathBuf;

    /// Fonts from `dirs` alone, offline, with an empty cache of the test's own.
    fn fonts(name: &str, dirs: &[&str]) -> Fonts {
        let cache = std::env::temp_dir().join(format!("kaku-export-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
        std::fs::create_dir_all(&cache).unwrap();
        let opts = FontOptions {
            download: false,
            extra_dirs: dirs.iter().map(PathBuf::from).collect(),
            verbose: false,
            cache: Some(cache),
        };
        Fonts::load(&[], &[], &opts)
    }

    #[test]
    fn a_spread_in_two_passes_draws_the_same_pixels() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="60" viewBox="0 0 80 60">
<defs><filter id="f" x="-50%" y="-50%" width="200%" height="200%">
<feColorMatrix in="SourceAlpha" type="matrix" values="0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 1 0"/>
<feMorphology radius="6" operator="erode" in="SourceAlpha" result="spread"/>
<feOffset dx="3" dy="5"/><feGaussianBlur stdDeviation="4"/>
</filter><filter id="g" x="-50%" y="-50%" width="200%" height="200%">
<feMorphology radius="3" operator="dilate" in="SourceAlpha"/>
</filter></defs>
<rect width="80" height="60" fill="#fff"/>
<rect x="10" y="10" width="40" height="30" rx="8" fill="#c33" filter="url(#f)"/>
<rect x="30" y="20" width="30" height="20" fill="#36c" filter="url(#g)"/>
</svg>"##;
        let split = split_morphology(svg);
        assert_eq!(split.matches("<feMorphology").count(), 4, "{split}");
        for scale in [1.0, 2.5] {
            let whole = rasterize_str(svg, scale);
            let twice = rasterize_str(&split, scale);
            assert_eq!(whole.data(), twice.data(), "at {scale}x");
        }
        assert!(matches!(split_morphology("<svg/>"), Cow::Borrowed(_)));
    }

    /// `svg` as pixels, as it is.
    fn rasterize_str(svg: &str, scale: f64) -> tiny_skia::Pixmap {
        let tree = parse(svg, fonts("morphology", &[])).unwrap();
        let mut pixmap = tiny_skia::Pixmap::new(
            (tree.size().width() as f64 * scale).ceil() as u32,
            (tree.size().height() as f64 * scale).ceil() as u32,
        )
        .unwrap();
        let t = tiny_skia::Transform::from_scale(scale as f32, scale as f32);
        resvg::render(&tree, t, &mut pixmap.as_mut());
        pixmap
    }

    #[test]
    fn outlined_text_looks_the_same_without_its_font() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="40" viewBox="0 0 120 40">
<rect width="120" height="40" fill="#fff"/>
<text x="6" y="28" font-family="Fraunces" font-weight="700" font-size="24" fill="#123">Kaku</text>
</svg>"##;
        let outlined = outline_text(svg, fonts("outline", &["tests/fonts"])).unwrap();
        assert!(!outlined.contains("<text"), "{outlined}");
        assert!(outlined.contains("<path"), "{outlined}");

        let expected = rasterize(svg, 1.0, fonts("with", &["tests/fonts"])).unwrap();
        let actual = rasterize(&outlined, 1.0, fonts("without", &[])).unwrap();
        assert_eq!(expected.width(), actual.width());
        let changed = expected
            .pixels()
            .iter()
            .zip(actual.pixels())
            .filter(|(a, b)| {
                [a.red(), a.green(), a.blue()]
                    .iter()
                    .zip([b.red(), b.green(), b.blue()])
                    .any(|(x, y)| x.abs_diff(y) > 8)
            })
            .count();
        assert!(changed < 20, "{changed} pixels differ");
    }
}

//! Turning the generated SVG into the requested output format.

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
/// not have them. The text can no longer be selected or searched. Written
/// without indentation, which would make it a third larger, and with its
/// ids prefixed, so that it can go inside a web page without taking the
/// page's own ids.
pub fn outline_text(svg: &str, fonts: Fonts) -> Result<String> {
    let opts = usvg::WriteOptions {
        coordinates_precision: 2,
        transforms_precision: 4,
        indent: usvg::Indent::None,
        attributes_indent: usvg::Indent::None,
        id_prefix: Some("kaku-".into()),
        ..Default::default()
    };
    Ok(parse(svg, fonts)?.to_string(&opts))
}

/// Parse `svg` with `fonts` (and the system's, when it names a font they lack).
fn parse(svg: &str, mut fonts: Fonts) -> Result<usvg::Tree> {
    let own = fonts.own_families();
    if fonts.needs_system_fonts(svg) {
        fonts.load_system_fonts();
    }
    let db = Arc::new(fonts.db);
    let font = Resolver {
        fonts: usvg::FontdbResolver::new({
            let db = db.clone();
            move || db
        }),
        db,
        own,
    };
    let opts = usvg::Options {
        font_family: "Source Sans Pro".into(),
        ..Default::default()
    };
    let resolvers = usvg::Resolvers {
        font: &font,
        ..Default::default()
    };
    usvg::Tree::from_str(svg, &opts, &resolvers).context("internal error: generated SVG is invalid")
}

/// A usvg font resolver that leaves kaku's own texts alone. kaku already
/// put each of their characters in a tspan in a font that has it
/// (`render::text`), and usvg shapes each tspan with the whole line's text:
/// with its own fallback, a font that has every character of the line (the
/// system's LastResort has all of them, as boxes) would draw all of the
/// tspan. A character no font has stays a box of its text's font, the same
/// on every computer, and lint says so. Texts in fonts kaku didn't load
/// (imported SVG) fall back as usual.
struct Resolver {
    fonts: usvg::FontdbResolver,
    db: Arc<usvg::fontdb::Database>,
    own: std::collections::HashSet<String>,
}

impl usvg::FontResolver for Resolver {
    fn select_font(&self, font: &usvg::Font) -> Option<usvg::FontKey> {
        self.fonts.select_font(font)
    }

    fn select_fallback(
        &self,
        c: char,
        font: &usvg::Font,
        used: &[usvg::FontKey],
    ) -> Option<usvg::FontKey> {
        // FontdbResolver's keys count the database's faces.
        let kakus = used.first().is_some_and(|base| {
            self.db
                .faces()
                .nth(base.0 as usize)
                .and_then(|f| f.families.first())
                .is_some_and(|(name, _)| self.own.contains(name))
        });
        if kakus {
            None
        } else {
            self.fonts.select_fallback(c, font, used)
        }
    }

    fn load(&self, key: usvg::FontKey) -> Option<usvg::FontData> {
        self.fonts.load(key)
    }
}

fn rasterize(svg: &str, scale: f64, fonts: Fonts) -> Result<tiny_skia::Pixmap> {
    let tree = parse(svg, fonts)?;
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

/// `Resolver` for the older usvg that svg2pdf draws from.
fn pdf_font_resolver(
    own: std::collections::HashSet<String>,
) -> svg2pdf::usvg::FontResolver<'static> {
    use svg2pdf::usvg::FontResolver;
    let fallback = FontResolver::default_fallback_selector();
    FontResolver {
        select_font: FontResolver::default_font_selector(),
        select_fallback: Box::new(move |c, used, db| {
            let kakus = used.first().is_some_and(|&base| {
                db.face(base)
                    .and_then(|f| f.families.first())
                    .is_some_and(|(name, _)| own.contains(name))
            });
            if kakus { None } else { fallback(c, used, db) }
        }),
    }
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
        font_resolver: pdf_font_resolver(fonts.own_families()),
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

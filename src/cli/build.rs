//! `kaku build` and `kaku figma`: a drawing as a .penpot file, or as JSON
//! for the Figma plugin.

use std::path::PathBuf;

use anyhow::{Result, bail};

use ::kaku::fonts::Fonts;
use ::kaku::open::{Input, Res};
use ::kaku::{figma, penpot};

use super::args::FontArgs;
use super::input::{build_kaku_or_fail, open_input, write_output};

pub(crate) fn build_cmd(input: &Input, output: Option<PathBuf>, fonts: &FontArgs) -> Result<()> {
    fonts.check()?;
    if !input.is_kaku() {
        bail!("build takes a .kaku drawing, not {}", input.label());
    }
    let drawing = build_kaku_or_fail(input, &fonts.open_options(), true)?;
    let bytes = penpot::to_zip(&drawing.built)?;
    let output = output.unwrap_or_else(|| PathBuf::from(format!("{}.penpot", input.stem())));
    write_output(&output, &bytes)?;
    if fonts.verbose {
        eprintln!("wrote {} ({} bytes)", output.display(), bytes.len());
    }
    Ok(())
}

pub(crate) fn figma_cmd(
    input: &Input,
    output: Option<PathBuf>,
    font_args: &FontArgs,
) -> Result<()> {
    font_args.check()?;
    let opts = font_args.open_options();
    let opened = open_input(input, &opts)?;
    // Fonts only matter for layers drawn as SVG (imported SVG content).
    let fonts = match opened.fonts {
        Some(f) => f,
        None => Fonts::load(&[], &[], &opts.font_options(input)),
    };
    let res = Res {
        doc: Some(&opened.doc),
        fonts: &fonts,
    };
    let name = opened
        .doc
        .name()
        .map(str::to_string)
        .unwrap_or_else(|| input.stem());
    let converted = figma::convert(&opened.doc, &name, &res)?;
    for w in &converted.warnings {
        eprintln!("warning: {w}");
    }
    let output = output.unwrap_or_else(|| PathBuf::from(format!("{}.figma.json", input.stem())));
    let bytes = serde_json::to_vec(&converted.json)?;
    write_output(&output, &bytes)?;
    if font_args.verbose {
        eprintln!("wrote {} ({} bytes)", output.display(), bytes.len());
    }
    Ok(())
}

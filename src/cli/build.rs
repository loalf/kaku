//! `kaku build` and `kaku figma`: a drawing as a .penpot file, or as JSON
//! for the Figma plugin.

use std::path::PathBuf;

use anyhow::{Result, bail};

use ::kaku::figma;
use ::kaku::fonts::Fonts;

use super::args::FontArgs;
use super::input::{Input, Res, build_kaku_or_fail, open_input, write_output};

pub(crate) fn build_cmd(input: &Input, output: Option<PathBuf>, fonts: &FontArgs) -> Result<()> {
    fonts.check()?;
    if !input.is_kaku() {
        bail!("build takes a .kaku drawing, not {}", input.label());
    }
    let (bytes, _, _, _) = build_kaku_or_fail(input, fonts, true)?;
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
    let opened = open_input(input, font_args)?;
    // Fonts only matter for layers drawn as SVG (imported SVG content).
    let fonts = match opened.fonts {
        Some(f) => f,
        None => Fonts::load(&[], &[], &font_args.options(input)),
    };
    let res = Res {
        archive: Some(&opened.archive),
        fonts: &fonts,
    };
    let name = opened
        .archive
        .files
        .first()
        .map(|f| f.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| input.stem());
    let converted = figma::convert(&opened.archive, &name, &res)?;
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

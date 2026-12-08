//! `kaku fonts`: the fonts a drawing could use, where kaku would find
//! each; a sample of one, for a picker to show it in its own face; and a
//! Google family copied into the drawing's `fonts` folder.

use std::path::Path;

use anyhow::Result;
use serde_json::Value;

use ::kaku::fonts::list;
use ::kaku::open::Input;

use super::args::{FontArgs, TokensFormat};
use super::input::write_output;

pub(crate) struct FontsArgs<'a> {
    pub sample: Option<&'a str>,
    pub copy: Option<&'a str>,
    pub out: &'a Path,
    pub format: TokensFormat,
}

pub(crate) fn fonts_cmd(input: &Input, args: &FontsArgs, fonts: &FontArgs) -> Result<()> {
    fonts.check()?;
    let opts = fonts.open_options();
    let dirs = opts.font_options(input).extra_dirs;
    if let Some(family) = args.sample {
        let (bytes, _) = list::sample(family, family, &dirs, None, opts.download)?;
        return write_output(args.out, &bytes);
    }
    if let Some(family) = args.copy {
        let dest = list::fonts_folder(input.base_dir());
        let written = list::copy_into(family, &dest, None, opts.download)?;
        println!(
            "{} file{} of {family} in {}",
            written.len(),
            if written.len() == 1 { "" } else { "s" },
            dest.display()
        );
        return Ok(());
    }
    let listed = list::list(input.base_dir(), &opts.fonts_dirs, None, opts.download);
    let out = match args.format {
        TokensFormat::Json => format!("{listed}\n"),
        TokensFormat::Text => text(&listed),
    };
    write_output(args.out, out.as_bytes())
}

/// The list for people: each folder's families, the catalogue, the rest.
fn text(listed: &Value) -> String {
    let names = |v: &Value| -> Vec<String> {
        v.as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .filter_map(|f| f["family"].as_str().or(f.as_str()).map(String::from))
            .collect()
    };
    let mut out = String::new();
    for folder in listed["folders"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        let families = names(&folder["families"]);
        out.push_str(&format!(
            "folder  {}: {}\n",
            folder["dir"].as_str().unwrap_or(""),
            if families.is_empty() {
                "no fonts".into()
            } else {
                families.join(", ")
            }
        ));
    }
    match listed["google"]["families"].as_array() {
        Some(g) => out.push_str(&format!("google  {} families\n", g.len())),
        None => out.push_str("google  no catalogue\n"),
    }
    if let Some(e) = listed["google"]["error"].as_str() {
        out.push_str(&format!("        ({e})\n"));
    }
    let cached = names(&listed["cached"]);
    if !cached.is_empty() {
        out.push_str(&format!("cached  {}\n", cached.join(", ")));
    }
    out.push_str(&format!(
        "system  {} families\n",
        names(&listed["system"]).len()
    ));
    out
}

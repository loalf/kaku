//! `kaku describe`: a drawing as text.

use anyhow::{Result, bail};

use ::kaku::open::{Input, Res, collect_fonts, fonts_for};
use ::kaku::{describe, view};

use super::args::FontArgs;
use super::input::{open_input, warn};

pub(crate) struct DescribeArgs {
    pub(crate) page: Option<String>,
    pub(crate) node: Option<String>,
    pub(crate) no_legend: bool,
    pub(crate) opts: describe::Options,
}

pub(crate) fn describe_cmd(input: &Input, args: &DescribeArgs, font_args: &FontArgs) -> Result<()> {
    font_args.check()?;
    let opts = font_args.open_options();
    let opened = open_input(input, &opts)?;
    let doc = &opened.doc;
    let (pages, node) = describe::scope(doc, args.page.as_deref(), args.node.as_deref())?;
    let mut loaded_pages = Vec::new();
    for info in &pages {
        loaded_pages.push(doc.load_page(info)?);
    }
    // Text is measured with the real fonts, as lint and the renderer do.
    let mut used = Vec::new();
    let mut fallbacks: Vec<&'static str> = Vec::new();
    for page in &loaded_pages {
        let (u, f) = collect_fonts(page, None);
        used.extend(u);
        for f in f {
            if !fallbacks.contains(&f) {
                fallbacks.push(f);
            }
        }
    }
    used.sort();
    used.dedup();
    let (fonts, fresh) = fonts_for(input, opened.fonts, &used, &fallbacks, &opts);
    if fresh {
        for w in &fonts.warnings {
            warn(w);
        }
    }
    let res = Res {
        doc: Some(doc),
        fonts: &fonts,
    };

    let mut out = String::new();
    if !args.no_legend {
        out.push_str(describe::LEGEND);
        out.push('\n');
    }
    let mut found = false;
    let variants = describe::variants(&loaded_pages);
    let many = loaded_pages.iter().filter(|p| p.has_content()).count() > 1;
    for page in &loaded_pages {
        if !page.has_content() {
            continue;
        }
        let root = match node {
            Some(sel) => {
                let layers = view::layers(page);
                match view::find_layer(&layers, sel) {
                    Ok(l) => Some(l.shape.id.clone()),
                    // Look on the other pages before giving up.
                    Err(e) if loaded_pages.len() == 1 => return Err(e),
                    Err(_) => continue,
                }
            }
            None => None,
        };
        found = true;
        if many && node.is_none() {
            out.push_str(&format!("page {}\n", page.name));
        }
        describe::describe(
            page,
            root.as_deref(),
            &opened.origins,
            &variants,
            &res,
            &args.opts,
            &mut out,
        );
        if node.is_some() {
            break;
        }
    }
    if !found {
        match node {
            Some(sel) => bail!("no visible layer or page with id, path or name '{sel}'"),
            None => bail!("the file has no page with content"),
        }
    }
    use std::io::Write;
    let mut stdout = std::io::stdout().lock();
    // Stop quietly when the reader goes away (e.g. piped into `head`).
    let _ = stdout.write_all(out.as_bytes());
    Ok(())
}

//! `kaku handoff`: what a drawing's note, on and when lines say, screen by
//! screen.

use anyhow::{Result, bail};

use ::kaku::handoff;
use ::kaku::open::Input;

use super::args::{FontArgs, HandoffFormat};
use super::input::open_input;

pub(crate) fn handoff_cmd(
    input: &Input,
    only: Option<&str>,
    format: HandoffFormat,
    fonts: &FontArgs,
) -> Result<()> {
    if !input.is_kaku() {
        bail!("handoff reads a .kaku drawing's note, on and when lines; a .penpot file has none");
    }
    fonts.check()?;
    let opened = open_input(input, &fonts.open_options())?;
    let pages = opened.doc.load_pages()?;
    let name = opened
        .doc
        .name()
        .map_or_else(|| input.stem(), str::to_string);
    let h = handoff::handoff(&name, &pages, &opened.annotations, only)?;
    let out = match format {
        HandoffFormat::Json => format!("{}\n", serde_json::to_string(&h)?),
        HandoffFormat::Markdown => format!("{}\n", handoff::markdown(&h)),
    };
    use std::io::Write;
    // Stop quietly when the reader goes away (e.g. piped into `head`).
    let _ = std::io::stdout().lock().write_all(out.as_bytes());
    Ok(())
}

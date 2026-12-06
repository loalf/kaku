//! `kaku stats`: how a drawing is built, in counts.

use anyhow::Result;

use ::kaku::open::Input;
use ::kaku::stats::{self, Stats};

use super::args::{FontArgs, StatsFormat};
use super::input::{failed, warn};

pub(crate) fn stats_cmd(input: &Input, format: StatsFormat, fonts: &FontArgs) -> Result<()> {
    fonts.check()?;
    let s = stats::stats_file(input, &fonts.open_options(), &mut |w| warn(w))?
        .map_err(|diags| failed(input, diags))?;
    let out = match format {
        StatsFormat::Json => format!("{}\n", serde_json::to_string(&s)?),
        StatsFormat::Text => text(&s),
    };
    use std::io::Write;
    // Stop quietly when the reader goes away (e.g. piped into `head`).
    let _ = std::io::stdout().lock().write_all(out.as_bytes());
    Ok(())
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

fn copies(n: usize) -> String {
    format!("{n} {}", if n == 1 { "copy" } else { "copies" })
}

fn percent(part: usize, total: usize) -> String {
    if total == 0 {
        String::new()
    } else {
        format!(" ({}%)", (part as f64 / total as f64 * 100.0).round())
    }
}

fn counts(map: &std::collections::BTreeMap<String, usize>) -> String {
    map.iter()
        .map(|(k, n)| format!("{n} {k}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The stats as lines for people.
fn text(s: &Stats) -> String {
    let mut out = Vec::new();
    if !s.imports.is_empty() {
        out.push(format!("imports     {}", s.imports.join(", ")));
    }
    out.push(format!(
        "shapes      {} lines ({}); {} when built",
        s.shapes.total,
        counts(&s.shapes.by_kind),
        plural(s.layers, "layer")
    ));
    let c = &s.colours;
    let mut colours = format!(
        "colours     {} (fills, strokes, text): {} token{}, {} palette, {} literal",
        c.total,
        c.token,
        percent(c.token, c.total),
        c.palette,
        c.literal
    );
    if !c.literals.is_empty() {
        colours.push_str(&format!(" ({})", c.literals.join(" ")));
    }
    out.push(colours);
    out.push(format!(
        "palette     {}; {}",
        plural(s.palette.len(), "colour"),
        plural(s.styles, "style")
    ));
    let t = &s.tokens;
    if t.total > 0 {
        out.push(format!(
            "tokens      {} in {} ({}): {}",
            t.total,
            plural(t.sets.len(), "set"),
            t.sets.join(", "),
            counts(&t.by_type)
        ));
    } else {
        out.push("tokens      none".into());
    }
    if !t.themes.is_empty() {
        let themes: Vec<String> = t
            .themes
            .iter()
            .map(|n| {
                if t.active_theme.as_ref() == Some(n) {
                    format!("{n} (active)")
                } else {
                    n.clone()
                }
            })
            .collect();
        out.push(format!("themes      {}", themes.join(", ")));
    }
    let m = &s.components;
    out.push(format!(
        "components  {} defined, {} ({})",
        m.defined,
        plural(m.uses, "use"),
        copies(m.copies)
    ));
    for comp in &m.list {
        let mut line = format!(
            "  {}  {}, {}",
            comp.name,
            plural(comp.uses, "use"),
            copies(comp.copies)
        );
        if comp.variants > 0 {
            let props: Vec<String> = comp
                .properties
                .iter()
                .map(|p| format!("{}={}", p.name, p.values.join("|")))
                .collect();
            line.push_str(&format!(
                "; {}: {}",
                plural(comp.variants, "variant"),
                props.join(" ")
            ));
        }
        out.push(line);
    }
    let l = &s.layout;
    out.push(format!(
        "layout      {} of {} boards and components have layout=; {} shapes in a layout, {} absolute, {} placed by X,Y",
        l.with_layout, l.containers, l.in_flow, l.absolute, l.positioned
    ));
    let x = &s.texts;
    out.push(format!(
        "texts       {}: {} styled, {} styled with own font options, {} own font options only, {} default",
        x.total, x.styled, x.mixed, x.inline, x.default
    ));
    for p in &s.pages {
        out.push(format!(
            "page {}{}",
            p.name,
            if p.library { "  (components)" } else { "" }
        ));
        for b in &p.boards {
            out.push(format!(
                "  {} {} {}x{}",
                b.name,
                b.kind,
                ::kaku::geom::fmt_num(b.w),
                ::kaku::geom::fmt_num(b.h)
            ));
        }
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

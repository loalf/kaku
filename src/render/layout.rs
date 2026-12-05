//! Text layout for text shapes without stored `positionData`.
//!
//! Files imported from other tools (notably Figma) contain only the
//! paragraph tree. Penpot lays those out with the browser; this module
//! approximates the same CSS rules: greedy line breaking at spaces, the
//! CSS inline box model for line heights, `text-align` per paragraph and
//! the root's `vertical-align` within the shape box.

use serde_json::Value;

use crate::model::de::value_f64;
use crate::model::{Fill, PositionData, Shape};

use super::Resources;
use super::svgattrs::value_str;
use super::text::{apply_text_transform, primary_family};

/// Resolved style of one text leaf (leaf, then paragraph, then root, then defaults).
#[derive(Debug, Clone)]
struct Style {
    family: String,
    size: f64,
    weight: String,
    style: String,
    line_height: f64,
    letter_spacing: f64,
    text_transform: Option<String>,
    text_decoration: Option<String>,
    fills: Vec<Fill>,
}

fn lookup<'a>(chain: &[&'a Value], key: &str) -> Option<&'a Value> {
    chain.iter().find_map(|n| {
        n.get(key).filter(|v| match v {
            Value::Null => false,
            Value::String(s) => !s.trim().is_empty(),
            _ => true,
        })
    })
}

fn resolve_style(chain: &[&Value]) -> Style {
    let s = |k: &str| lookup(chain, k).and_then(value_str);
    let n = |k: &str| lookup(chain, k).and_then(value_f64);
    let fills = lookup(chain, "fills")
        .and_then(|f| serde_json::from_value::<Vec<Fill>>(f.clone()).ok())
        .filter(|f| !f.is_empty())
        .unwrap_or_else(|| {
            vec![Fill {
                fill_color: Some("#000000".into()),
                fill_opacity: Some(1.0),
                ..Default::default()
            }]
        });
    Style {
        family: s("fontFamily")
            .map(|f| primary_family(&f))
            .unwrap_or_else(|| "sourcesanspro".into()),
        size: n("fontSize").filter(|v| *v > 0.0).unwrap_or(14.0),
        weight: s("fontWeight").unwrap_or_else(|| "400".into()),
        style: s("fontStyle").unwrap_or_else(|| "normal".into()),
        line_height: n("lineHeight").filter(|v| *v > 0.0).unwrap_or(1.2),
        letter_spacing: n("letterSpacing").unwrap_or(0.0),
        text_transform: s("textTransform"),
        text_decoration: s("textDecoration"),
        fills,
    }
}

struct Token {
    style: usize,
    text: String,
    /// Width including trailing whitespace.
    width: f64,
    /// Width of the trailing whitespace.
    trailing: f64,
    hard_break: bool,
}

struct Paragraph {
    align: String,
    tokens: Vec<Token>,
    /// Style used for empty lines.
    base_style: usize,
}

struct Line<'a> {
    tokens: Vec<&'a Token>,
    base_style: usize,
}

fn children(v: &Value) -> impl Iterator<Item = &Value> {
    v.get("children")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
}

fn is_space(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\u{3000}'
}

/// Split text into break units: a word plus its trailing spaces, or a newline.
fn split_units(text: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_space = false;
    for c in text.chars() {
        if c == '\n' || c == '\r' || c == '\u{2028}' {
            if !cur.is_empty() {
                out.push((std::mem::take(&mut cur), false));
            }
            out.push((String::new(), true));
            in_space = false;
            continue;
        }
        if is_space(c) {
            in_space = true;
        } else if in_space {
            out.push((std::mem::take(&mut cur), false));
            in_space = false;
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        out.push((cur, false));
    }
    out
}

/// Size of a text's laid-out content.
#[derive(Debug, Clone, Default)]
pub struct Measure {
    /// Widest line, without trailing spaces.
    pub width: f64,
    /// Sum of the line heights.
    pub height: f64,
    /// First word that is wider than the box on its own (wrapping texts only).
    pub too_wide: Option<(String, f64)>,
    /// First word left alone on the last line of a paragraph that wraps,
    /// after a line of two words or more (an orphan).
    pub orphan: Option<String>,
}

pub fn layout(shape: &Shape, res: &dyn Resources) -> Vec<PositionData> {
    run(shape, res).0
}

/// Measure a text's content as it would be laid out in its box.
pub fn measure(shape: &Shape, res: &dyn Resources) -> Measure {
    run(shape, res).1
}

fn run(shape: &Shape, res: &dyn Resources) -> (Vec<PositionData>, Measure) {
    let content = &shape.content;
    let root_chain = [content];
    let vertical_align = lookup(&root_chain, "verticalAlign")
        .and_then(value_str)
        .unwrap_or_else(|| "top".into());

    let mut styles: Vec<Style> = Vec::new();
    let mut paragraphs: Vec<Paragraph> = Vec::new();

    let measure = |st: &Style, text: &str| -> f64 {
        let shaped = res.measure_text(&st.family, &st.weight, &st.style, st.size, text);
        shaped + st.letter_spacing * text.chars().count() as f64
    };

    for set in children(content) {
        let set_paragraphs: Vec<&Value> =
            if set.get("type").and_then(|t| t.as_str()) == Some("paragraph") {
                vec![set]
            } else {
                children(set).collect()
            };
        for para in set_paragraphs {
            let para_chain = [para, set, content];
            let align = lookup(&para_chain, "textAlign")
                .and_then(value_str)
                .unwrap_or_else(|| "left".into());
            styles.push(resolve_style(&para_chain));
            let base_style = styles.len() - 1;
            let mut tokens = Vec::new();
            for leaf in children(para) {
                let chain = [leaf, para, set, content];
                let st = resolve_style(&chain);
                let raw = leaf.get("text").and_then(|t| t.as_str()).unwrap_or("");
                let text = apply_text_transform(raw, st.text_transform.as_deref());
                styles.push(st);
                let si = styles.len() - 1;
                for (unit, hard) in split_units(&text) {
                    if hard {
                        tokens.push(Token {
                            style: si,
                            text: String::new(),
                            width: 0.0,
                            trailing: 0.0,
                            hard_break: true,
                        });
                        continue;
                    }
                    let st = &styles[si];
                    let width = measure(st, &unit);
                    let trimmed = unit.trim_end_matches(is_space);
                    let trailing = if trimmed.len() == unit.len() {
                        0.0
                    } else {
                        width - measure(st, trimmed)
                    };
                    tokens.push(Token {
                        style: si,
                        text: unit,
                        width,
                        trailing,
                        hard_break: false,
                    });
                }
            }
            paragraphs.push(Paragraph {
                align,
                tokens,
                base_style,
            });
        }
    }

    let wrap = shape.grow_type.as_deref() != Some("auto-width");
    let max_width = if wrap {
        shape.width + 0.01
    } else {
        f64::INFINITY
    };

    let mut too_wide = None;
    if wrap {
        for t in paragraphs.iter().flat_map(|p| &p.tokens) {
            let w = t.width - t.trailing;
            if too_wide.is_none() && w > max_width {
                too_wide = Some((t.text.trim_end().to_string(), w));
            }
        }
    }

    // Break into lines.
    let mut lines: Vec<(Line, &str)> = Vec::new();
    let mut orphan = None;
    // The lines a run of text between line breaks wrapped into: a single
    // word on the last one, after a fuller line, is an orphan.
    let mut check_orphan = |run: &[(Line, &str)]| {
        let words = |l: &Line| -> Vec<String> {
            let text: String = l.tokens.iter().map(|t| t.text.as_str()).collect();
            text.split_whitespace().map(str::to_string).collect()
        };
        if let [.., (before, _), (last, _)] = run {
            let last = words(last);
            if orphan.is_none() && last.len() == 1 && words(before).len() >= 2 {
                orphan = last.into_iter().next();
            }
        }
    };
    for p in &paragraphs {
        let mut line = Line {
            tokens: Vec::new(),
            base_style: p.base_style,
        };
        let mut width = 0.0;
        let mut pushed_any = false;
        let mut run_start = lines.len();
        for t in &p.tokens {
            if t.hard_break {
                let base = line.tokens.last().map(|t| t.style).unwrap_or(t.style);
                lines.push((
                    std::mem::replace(
                        &mut line,
                        Line {
                            tokens: Vec::new(),
                            base_style: base,
                        },
                    ),
                    &p.align,
                ));
                if wrap {
                    check_orphan(&lines[run_start..]);
                }
                run_start = lines.len();
                pushed_any = true;
                width = 0.0;
                continue;
            }
            // Penpot's editor uses `white-space: pre-wrap`, where the browser
            // counts a word's trailing space when deciding whether it fits.
            if !line.tokens.is_empty() && width + t.width > max_width {
                let base = line.base_style;
                lines.push((
                    std::mem::replace(
                        &mut line,
                        Line {
                            tokens: Vec::new(),
                            base_style: base,
                        },
                    ),
                    &p.align,
                ));
                pushed_any = true;
                width = 0.0;
            }
            width += t.width;
            line.tokens.push(t);
        }
        if !line.tokens.is_empty() || !pushed_any || p.tokens.last().is_some_and(|t| t.hard_break) {
            lines.push((line, &p.align));
        }
        if wrap {
            check_orphan(&lines[run_start..]);
        }
    }

    // Measure lines (CSS inline box model) and place runs.
    struct Placed {
        top: f64,
        above: f64,
    }
    let metrics = |si: usize| {
        let st = &styles[si];
        let (asc, desc) = res.font_metrics(&st.family, &st.weight, &st.style);
        let (asc, desc) = (asc * st.size, desc * st.size);
        let half_leading = (st.size * st.line_height - (asc + desc)) / 2.0;
        (asc, desc, half_leading)
    };
    let mut placed = Vec::with_capacity(lines.len());
    let mut y = 0.0;
    for (line, _) in &lines {
        let mut style_ids: Vec<usize> = line.tokens.iter().map(|t| t.style).collect();
        if style_ids.is_empty() {
            style_ids.push(line.base_style);
        }
        let (mut above, mut below) = (f64::MIN, f64::MIN);
        for si in style_ids {
            let (asc, desc, hl) = metrics(si);
            above = above.max(hl + asc);
            below = below.max(hl + desc);
        }
        placed.push(Placed { top: y, above });
        y += above + below;
    }
    let total = y;
    let offset_y = match vertical_align.as_str() {
        "center" => (shape.height - total) / 2.0,
        "bottom" => shape.height - total,
        _ => 0.0,
    };

    let mut out = Vec::new();
    let mut widest: f64 = 0.0;
    for ((line, align), pl) in lines.iter().zip(&placed) {
        let content_width: f64 = line.tokens.iter().map(|t| t.width).sum::<f64>()
            - line.tokens.last().map(|t| t.trailing).unwrap_or(0.0);
        widest = widest.max(content_width);
        let avail = if wrap { shape.width } else { content_width };
        let mut x = shape.x
            + match *align {
                "center" => (avail - content_width) / 2.0,
                "right" | "end" => avail - content_width,
                _ => 0.0,
            };
        let baseline = shape.y + offset_y + pl.top + pl.above;

        // Merge consecutive tokens of the same leaf into one run.
        let mut i = 0;
        while i < line.tokens.len() {
            let si = line.tokens[i].style;
            let mut text = String::new();
            let mut width = 0.0;
            while i < line.tokens.len() && line.tokens[i].style == si {
                text.push_str(&line.tokens[i].text);
                width += line.tokens[i].width;
                i += 1;
            }
            let st = &styles[si];
            let (asc, desc, _) = metrics(si);
            out.push(PositionData {
                x,
                y: baseline + desc,
                width,
                height: asc + desc,
                font_family: Some(st.family.clone()),
                font_size: Some(format!("{}px", st.size)),
                font_weight: Some(st.weight.clone()),
                font_style: Some(st.style.clone()),
                text_transform: None,
                text_decoration: st.text_decoration.clone(),
                letter_spacing: Some(format!("{}px", st.letter_spacing)),
                direction: None,
                text,
                fills: st.fills.clone(),
                self_laid_out: true,
            });
            x += width;
        }
    }
    (
        out,
        Measure {
            width: widest,
            height: total,
            too_wide,
            orphan,
        },
    )
}

/// All (family, weight, style) combinations used in a text content tree.
pub fn content_fonts(content: &Value) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    fn walk<'a>(v: &'a Value, chain: &mut Vec<&'a Value>, out: &mut Vec<(String, String, String)>) {
        chain.insert(0, v);
        if v.get("text").is_some() {
            let st = resolve_style(chain);
            out.push((st.family, st.weight, st.style));
        }
        for c in children(v) {
            walk(c, chain, out);
        }
        chain.remove(0);
    }
    walk(content, &mut Vec::new(), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units() {
        let u: Vec<String> = split_units("ab  cd\nef")
            .into_iter()
            .map(|(s, h)| if h { "<br>".into() } else { s })
            .collect();
        assert_eq!(u, vec!["ab  ", "cd", "<br>", "ef"]);
    }
}

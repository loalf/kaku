//! Text shapes: port of `svg_text.cljs`.
//!
//! Penpot stores the editor's text layout in `positionData`: one entry per
//! laid-out run with its baseline position and measured width. Rendering
//! those runs (instead of re-flowing the paragraph tree) keeps line breaks
//! identical to what the user saw in Penpot.

use crate::fonts::RunFont;
use crate::geom::fmt_num;
use crate::model::{Fill, PositionData, Shape};
use crate::xml::{El, Node};

use super::Renderer;

pub fn set_white_fill(shape: &mut Shape) {
    for pd in &mut shape.position_data {
        pd.fills = vec![Fill {
            fill_color: Some("#FFFFFF".into()),
            fill_opacity: Some(1.0),
            ..Default::default()
        }];
    }
}

fn unquote(s: &str) -> &str {
    s.trim().trim_matches(|c| c == '"' || c == '\'')
}

/// First family of a CSS `font-family` list, unquoted.
pub fn primary_family(css: &str) -> String {
    unquote(css.split(',').next().unwrap_or(css)).to_string()
}

pub(super) fn apply_text_transform(text: &str, transform: Option<&str>) -> String {
    match transform {
        Some("uppercase") => text.to_uppercase(),
        Some("lowercase") => text.to_lowercase(),
        Some("capitalize") => {
            let mut out = String::with_capacity(text.len());
            let mut at_start = true;
            for c in text.chars() {
                if at_start && c.is_alphabetic() {
                    out.extend(c.to_uppercase());
                    at_start = false;
                } else {
                    if c.is_whitespace() {
                        at_start = true;
                    } else if c.is_alphanumeric() {
                        at_start = false;
                    }
                    out.push(c);
                }
            }
            out
        }
        _ => text.to_string(),
    }
}

/// `text-decoration` from the browser's computed shorthand, e.g.
/// `"underline solid rgb(0, 0, 0)"`.
fn decoration(css: Option<&str>) -> Option<&'static str> {
    let css = css?;
    if css.contains("underline") {
        Some("underline")
    } else if css.contains("line-through") {
        Some("line-through")
    } else {
        None
    }
}

impl Renderer<'_> {
    pub(super) fn text_shape(&self, shape: &Shape, rid: &str) -> Vec<Node> {
        // Debug aid: KAKU_RELAYOUT=1 ignores stored layouts, so the
        // built-in layout can be checked against Penpot's.
        if shape.position_data.is_empty()
            || (std::env::var_os("KAKU_RELAYOUT").is_some()
                && !shape.position_data[0].self_laid_out)
        {
            return self.text_without_layout(shape, rid);
        }
        let mut group = El::new("g")
            .attr("class", "text-container")
            .attr_opt("transform", shape.transform_str());
        self.add_fill_props(&mut group, shape, 0, rid);

        for (index, data) in shape.position_data.iter().enumerate() {
            let text_el = self.text_run(data, rid, index);
            let mut run_shape = shape.clone();
            run_shape.fills = data.fills.clone();
            run_shape.shadow.clear();
            run_shape.blur = None;
            let run_rid = format!("{rid}-{index}");
            let defs = self.fills_defs(&run_shape, &run_rid);
            if !defs.is_empty() {
                group.push(El::new("defs").child_nodes(defs));
            }
            group.extend(self.shape_custom_strokes(&run_shape, &run_rid, text_el, index));
        }
        vec![group.into()]
    }

    fn text_run(&self, data: &PositionData, rid: &str, index: usize) -> El {
        let rtl = data.direction.as_deref() == Some("rtl");
        let family_css = data.font_family.as_deref().unwrap_or("sourcesanspro");
        let weight = data.font_weight.as_deref().unwrap_or("400");
        let style = data.font_style.as_deref().unwrap_or("normal");
        let family = self
            .res
            .font_family(&primary_family(family_css), weight, style);

        let mut el = El::new("text")
            .attr("x", fmt_num(if rtl { data.x + data.width } else { data.x }))
            .attr("y", fmt_num(data.y))
            .attr("dominant-baseline", "ideographic")
            .attr("xml:space", "preserve");
        if data.width > 0.0 && !data.self_laid_out {
            // Penpot emits lengthAdjust="spacingAndGlyphs". resvg implements
            // that by stretching glyphs while still adding letter-spacing,
            // which overshoots; "spacing" gives the browser's result (the run
            // ends exactly at the measured width) without distorting glyphs.
            // Browsers also add letter-spacing after the last glyph, so the
            // measured width includes one trailing letter-spacing.
            let ls = data
                .letter_spacing
                .as_deref()
                .and_then(|v| v.trim().trim_end_matches("px").parse::<f64>().ok())
                .unwrap_or(0.0);
            let target = data.width - ls;
            if target > 0.0 {
                el.set("textLength", fmt_num(target));
                el.set("lengthAdjust", "spacing");
            }
        }
        el.set_style("font-family", family);
        if let Some(v) = &data.font_size {
            el.set_style("font-size", v);
        }
        el.set_style("font-weight", weight);
        if let Some(d) = decoration(data.text_decoration.as_deref()) {
            el.set_style("text-decoration", d);
        }
        if let Some(v) = &data.letter_spacing {
            el.set_style("letter-spacing", v);
        }
        el.set_style("font-style", style);
        if let Some(v) = &data.direction {
            el.set_style("direction", v);
        }
        el.set_style("white-space", "pre");
        el.set_style("fill", format!("url(#fill-{index}-{rid})"));
        let text = apply_text_transform(&data.text, data.text_transform.as_deref());
        // Characters the font lacks go in a tspan in the font that has
        // them. Left to resvg, a fallback font that has every character of
        // the run would draw all of it.
        let primary = primary_family(family_css);
        for (font, run) in self.res.font_runs(&primary, weight, style, &text) {
            match font {
                RunFont::Fallback(f) => {
                    // The ideographic baseline sits at each font's descent:
                    // put the fallback on the text's own font's baseline.
                    let size = data
                        .font_size
                        .as_deref()
                        .and_then(|v| v.trim().trim_end_matches("px").parse::<f64>().ok())
                        .unwrap_or(14.0);
                    let (_, descent) = self.res.font_metrics(&primary, weight, style);
                    let mut span = El::new("tspan");
                    span.set_style("font-family", format!("\"{f}\""));
                    span.set_style("dominant-baseline", "alphabetic");
                    span.set_style("baseline-shift", format!("{}px", fmt_num(descent * size)));
                    el.push(span.child(Node::Text(run)));
                }
                _ => el.push(Node::Text(run)),
            }
        }
        el
    }

    /// Text without stored layout (imported files, very old files): lay the
    /// paragraph tree out ourselves.
    fn text_without_layout(&self, shape: &Shape, rid: &str) -> Vec<Node> {
        let runs = super::layout::layout(shape, self.res);
        if runs.is_empty() {
            return vec![];
        }
        let mut s = shape.clone();
        s.position_data = runs;
        self.text_shape(&s, rid)
    }
}

/// All (family, weight, style) combinations used by a text shape.
pub fn used_fonts(shape: &Shape) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for pd in &shape.position_data {
        out.push((
            primary_family(pd.font_family.as_deref().unwrap_or("sourcesanspro")),
            pd.font_weight.clone().unwrap_or_else(|| "400".into()),
            pd.font_style.clone().unwrap_or_else(|| "normal".into()),
        ));
    }
    if shape.position_data.is_empty() {
        out.extend(super::layout::content_fonts(&shape.content));
    }
    out
}

/// All text strings in a text shape (laid-out runs or the content tree).
pub fn text_strings(shape: &Shape) -> Vec<String> {
    let mut out: Vec<String> = shape.position_data.iter().map(|p| p.text.clone()).collect();
    fn walk(v: &serde_json::Value, out: &mut Vec<String>) {
        if let Some(t) = v.get("text").and_then(|t| t.as_str()) {
            out.push(t.to_string());
        }
        for c in v
            .get("children")
            .and_then(|c| c.as_array())
            .into_iter()
            .flatten()
        {
            walk(c, out);
        }
    }
    walk(&shape.content, &mut out);
    out
}

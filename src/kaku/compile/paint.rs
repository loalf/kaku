//! Colours, gradients, fills, strokes, shadows and image fills.

use super::options::parse_num;
use super::*;

/// Set the fill of every paragraph and run of a text's content.
pub(super) fn recolor(v: &mut Value, fill: &Value) {
    if v.get("fills").is_some() {
        v["fills"] = json!([fill]);
    }
    if let Some(ch) = v.get_mut("children").and_then(|c| c.as_array_mut()) {
        for c in ch {
            recolor(c, fill);
        }
    }
}

pub(super) fn hex_color(s: &str) -> Option<(String, f64)> {
    let h = s.strip_prefix('#')?;
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let full: String = match h.len() {
        3 | 4 => h.chars().flat_map(|c| [c, c]).collect(),
        6 | 8 => h.to_string(),
        _ => return None,
    };
    let alpha = if full.len() == 8 {
        u8::from_str_radix(&full[6..8], 16).ok()? as f64 / 255.0
    } else {
        1.0
    };
    Some((format!("#{}", full[..6].to_ascii_uppercase()), alpha))
}

pub(super) struct Color {
    pub(super) hex: String,
    pub(super) opacity: f64,
    /// Palette name, when the colour is a library colour used as is.
    pub(super) lib: Option<String>,
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Compiler<'_> {
    /// The token a colour spec links to: `{name}` as is. Explains why
    /// `{name}@0.5` can't stay linked, and points at tokens a literal
    /// colour matches.
    pub(super) fn color_token(&mut self, spec: &str, line: usize) -> Option<String> {
        if let Some(name) = tokens::reference(spec) {
            return Some(name.to_string());
        }
        let base = spec.split('@').next().unwrap_or(spec);
        if let Some(name) = tokens::reference(base) {
            self.note(
                line,
                format!("'{spec}' isn't linked to token {{{name}}}: Penpot applies a token colour with its own opacity (define a token with alpha, e.g. #RRGGBB80)"),
            );
        } else if base.starts_with('#')
            && let Ok(c) = self.color(spec, line)
        {
            let names = self.tokens.colors_matching(&c.hex, c.opacity);
            if let Some(first) = names.first() {
                self.note(
                    line,
                    format!(
                        "'{spec}' is the value of token {{{first}}}: write {{{first}}} to link it"
                    ),
                );
            }
        }
        None
    }

    pub(super) fn color(&self, spec: &str, line: usize) -> Result<Color, Diag> {
        let (base, op) = match spec.split_once('@') {
            Some((b, o)) => {
                let o = o.trim_end_matches('%');
                let mut v = parse_num(o).ok_or_else(|| {
                    Diag::error(line, format!("bad opacity in '{spec}' (use e.g. #000@0.2)"))
                })?;
                if spec.ends_with('%') {
                    v /= 100.0;
                }
                if !(0.0..=1.0).contains(&v) {
                    return Err(Diag::error(
                        line,
                        format!("opacity in '{spec}' must be 0..1"),
                    ));
                }
                (b, v)
            }
            None => (spec, 1.0),
        };
        if let Some(name) = tokens::reference(base) {
            return match self.token(name, "fill", line)? {
                Resolved::Color(hex, a) => Ok(Color {
                    hex: hex.clone(),
                    opacity: a * op,
                    lib: None,
                }),
                _ => Err(Diag::error(line, format!("'{{{name}}}' is not a colour"))),
            };
        }
        if base.starts_with('#') {
            return match hex_color(base) {
                Some((hex, a)) => Ok(Color {
                    hex,
                    opacity: a * op,
                    lib: None,
                }),
                None => Err(Diag::error(
                    line,
                    format!("bad colour '{base}' (use #RGB, #RRGGBB or #RRGGBBAA)"),
                )),
            };
        }
        if let Some((value, _)) = self.doc.palette.get(base) {
            let inner = self.color(value, line)?;
            return Ok(Color {
                hex: inner.hex,
                opacity: inner.opacity * op,
                lib: (!spec.contains('@')).then(|| base.to_string()),
            });
        }
        match base {
            "white" => Ok(Color {
                hex: "#FFFFFF".into(),
                opacity: op,
                lib: None,
            }),
            "black" => Ok(Color {
                hex: "#000000".into(),
                opacity: op,
                lib: None,
            }),
            _ => {
                // A token name written without braces.
                let mut tokens: Vec<&str> = self
                    .tokens
                    .map
                    .iter()
                    .filter(|(k, (ty, _))| {
                        ty.keyword == "color"
                            && (k.as_str() == base || k.ends_with(&format!(".{base}")))
                    })
                    .map(|(k, _)| k.as_str())
                    .collect();
                tokens.sort();
                if let Some(t) = tokens.first() {
                    return Err(Diag::error(
                        line,
                        format!("unknown colour or word '{base}': to use the token, write {{{t}}}"),
                    ));
                }
                let mut names: Vec<&str> = self.doc.palette.keys().map(String::as_str).collect();
                names.sort();
                let known = if names.is_empty() {
                    "no palette defined".to_string()
                } else {
                    format!("palette has: {}", names.join(", "))
                };
                Err(Diag::error(
                    line,
                    format!("unknown colour or word '{base}' ({known})"),
                ))
            }
        }
    }

    pub(super) fn gradient(&self, spec: &str, line: usize) -> Result<Value, Diag> {
        let radial = spec.starts_with("radial(");
        let inner = &spec[spec.find('(').unwrap() + 1..spec.len() - 1];
        let mut parts: Vec<&str> = inner
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let mut angle = 180.0;
        if !radial
            && let Some(a) = parts
                .last()
                .and_then(|s| parse_num(s.trim_end_matches("deg")))
        {
            angle = a;
            parts.pop();
        }
        if parts.len() < 2 {
            return Err(Diag::error(
                line,
                format!("gradient '{spec}' needs at least two colours, e.g. linear(#fff,#000,90)"),
            ));
        }
        let n = parts.len();
        let mut stops = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            let c = self.color(p, line)?;
            stops.push(
                json!({"color": c.hex, "opacity": c.opacity, "offset": i as f64 / (n - 1) as f64}),
            );
        }
        let g = if radial {
            json!({"type": "radial", "startX": 0.5, "startY": 0.5, "endX": 0.5, "endY": 1.0, "width": 1.0, "stops": stops})
        } else {
            // CSS angle: 0 = to top, 90 = to right, 180 = to bottom.
            let (s, c) = angle.to_radians().sin_cos();
            let (vx, vy) = (s / 2.0, -c / 2.0);
            json!({"type": "linear", "startX": 0.5 - vx, "startY": 0.5 - vy, "endX": 0.5 + vx,
                   "endY": 0.5 + vy, "width": 1.0, "stops": stops})
        };
        Ok(json!({"fillOpacity": 1, "fillColorGradient": g}))
    }

    /// `None` for `none`.
    pub(super) fn fill(&self, spec: &str, line: usize) -> Result<Option<Value>, Diag> {
        if spec == "none" {
            return Ok(None);
        }
        if (spec.starts_with("linear(") || spec.starts_with("radial(")) && spec.ends_with(')') {
            return self.gradient(spec, line).map(Some);
        }
        let c = self.color(spec, line)?;
        Ok(Some(self.color_fill(&c)))
    }

    pub(super) fn lib_color_id(&self, name: &str) -> String {
        make_id(&format!("{}|color|{name}", self.file_id))
    }

    /// A solid fill, linked to the library colour it came from.
    pub(super) fn color_fill(&self, c: &Color) -> Value {
        let mut f = json!({"fillColor": c.hex, "fillOpacity": c.opacity});
        if let Some(l) = &c.lib {
            f["fillColorRefId"] = json!(self.lib_color_id(l));
            f["fillColorRefFile"] = json!(self.file_id);
        }
        f
    }

    /// A stroke, and the tokens its colour and width link to.
    pub(super) fn stroke(
        &mut self,
        spec: &str,
        closed: bool,
        line: usize,
    ) -> Result<(Value, Option<String>, Option<String>), Diag> {
        let mut parts = spec.split('/');
        let color_spec = parts.next().unwrap_or("");
        let color = self.color(color_spec, line)?;
        let color_token = self.color_token(color_spec, line);
        let (width, width_token) = match parts.next() {
            Some(w) => self
                .num_or_token(w, "stroke-width", line)?
                .filter(|(w, _)| *w >= 0.0)
                .ok_or_else(|| {
                    Diag::error(
                        line,
                        format!("bad stroke width in '{spec}' (use colour/width, e.g. #000/2)"),
                    )
                })?,
            None => (1.0, None),
        };
        let align = match parts.next() {
            Some(a @ ("inner" | "outer" | "center")) => a,
            Some(other) => {
                return Err(Diag::error(
                    line,
                    format!("stroke alignment '{other}' must be inner, outer or center"),
                ));
            }
            None if closed => "inner",
            None => "center",
        };
        if parts.next().is_some() {
            return Err(Diag::error(
                line,
                format!("too many parts in stroke '{spec}'"),
            ));
        }
        let mut s = json!({"strokeColor": color.hex, "strokeOpacity": color.opacity, "strokeWidth": width,
                           "strokeAlignment": align, "strokeStyle": "solid"});
        if let Some(l) = &color.lib {
            s["strokeColorRefId"] = json!(self.lib_color_id(l));
            s["strokeColorRefFile"] = json!(self.file_id);
        }
        Ok((s, color_token, width_token))
    }

    pub(super) fn shadow(&self, spec: &str, inner: bool, line: usize) -> Result<Value, Diag> {
        let parts: Vec<&str> = spec.split(',').map(str::trim).collect();
        let mut nums = Vec::new();
        let mut rest = Vec::new();
        for p in &parts {
            match parse_num(p) {
                Some(v) if rest.is_empty() && nums.len() < 4 => nums.push(v),
                _ => rest.push(*p),
            }
        }
        if nums.len() < 2 || rest.len() > 1 {
            return Err(Diag::error(
                line,
                format!(
                    "bad shadow '{spec}' (use X,Y,BLUR[,SPREAD][,COLOUR], e.g. 0,4,12,#000@0.2)"
                ),
            ));
        }
        let color = match rest.first() {
            Some(c) => self.color(c, line)?,
            None => Color {
                hex: "#000000".into(),
                opacity: 0.2,
                lib: None,
            },
        };
        Ok(json!({
            "style": if inner { "inner-shadow" } else { "drop-shadow" },
            "offsetX": nums[0], "offsetY": nums[1],
            "blur": nums.get(2).copied().unwrap_or(0.0),
            "spread": nums.get(3).copied().unwrap_or(0.0),
            "hidden": false,
            "color": {"color": color.hex, "opacity": color.opacity},
        }))
    }

    pub(super) fn image_fill(
        &mut self,
        src: &str,
        keep_ratio: bool,
        line: usize,
    ) -> Result<Value, Diag> {
        // Relative to the file the line is in: the drawing, or an imported one.
        let dir = self.doc.sources.dir(line).unwrap_or(self.ctx.base_dir);
        let path = dir.join(src);
        let (id, w, h, mime) = match self.media_paths.get(&path) {
            Some(m) => m.clone(),
            None => {
                let m = self.read_image(&path, src, line)?;
                self.media_paths.insert(path, m.clone());
                m
            }
        };
        let name = Path::new(src)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        Ok(
            json!({"fillOpacity": 1, "fillImage": {"id": id, "width": w, "height": h, "mtype": mime,
                                                  "name": name, "keepAspectRatio": keep_ratio}}),
        )
    }

    /// The media for the image at `path` (written `src`), added to the file
    /// unless an image with the same content already was.
    fn read_image(&mut self, path: &Path, src: &str, line: usize) -> Result<MediaRef, Diag> {
        let bytes = std::fs::read(path).map_err(|e| {
            Diag::error(line, format!("cannot read image '{}': {e}", path.display()))
        })?;
        let hash = hex(&Blake2b::<U32>::digest(&bytes));
        Ok(match self.media_ids.get(&hash) {
            Some(m) => m.clone(),
            None => {
                let reader = image::ImageReader::new(Cursor::new(&bytes))
                    .with_guessed_format()
                    .map_err(|e| Diag::error(line, format!("cannot read image '{src}': {e}")))?;
                let (mime, ext) = match reader.format() {
                    Some(image::ImageFormat::Png) => ("image/png", "png"),
                    Some(image::ImageFormat::Jpeg) => ("image/jpeg", "jpg"),
                    Some(image::ImageFormat::WebP) => ("image/webp", "webp"),
                    _ => {
                        return Err(Diag::error(
                            line,
                            format!("'{src}' is not a PNG, JPEG or WebP image"),
                        ));
                    }
                };
                let (w, h) = reader
                    .into_dimensions()
                    .map_err(|e| Diag::error(line, format!("cannot read image '{src}': {e}")))?;
                let media_id = make_id(&format!("media|{hash}"));
                let storage_id = make_id(&format!("storage|{hash}"));
                let name = Path::new(src)
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "image".into());
                self.media.push(BuiltMedia {
                    media: json!({"id": media_id, "name": name, "width": w, "height": h, "mtype": mime,
                                  "mediaId": storage_id, "isLocal": true}),
                    object: json!({"id": storage_id, "size": bytes.len(), "contentType": mime,
                                   "bucket": "file-media-object", "hash": format!("blake2b:{hash}")}),
                    storage_id,
                    ext,
                    bytes,
                });
                let entry = (media_id, w, h, mime);
                self.media_ids.insert(hash, entry.clone());
                entry
            }
        })
    }
}

//! `kaku token`: a drawing's design tokens, and a change to one of their
//! values written back where it is defined.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::Value;

use ::kaku::kaku::tokens::{self, Override};
use ::kaku::open::Input;
use ::kaku::token_list;

use super::args::{FontArgs, TokensFormat};
use super::input::failed;

pub(crate) fn token_cmd(
    input: &Input,
    set: Option<&Override>,
    write: bool,
    format: TokensFormat,
    fonts: &FontArgs,
) -> Result<()> {
    if !input.is_kaku() {
        bail!(
            "token reads .kaku drawings, and {} is not one",
            input.label()
        );
    }
    let mut doc = input.load()?.map_err(|d| failed(input, d))?;
    let out = match set {
        None => {
            let unmatched = tokens::apply(&mut doc.token_sets, &fonts.token);
            if let Some(msg) = unmatched.first() {
                bail!("--token: {msg}");
            }
            let mut list = token_list::list(&doc, &fonts.theme);
            match format {
                TokensFormat::Json => {
                    absolute_files(&mut list);
                    format!("{list}\n")
                }
                TokensFormat::Text => text(&list, input.base_dir()),
            }
        }
        Some(o) => {
            let read = |file: Option<&str>| match file {
                None => input.read_text().map_err(|e| format!("{e:#}")),
                Some(f) => std::fs::read_to_string(f).map_err(|e| format!("cannot read {f}: {e}")),
            };
            let edit = token_list::plan_edit(&doc, o, &read).map_err(|e| anyhow::anyhow!(e))?;
            if write {
                let path: PathBuf = match &edit.file {
                    Some(f) => f.into(),
                    None => match input.path() {
                        Some(p) if !input.is_stdin() => p.to_path_buf(),
                        _ => bail!("--write needs the drawing as a file, not standard input"),
                    },
                };
                let source = std::fs::read_to_string(&path)
                    .with_context(|| format!("cannot read {}", path.display()))?;
                let changed = edit.apply(&source).map_err(|e| anyhow::anyhow!(e))?;
                std::fs::write(&path, changed)
                    .with_context(|| format!("cannot write {}", path.display()))?;
                change(input, &edit)
            } else if format == TokensFormat::Json {
                let mut json = edit.to_json();
                absolute(&mut json["file"]);
                format!("{json}\n")
            } else {
                change(input, &edit)
            }
        }
    };
    use std::io::Write;
    let _ = std::io::stdout().lock().write_all(out.as_bytes());
    Ok(())
}

/// Imported files as absolute paths, which an editor can open whatever its
/// current folder.
fn absolute_files(list: &mut Value) {
    if let Some(tokens) = list["tokens"].as_array_mut() {
        for t in tokens {
            if let Some(defs) = t["defs"].as_array_mut() {
                for d in defs {
                    absolute(&mut d["file"]);
                }
            }
        }
    }
}

/// The change for people: `FILE:LINE: before → after`.
fn change(input: &Input, edit: &token_list::Edit) -> String {
    let file = match &edit.file {
        Some(f) => shown_path(f, input.base_dir()),
        None => input.label(),
    };
    if edit.before.is_empty() {
        format!("{file}:{}: adds {}\n", edit.line, edit.text.trim())
    } else {
        format!("{file}:{}: {} → {}\n", edit.line, edit.before, edit.text)
    }
}

/// An imported file as a path from the drawing's folder, when it is in it;
/// else as it is given.
fn shown_path(file: &str, base: &Path) -> String {
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    match abs(Path::new(file)).strip_prefix(abs(base)) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel.display().to_string(),
        _ => file.to_string(),
    }
}

fn absolute(file: &mut Value) {
    if let Some(f) = file.as_str()
        && let Ok(p) = std::path::absolute(Path::new(f))
    {
        *file = p.display().to_string().into();
    }
}

/// The tokens as lines for people: name, type, value in the theme shown
/// (as written too, when it refers to other tokens), and where each value
/// is written.
fn text(list: &Value, base: &Path) -> String {
    let tokens = list["tokens"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    if tokens.is_empty() {
        return "no tokens\n".into();
    }
    fn one(v: &Value) -> String {
        match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.as_f64().map_or(n.to_string(), ::kaku::geom::fmt_num),
            Value::Null => "?".into(),
            v => v.to_string(),
        }
    }
    // `{ref} → value` where the value written is a reference.
    fn shown(written: Option<&Value>, value: &Value) -> String {
        match written.and_then(Value::as_str) {
            Some(w) if w.contains('{') => format!("{w} → {}", one(value)),
            _ => one(value),
        }
    }
    let show = |written: &Value, v: &Value| match v {
        Value::Object(m) => m
            .iter()
            .map(|(k, v)| {
                let w = written.get(k).and_then(Value::as_str);
                match w {
                    Some(w) if w.contains('{') => format!("{k}={w}→{}", one(v)),
                    _ => format!("{k}={}", one(v)),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
        v => shown(Some(written), v),
    };
    let width = tokens
        .iter()
        .filter_map(|t| t["name"].as_str())
        .map(str::len)
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    if let Some(shown) = list["shown"].as_array()
        && !shown.is_empty()
    {
        let names: Vec<&str> = shown.iter().filter_map(Value::as_str).collect();
        out.push_str(&format!("theme {}\n", names.join(", ")));
    }
    for t in tokens {
        let name = t["name"].as_str().unwrap_or_default();
        let ty = t["type"].as_str().unwrap_or_default();
        let value = match t["error"].as_str() {
            Some(e) => format!("error: {e}"),
            None => show(&t["written"], &t["value"]),
        };
        let places: Vec<String> = t["defs"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .map(|d| {
                let at = match d["file"].as_str() {
                    Some(f) => format!("{}:{}", shown_path(f, base), d["line"]),
                    None => format!("line {}", d["line"]),
                };
                format!("{} {at}", d["set"].as_str().unwrap_or_default())
            })
            .collect();
        out.push_str(&format!(
            "{name:width$}  {ty:<16} {value}  ({})\n",
            places.join("; ")
        ));
    }
    out
}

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
            absolute_files(&mut list);
            match format {
                TokensFormat::Json => format!("{list}\n"),
                TokensFormat::Text => text(&list),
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
                format!("{}:{}: {}\n", path.display(), edit.line, o.value)
            } else {
                let mut json = edit.to_json();
                absolute(&mut json["file"]);
                format!("{json}\n")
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

fn absolute(file: &mut Value) {
    if let Some(f) = file.as_str()
        && let Ok(p) = std::path::absolute(Path::new(f))
    {
        *file = p.display().to_string().into();
    }
}

/// The tokens as lines for people: name, type, value in the theme shown,
/// and where each value is written.
fn text(list: &Value) -> String {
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
    let show = |v: &Value| match v {
        Value::Object(m) => m
            .iter()
            .map(|(k, v)| format!("{k}={}", one(v)))
            .collect::<Vec<_>>()
            .join(" "),
        v => one(v),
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
            None => show(&t["value"]),
        };
        let places: Vec<String> = t["defs"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .map(|d| {
                let at = match d["file"].as_str() {
                    Some(f) => format!("{f}:{}", d["line"]),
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

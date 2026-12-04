//! `kaku lint` and `kaku check`.

use std::collections::HashMap;
use std::process::ExitCode;

use anyhow::{Result, bail};

use ::kaku::diag::{Diag, Level};
use ::kaku::{diag, lint};

use super::args::{DEFAULT_PREVIEW, FontArgs, LintFormat, OutputArgs};
use super::input::{Input, Opened, Res, build_kaku, collect_fonts, fonts_for, is_dash};
use super::render::render;

/// What linting a file found.
pub(crate) struct Linted {
    /// The findings, sorted; without hints when they were left out.
    pub(crate) diags: Vec<Diag>,
    /// The file and its fonts, ready to render; `None` when it did not
    /// compile, and then the findings are the errors that stopped it.
    pub(crate) opened: Option<Opened>,
}

/// Lint `input`. Font warnings are printed when `show_font_warnings`.
pub(crate) fn lint_input(
    input: &Input,
    no_hints: bool,
    fonts: &FontArgs,
    show_font_warnings: bool,
) -> Result<Linted> {
    fonts.check()?;
    let (
        Opened {
            doc,
            fonts: compiled_fonts,
            origins,
        },
        notes,
    ) = if input.is_kaku() {
        match build_kaku(input, fonts, show_font_warnings)? {
            Ok(drawing) => drawing.open(),
            Err(mut diags) => {
                diag::sort(&mut diags);
                return Ok(Linted {
                    diags,
                    opened: None,
                });
            }
        }
    } else {
        let opened = Opened {
            doc: input.open_penpot()?,
            fonts: None,
            origins: HashMap::new(),
        };
        (opened, Vec::new())
    };

    let mut used = Vec::new();
    let mut fallbacks: Vec<&'static str> = Vec::new();
    for info in doc.pages() {
        let page = doc.load_page(info)?;
        let (u, f) = collect_fonts(&page, None);
        used.extend(u);
        for f in f {
            if !fallbacks.contains(&f) {
                fallbacks.push(f);
            }
        }
    }
    used.sort();
    used.dedup();
    let (loaded, fresh) = fonts_for(input, compiled_fonts, &used, &fallbacks, fonts);
    if show_font_warnings && fresh && !input.is_kaku() {
        for w in &loaded.warnings {
            eprintln!("warning: {w}");
        }
    }
    let res = Res {
        doc: Some(&doc),
        fonts: &loaded,
    };
    let mut diags = lint::lint(&doc, &origins, &res)?;
    diags.extend(notes);
    diag::sort(&mut diags);
    if no_hints {
        diags.retain(|d| d.level != Level::Hint);
    }
    Ok(Linted {
        diags,
        opened: Some(Opened {
            doc,
            fonts: Some(loaded),
            origins,
        }),
    })
}

/// Lint `input` and print the findings and a summary. Returns whether it
/// passed (no errors; no warnings either with `strict`) and, when it
/// compiled, the file and its fonts, ready to render.
pub(crate) fn lint_report(
    input: &Input,
    strict: bool,
    no_hints: bool,
    format: LintFormat,
    fonts: &FontArgs,
) -> Result<(bool, Option<Opened>)> {
    let Linted { diags, opened } = lint_input(input, no_hints, fonts, true)?;
    let compiled = opened.is_some();
    print_lint(
        &diags,
        &input.label(),
        format,
        compiled,
        compiled && !no_hints,
    );
    let count = |l: Level| diags.iter().filter(|d| d.level == l).count();
    let passed = compiled && count(Level::Error) == 0 && !(strict && count(Level::Warning) > 0);
    Ok((passed, opened))
}

/// Print lint findings and their summary as `format` says. `compiled` is
/// false when the findings are the compile errors that stopped the lint;
/// `with_hints` whether the summary counts hints.
pub(crate) fn print_lint(
    diags: &[Diag],
    label: &str,
    format: LintFormat,
    compiled: bool,
    with_hints: bool,
) {
    let count = |l: Level| diags.iter().filter(|d| d.level == l).count();
    let (errors, warnings, hints) = (
        count(Level::Error),
        count(Level::Warning),
        count(Level::Hint),
    );
    match format {
        LintFormat::Json => {
            let findings: Vec<serde_json::Value> = diags
                .iter()
                .map(|d| {
                    serde_json::json!({
                        "line": d.line,
                        "level": d.level.to_string(),
                        "layer": d.layer(),
                        "message": d.msg,
                    })
                })
                .collect();
            let report = serde_json::json!({
                "file": label,
                "compiled": compiled,
                "findings": findings,
                "errors": errors,
                "warnings": warnings,
                "hints": hints,
            });
            println!("{report}");
        }
        LintFormat::Text => {
            for d in diags {
                println!("{}", d.format(label));
            }
            let plural = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
            if diags.is_empty() {
                println!("no issues found");
            } else if !compiled {
                println!("{}", plural(errors, "error"));
            } else {
                let mut parts = vec![plural(errors, "error"), plural(warnings, "warning")];
                if with_hints {
                    parts.push(plural(hints, "hint"));
                }
                println!("{}", parts.join(", "));
            }
        }
    }
}

pub(crate) fn lint_cmd(
    input: &Input,
    strict: bool,
    no_hints: bool,
    format: LintFormat,
    fonts: &FontArgs,
) -> Result<ExitCode> {
    let (passed, _) = lint_report(input, strict, no_hints, format, fonts)?;
    Ok(if passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Lint, then render a preview only if the lint passed: one process, one
/// compilation and one font load.
pub(crate) fn check_cmd(
    input: &Input,
    strict: bool,
    no_hints: bool,
    full_size: bool,
    out: &OutputArgs,
    fonts: &FontArgs,
) -> Result<ExitCode> {
    out.check()?;
    if out.export.as_deref().is_some_and(is_dash) {
        bail!("check prints its report on standard output; export to a file, or use `kaku -e -`");
    }
    let (passed, opened) = lint_report(input, strict, no_hints, LintFormat::Text, fonts)?;
    let Some(opened) = opened.filter(|_| passed) else {
        println!(
            "not rendered: fix the errors{} first",
            if strict { " and warnings" } else { "" }
        );
        return Ok(ExitCode::FAILURE);
    };
    let preview = if full_size {
        None
    } else {
        Some(out.preview.unwrap_or(DEFAULT_PREVIEW))
    };
    let written = render(input, opened, true, out, preview, fonts)?;
    println!("wrote {written}");
    for line in &written.report {
        println!("{line}");
    }
    Ok(ExitCode::SUCCESS)
}

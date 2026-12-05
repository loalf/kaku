//! Reading the input named on the command line (a file, or `-` for
//! standard input), writing output (a file, or `-` for standard output),
//! and opening the input with its errors printed. The opening itself is
//! the library's ([`kaku::open`]).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use ::kaku::diag::{self, Diag};
use ::kaku::open::{self, Drawing, Input, Opened};

use super::args::StdinArgs;

/// The path that stands for standard input or output.
pub(crate) fn is_dash(path: &Path) -> bool {
    path.as_os_str() == "-"
}

/// The input `arg` names: a file, or standard input (`-`), read now.
pub(crate) fn read_input(arg: &Path, stdin: &StdinArgs) -> Result<Input> {
    if !is_dash(arg) {
        if stdin.stdin_filename.is_some() {
            bail!("--stdin-filename only applies when the input is `-`");
        }
        return Ok(Input::file(arg));
    }
    use std::io::Read;
    let mut bytes = Vec::new();
    std::io::stdin()
        .read_to_end(&mut bytes)
        .context("cannot read standard input")?;
    Ok(Input::bytes(bytes, stdin.stdin_filename.clone()))
}

/// Write `bytes` to `path`, or to standard output when it is `-`.
pub(crate) fn write_output(path: &Path, bytes: &[u8]) -> Result<()> {
    if is_dash(path) {
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        out.write_all(bytes)
            .and_then(|_| out.flush())
            .context("cannot write to standard output")
    } else {
        std::fs::write(path, bytes).with_context(|| format!("cannot write {}", path.display()))
    }
}

/// The default output: the input's name with `extension`, in the current
/// directory.
pub(crate) fn default_output(input: &Input, extension: &str) -> PathBuf {
    PathBuf::from(format!("{}.{extension}", input.stem()))
}

/// Print a warning that doesn't stop the command.
pub(crate) fn warn(w: &str) {
    eprintln!("warning: {w}");
}

pub(crate) fn print_diags(diags: &[Diag], file: &str) {
    for d in diags {
        eprintln!("{}", d.format(file));
    }
}

/// The errors that stopped a drawing, printed and turned into an error.
pub(crate) fn failed(input: &Input, mut diags: Vec<Diag>) -> anyhow::Error {
    diag::sort(&mut diags);
    let label = input.label();
    print_diags(&diags, &label);
    anyhow::anyhow!(
        "{} error{} in {label}",
        diags.len(),
        if diags.len() == 1 { "" } else { "s" },
    )
}

/// Compile a .kaku drawing, with its errors printed and turned into an
/// error, and its font warnings printed when `show_font_warnings`.
pub(crate) fn build_kaku_or_fail(
    input: &Input,
    opts: &open::Options,
    show_font_warnings: bool,
) -> Result<Drawing> {
    let mut sink = |w: &str| {
        if show_font_warnings {
            warn(w);
        }
    };
    open::compile(input, opts, &mut sink)?.map_err(|diags| failed(input, diags))
}

/// Compile a .kaku drawing, or open a .penpot file, with a drawing's errors
/// printed and turned into an error.
pub(crate) fn open_input(input: &Input, opts: &open::Options) -> Result<Opened> {
    open::open(input, opts)?.map_err(|diags| failed(input, diags))
}

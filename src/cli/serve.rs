//! `kaku serve`: the preview of a drawing in the browser, redrawn whenever
//! its file changes. The server is the library's ([`kaku::serve`]).

use std::io::Write;
use std::path::Path;

use anyhow::{Result, bail};

use ::kaku::serve::Server;

use super::args::FontArgs;
use super::input::{is_dash, warn};

/// Serve `path` on 127.0.0.1 until interrupted, and open it in the browser
/// unless `no_open`; as SVG when `svg`.
pub(crate) fn serve_cmd(
    path: &Path,
    port: u16,
    no_open: bool,
    svg: bool,
    fonts: &FontArgs,
) -> Result<()> {
    if is_dash(path) {
        bail!("serve redraws a file when it changes: give its path, not `-`");
    }
    if !path.is_file() {
        bail!("cannot read {}: no such file", path.display());
    }
    fonts.check()?;
    let server = Server::bind(path, fonts.open_options(), port, Box::new(warn))?.with_svg(svg);
    let url = server.url();
    println!("Showing {} at {url}", path.display());
    println!("It redraws when the file changes. Press Ctrl+C to stop.");
    std::io::stdout().flush().ok();
    if !no_open && let Err(e) = open_browser(&url) {
        eprintln!("warning: cannot open a browser ({e}); open {url} yourself");
    }
    server.run();
    Ok(())
}

/// Open `url` in the default browser.
fn open_browser(url: &str) -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    let mut cmd = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    } else {
        Command::new("xdg-open")
    };
    let mut child = cmd
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Reap it whenever it ends: some openers wait for the browser.
    std::thread::spawn(move || child.wait());
    Ok(())
}

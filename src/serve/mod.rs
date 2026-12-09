//! A drawing's preview, served on 127.0.0.1 and redrawn whenever its file
//! changes: what `kaku serve` shows in the browser and kaku-viewer in its
//! windows.
//!
//! The page is the VS Code extension's preview: `web/` has copies of its
//! files (`scripts/sync-docs.sh` keeps them), and `web/host.js` stands in
//! for VS Code, asking this server for what the extension asks the CLI.
//!
//! Its right-click menu exports a layer as an image, or the drawing for
//! Penpot or Figma. An app gives the server a [`Saver`], which asks where
//! to save (a save dialog) and shows the file saved; without one, as in
//! `kaku serve`, the page downloads the export instead.

mod http;

use std::collections::HashSet;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use base64::Engine;

use crate::diag::{self, Diag, Level};
use crate::export::Format;
use crate::fonts::list as font_list;
use crate::geom::Rect;
use crate::kaku::tokens::Override;
use crate::lint::{self, Linted};
use crate::open::{self, Input};
use crate::token_list;
use crate::{figma, penpot, picture};
use http::{Request, Response};

/// Image pixels per canvas unit, and the longest side in pixels: the
/// extension's defaults (`kaku.preview.scale`, `kaku.preview.maxSize`).
const SCALE: f64 = 2.0;
const MAX_SIZE: u32 = 4000;
/// How often the file is looked at for changes.
const POLL: Duration = Duration::from_millis(200);
/// How long an event stream stays quiet before a keep-alive, which also
/// finds out that the page has gone.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// The page's files: name, type, content.
const ASSETS: &[(&str, &str, &str)] = &[
    ("host.js", JS, include_str!("web/host.js")),
    ("host.css", CSS, include_str!("web/host.css")),
    ("layers.js", JS, include_str!("web/layers.js")),
    ("viewport.js", JS, include_str!("web/viewport.js")),
    ("tokens.js", JS, include_str!("web/tokens.js")),
    ("preview.js", JS, include_str!("web/preview.js")),
    ("preview.css", CSS, include_str!("web/preview.css")),
];
const JS: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const BODY: &str = include_str!("web/preview.html");

/// What a server does with a warning that doesn't stop a render, such as
/// a font that could not be found. Each is given once.
pub type Warn = Box<dyn Fn(&str) + Send + Sync>;

/// How an app saves what the page exports.
pub trait Saver: Send + Sync {
    /// Where to save a file suggested as `name`, starting in `folder`
    /// (a save dialog); `None` when the user cancels.
    fn choose(&self, folder: &Path, name: &str) -> Option<PathBuf>;
    /// Show a file that was saved, in the file manager.
    fn reveal(&self, path: &Path);
}

/// What the page's menu exports: a layer as an image, or the drawing as a
/// .penpot file or as JSON for the Figma plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Export {
    Image(Format),
    Penpot,
    Figma,
}

impl Export {
    /// As the page names it: `png`, `jpeg`, `svg`, `penpot` or `figma`.
    pub fn parse(s: &str) -> Option<Export> {
        Some(match s {
            "png" => Export::Image(Format::Png),
            "jpeg" => Export::Image(Format::Jpeg),
            "svg" => Export::Image(Format::Svg),
            "penpot" => Export::Penpot,
            "figma" => Export::Figma,
            _ => return None,
        })
    }

    pub fn extension(self) -> &'static str {
        match self {
            Export::Image(f) => f.extension(),
            Export::Penpot => "penpot",
            Export::Figma => "figma.json",
        }
    }

    fn mime(self) -> &'static str {
        match self {
            Export::Image(Format::Png) => "image/png",
            Export::Image(Format::Jpeg) => "image/jpeg",
            Export::Image(Format::Svg) => "image/svg+xml",
            Export::Image(_) | Export::Penpot => "application/octet-stream",
            Export::Figma => "application/json",
        }
    }
}

/// A file name for an export of `name` (a layer's, or the drawing's):
/// without the characters file systems refuse, and never empty.
pub fn export_name(name: &str, extension: &str) -> String {
    let base: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let base = base.trim_matches(|c: char| c.is_whitespace() || c == '.');
    format!(
        "{}.{extension}",
        if base.is_empty() { "layer" } else { base }
    )
}

/// A drawing's preview, listening on 127.0.0.1 but not yet answering.
pub struct Server {
    shared: Arc<Shared>,
    listener: TcpListener,
}

/// A server answering in the background; dropping it stops it.
pub struct Handle {
    shared: Arc<Shared>,
}

struct Shared {
    path: PathBuf,
    port: u16,
    /// How to open the file; the page picks the theme.
    opts: open::Options,
    /// The `Host` values the page is asked for under: others are refused,
    /// so that no web site can read the drawing through a rebound name.
    hosts: [String; 2],
    /// Counts the changes to the file and the files it imports.
    version: Mutex<u64>,
    changed: Condvar,
    /// Warnings already given, so that redrawing doesn't repeat them.
    warned: Mutex<HashSet<String>>,
    warn: Warn,
    stopped: AtomicBool,
    /// Asks where exports go; without it, the page downloads them.
    saver: Option<Box<dyn Saver>>,
    /// The files saved, which the page may ask to show.
    saved: Mutex<HashSet<PathBuf>>,
    /// The closer looks asked for, counted: one is drawn at a time, and one
    /// that a newer one replaced while it waited is not drawn at all.
    looks: AtomicU64,
    looking: Mutex<()>,
    /// Send the drawing as SVG, for the page to draw, instead of a PNG
    /// (the default).
    svg: bool,
}

impl Server {
    /// Listen on 127.0.0.1:`port` (any free port when 0) for the preview
    /// of `path`, opened with `opts`; `opts.themes` is the theme shown
    /// first. Warnings go to `warn`.
    pub fn bind(path: &Path, opts: open::Options, port: u16, warn: Warn) -> Result<Server> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .with_context(|| format!("cannot listen on 127.0.0.1:{port}"))?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared {
            path: path.to_path_buf(),
            port,
            opts,
            hosts: [format!("127.0.0.1:{port}"), format!("localhost:{port}")],
            version: Mutex::new(0),
            changed: Condvar::new(),
            warned: Mutex::new(HashSet::new()),
            warn,
            stopped: AtomicBool::new(false),
            saver: None,
            saved: Mutex::new(HashSet::new()),
            looks: AtomicU64::new(0),
            looking: Mutex::new(()),
            svg: true,
        });
        Ok(Server { shared, listener })
    }

    /// Save exports where `saver` says, instead of having the page
    /// download them.
    pub fn with_saver(mut self, saver: Box<dyn Saver>) -> Server {
        Arc::get_mut(&mut self.shared)
            .expect("a server not yet answering is its own")
            .saver = Some(saver);
        self
    }

    /// Send the drawing to the page as SVG, with its text as outlines, for
    /// the page to draw at any zoom: no PNG to rasterize, and no closer
    /// looks to render. On unless turned off; off, it is a PNG.
    pub fn with_svg(mut self, svg: bool) -> Server {
        Arc::get_mut(&mut self.shared)
            .expect("a server not yet answering is its own")
            .svg = svg;
        self
    }

    /// The page's address.
    pub fn url(&self) -> String {
        self.shared.url()
    }

    /// Answer until the process ends (or the [`Handle`] of [`Self::spawn`]
    /// is dropped), watching the file.
    pub fn run(self) {
        let watcher = Arc::clone(&self.shared);
        std::thread::spawn(move || watcher.watch());
        for stream in self.listener.incoming() {
            if self.shared.stopped.load(Ordering::SeqCst) {
                break;
            }
            if let Ok(stream) = stream {
                let shared = Arc::clone(&self.shared);
                std::thread::spawn(move || shared.handle(stream));
            }
        }
    }

    /// Answer in the background.
    pub fn spawn(self) -> Handle {
        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || self.run());
        Handle { shared }
    }
}

impl Handle {
    /// The page's address.
    pub fn url(&self) -> String {
        self.shared.url()
    }

    /// The drawing served.
    pub fn path(&self) -> &Path {
        &self.shared.path
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        self.shared.changed.notify_all();
        // Wake the listener, waiting for a connection, to see it is stopped.
        TcpStream::connect(("127.0.0.1", self.shared.port)).ok();
    }
}

/// The file's modification time and size, which change when it is saved.
fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

impl Shared {
    fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    /// The files the drawing is made from: itself, and the files it
    /// imports.
    fn files(&self) -> Vec<PathBuf> {
        let mut files = vec![self.path.clone()];
        files.extend(self.input().imported_files());
        files
    }

    /// Look at the drawing and the files it imports every [`POLL`], and
    /// wake the event streams when one has changed.
    fn watch(&self) {
        let stamps = |files: &[PathBuf]| files.iter().map(|f| stamp(f)).collect::<Vec<_>>();
        let mut files = self.files();
        let mut last = stamps(&files);
        while !self.stopped.load(Ordering::SeqCst) {
            std::thread::sleep(POLL);
            if stamps(&files) != last {
                // Its imports may have changed too.
                files = self.files();
                last = stamps(&files);
                *self.version.lock().unwrap() += 1;
                self.changed.notify_all();
            }
        }
    }

    fn handle(&self, mut stream: TcpStream) {
        stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
        let response = match Request::read(&mut stream) {
            Ok(req) => {
                if req.path == "/api/events" && self.allowed(&req) && req.method == "GET" {
                    return self.events(stream);
                }
                self.respond(&req)
            }
            Err(_) => Response::error(400, "bad request"),
        };
        response.write_to(&mut stream).ok();
    }

    fn allowed(&self, req: &Request) -> bool {
        req.header("host")
            .is_some_and(|h| self.hosts.iter().any(|ok| ok.eq_ignore_ascii_case(h)))
    }

    fn respond(&self, req: &Request) -> Response {
        if !self.allowed(req) {
            return Response::error(403, "the preview answers on 127.0.0.1 only");
        }
        if req.method == "POST" {
            // A header no other page can send without asking first (a CORS
            // preflight, which gets no answer): only the preview's own page
            // saves files.
            if req.header("x-kaku") != Some("1") {
                return Response::error(403, "only the preview page does that");
            }
            return match req.path.as_str() {
                "/api/export" => Response::json(&self.export(req)),
                "/api/reveal" => Response::json(&self.reveal(req.param("path"))),
                "/api/tokens/edit" => Response::json(&self.edit_token(req)),
                "/api/fonts/copy" => Response::json(&self.copy_font(req.param("family"))),
                "/api/fonts/open" => Response::json(&self.open_fonts()),
                _ => Response::error(404, "not found"),
            };
        }
        if req.method != "GET" {
            return Response::error(405, "only GET and POST");
        }
        let opts = self.opts(req);
        match req.path.as_str() {
            "/" => Response::ok("text/html; charset=utf-8", self.page()),
            "/api/render" => Response::json(&self.render(req.param("target"), &opts, None)),
            "/api/detail" => Response::json(&self.detail(req, &opts)),
            "/api/lists" => Response::json(&self.lists(&opts)),
            "/api/lint" => Response::json(&self.lint(&opts)),
            "/api/tokens" => Response::json(&self.tokens(&opts)),
            "/api/fonts" => Response::json(&self.fonts()),
            "/api/fonts/sample" => Response::json(&self.font_sample(req.param("family"))),
            path => match path
                .strip_prefix("/media/")
                .and_then(|name| ASSETS.iter().find(|(n, _, _)| *n == name))
            {
                Some((_, kind, content)) => Response::ok(kind, *content),
                None => Response::error(404, "not found"),
            },
        }
    }

    /// The page: the preview's markup, its styles and scripts, and what
    /// `host.js` needs to know.
    fn page(&self) -> String {
        let name = self.path.file_name().map_or_else(
            || self.path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let path = std::fs::canonicalize(&self.path).unwrap_or_else(|_| self.path.clone());
        let config = serde_json::json!({
            "file": name,
            "path": path.display().to_string(),
            "theme": self.opts.themes.first(),
            "saves": self.saver.is_some(),
            "kaku": self.input().is_kaku(),
        });
        // Inside <script>: a `</script>` in a name mustn't end it.
        let config = config.to_string().replace('<', "\\u003c");
        format!(
            r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'self'; script-src 'self'; connect-src 'self'">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<link rel="stylesheet" href="/media/preview.css">
<link rel="stylesheet" href="/media/host.css">
<title>{title} · kaku</title>
<script id="kaku-config" type="application/json">{config}</script>
</head>
<body>
{BODY}<script src="/media/host.js"></script>
<script src="/media/layers.js"></script>
<script src="/media/viewport.js"></script>
<script src="/media/tokens.js"></script>
<script src="/media/preview.js"></script>
</body>
</html>
"#,
            title = escape_html(&name),
        )
    }

    fn input(&self) -> Input {
        Input::file(&self.path)
    }

    /// How to open the file for a request: its `theme` in place of
    /// `--theme`, and its `token` values (`[SET:]NAME[/PART]=VALUE`, as the
    /// Tokens drawer tries them) after `--token`'s.
    fn opts(&self, req: &Request) -> open::Options {
        let mut tokens = self.opts.tokens.clone();
        tokens.extend(req.params("token").filter_map(|t| Override::parse(t).ok()));
        open::Options {
            themes: req.param("theme").map(String::from).into_iter().collect(),
            tokens,
            ..self.opts.clone()
        }
    }

    /// Give a warning the first time it comes up.
    fn warn(&self, w: &str) {
        if self.warned.lock().unwrap().insert(w.to_string()) {
            (self.warn)(w);
        }
    }

    /// The page or board `target` (the first page with content when
    /// `None`), as a PNG and its layer map, as `kaku -e - --layers` gives
    /// the extension.
    fn render(
        &self,
        target: Option<&str>,
        opts: &open::Options,
        look: Option<(Rect, f64)>,
    ) -> serde_json::Value {
        // Closer looks are of a PNG: an SVG is as sharp at any zoom.
        let svg = self.svg && look.is_none();
        let picture = picture::Options {
            format: if svg { Format::Svg } else { Format::Png },
            outline_text: svg,
            scale: look.map_or(SCALE, |(_, scale)| scale),
            preview: Some(MAX_SIZE),
            node: target.map(String::from),
            crop: look.map(|(area, _)| area),
            // The page's own colour is left out: the canvas shows through.
            background: Some("none".into()),
            ..picture::Options::default()
        };
        let input = self.input();
        let drawn = open::open(&input, opts).and_then(|opened| {
            let opened = match opened {
                Ok(o) => o,
                Err(diags) => return Ok(Err(diags)),
            };
            let drawn =
                picture::draw(&input, opened, &picture, opts, false, &mut |w| self.warn(w))?;
            Ok(Ok(drawn))
        });
        match drawn {
            Ok(Ok(drawn)) => {
                let data = base64::engine::general_purpose::STANDARD.encode(&drawn.bytes);
                if look.is_some() {
                    // Only where it is and how sharp: its layers are the whole's.
                    serde_json::json!({
                        "ok": true,
                        "data": data,
                        "area": {
                            "x": drawn.area.x,
                            "y": drawn.area.y,
                            "width": drawn.area.width,
                            "height": drawn.area.height,
                            "scale": drawn.scale,
                        },
                    })
                } else {
                    serde_json::json!({
                        "ok": true,
                        "format": if svg { "svg" } else { "png" },
                        "data": data,
                        "layers": drawn.layer_map(),
                    })
                }
            }
            Ok(Err(diags)) => self.compile_error(diags),
            Err(e) => serde_json::json!({ "ok": false, "text": format!("{e:#}") }),
        }
    }

    /// A closer look: the area `x`, `y`, `w`, `h` (canvas units) at `scale`
    /// pixels per unit, for the page to lay over the picture it has zoomed in on.
    fn detail(&self, req: &Request, opts: &open::Options) -> serde_json::Value {
        let num = |name: &str| {
            req.param(name)
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite())
        };
        let (Some(x), Some(y), Some(w), Some(h), Some(scale)) =
            (num("x"), num("y"), num("w"), num("h"), num("scale"))
        else {
            return serde_json::json!({ "ok": false, "text": "x, y, w, h and scale are numbers" });
        };
        if w <= 0.0 || h <= 0.0 || scale <= 0.0 {
            return serde_json::json!({ "ok": false, "text": "the area and scale are positive" });
        }
        // The page wants only its latest look: the view has moved on from
        // one that waited for another to be drawn.
        let ticket = self.looks.fetch_add(1, Ordering::SeqCst) + 1;
        let _turn = self.looking.lock().unwrap_or_else(|e| e.into_inner());
        if self.looks.load(Ordering::SeqCst) != ticket {
            return serde_json::json!({ "ok": false, "superseded": true });
        }
        self.render(
            req.param("target"),
            opts,
            Some((Rect::new(x, y, w, h), scale.min(32.0))),
        )
    }

    /// A drawing's compile errors, as the preview's error strip shows them.
    fn compile_error(&self, mut diags: Vec<Diag>) -> serde_json::Value {
        diag::sort(&mut diags);
        let name = self.input().label();
        let text: Vec<String> = diags.iter().map(|d| d.format(&name)).collect();
        let errors: Vec<&Diag> = diags.iter().filter(|d| d.level == Level::Error).collect();
        let place = errors.first().and_then(|d| {
            Some(serde_json::json!({
                "file": self.path.file_name()?.to_string_lossy(),
                "line": d.line?,
                "message": d.located_msg(),
                "count": errors.len(),
            }))
        });
        serde_json::json!({ "ok": false, "text": text.join("\n"), "place": place })
    }

    /// The pages and boards when the drawing compiles, and its themes when
    /// it parses: `null` otherwise, for the page to keep the last ones.
    fn lists(&self, opts: &open::Options) -> serde_json::Value {
        let input = self.input();
        let (themes, active) = open::theme_names(&input).unzip();
        let targets = match open::open(&input, opts) {
            Ok(Ok(opened)) => picture::choices(&opened.doc).ok().map(|choices| {
                choices
                    .into_iter()
                    .map(|c| {
                        serde_json::json!({
                            "kind": if c.is_page { "page" } else { "board" },
                            "id": c.id,
                            "name": c.name,
                            "page": c.page,
                        })
                    })
                    .collect::<Vec<_>>()
            }),
            _ => None,
        };
        serde_json::json!({ "targets": targets, "themes": themes, "active": active.flatten() })
    }

    /// Export what the request asks for (`format`, the layer `node`, the
    /// `theme`, and `name` for the file): saved where the [`Saver`] says,
    /// or sent back to download.
    fn export(&self, req: &Request) -> serde_json::Value {
        let Some(what) = req.param("format").and_then(Export::parse) else {
            return serde_json::json!({ "ok": false, "text": "unknown export format" });
        };
        let file = export_name(req.param("name").unwrap_or("drawing"), what.extension());
        // Where to first, so the dialog comes at once.
        let path = match &self.saver {
            Some(saver) => {
                let folder = self.path.parent().unwrap_or(Path::new("."));
                match saver.choose(folder, &file) {
                    Some(p) => Some(p),
                    None => return serde_json::json!({ "ok": false, "cancelled": true }),
                }
            }
            None => None,
        };
        let bytes = match self.export_bytes(what, req.param("node"), &self.opts(req)) {
            Ok(Ok(b)) => b,
            Ok(Err(diags)) => return self.compile_error(diags),
            Err(e) => return serde_json::json!({ "ok": false, "text": format!("{e:#}") }),
        };
        let Some(path) = path else {
            return serde_json::json!({
                "ok": true,
                "file": file,
                "mime": what.mime(),
                "data": base64::engine::general_purpose::STANDARD.encode(&bytes),
            });
        };
        if let Err(e) = std::fs::write(&path, &bytes) {
            return serde_json::json!({
                "ok": false,
                "text": format!("cannot write {}: {e}", path.display()),
            });
        }
        let file = path
            .file_name()
            .map_or(file, |n| n.to_string_lossy().into_owned());
        let shown = path.display().to_string();
        self.saved.lock().unwrap().insert(path);
        serde_json::json!({ "ok": true, "file": file, "path": shown })
    }

    /// The bytes of an export, or the drawing's errors.
    fn export_bytes(
        &self,
        what: Export,
        node: Option<&str>,
        opts: &open::Options,
    ) -> Result<std::result::Result<Vec<u8>, Vec<Diag>>> {
        let input = self.input();
        if what == Export::Penpot {
            if !input.is_kaku() {
                bail!("{} is a Penpot file already", input.label());
            }
            return Ok(match open::compile(&input, opts, &mut |w| self.warn(w))? {
                Ok(drawing) => Ok(penpot::to_zip(&drawing.built)?),
                Err(diags) => Err(diags),
            });
        }
        let opened = match open::open(&input, opts)? {
            Ok(o) => o,
            Err(diags) => return Ok(Err(diags)),
        };
        let bytes = match what {
            Export::Image(format) => {
                let picture = picture::Options {
                    format,
                    node: node.map(String::from),
                    ..picture::Options::default()
                };
                picture::draw(&input, opened, &picture, opts, false, &mut |w| self.warn(w))?.bytes
            }
            _ => {
                let converted = figma::convert_opened(opened, &input, opts)?;
                for w in &converted.warnings {
                    self.warn(w);
                }
                serde_json::to_vec(&converted.json)?
            }
        };
        Ok(Ok(bytes))
    }

    /// The drawing's tokens for the Tokens drawer, with the request's
    /// values tried in place of the written ones.
    fn tokens(&self, opts: &open::Options) -> serde_json::Value {
        let mut doc = match self.input().load() {
            Ok(Ok(doc)) => doc,
            Ok(Err(diags)) => return self.compile_error(diags),
            Err(e) => return serde_json::json!({ "ok": false, "text": format!("{e:#}") }),
        };
        // A value tried for a token that is gone (the file changed under the
        // drawer) is left out, not an error.
        crate::kaku::tokens::apply(&mut doc.token_sets, &opts.tokens);
        let mut list = token_list::list(&doc, &opts.themes);
        list["ok"] = true.into();
        list
    }

    /// Give a token the value `token` (`[SET:]NAME[/PART]=VALUE`) where it
    /// is written: the drawing, or the file it imports the token from.
    /// Checked in every theme first; the watcher then redraws the page.
    fn edit_token(&self, req: &Request) -> serde_json::Value {
        let fail = |text: String| serde_json::json!({ "ok": false, "text": text });
        let o = match req.param("token").map(Override::parse) {
            Some(Ok(o)) => o,
            Some(Err(e)) => return fail(e),
            None => return fail("which token? (token=NAME=VALUE)".into()),
        };
        let input = self.input();
        let doc = match input.load() {
            Ok(Ok(doc)) => doc,
            Ok(Err(_)) => return fail("the drawing has errors: fix them first".into()),
            Err(e) => return fail(format!("{e:#}")),
        };
        let path_of = |file: Option<&str>| file.map_or_else(|| self.path.clone(), PathBuf::from);
        let read = |file: Option<&str>| {
            let path = path_of(file);
            std::fs::read_to_string(&path)
                .map_err(|e| format!("cannot read {}: {e}", path.display()))
        };
        let edit = match token_list::plan_edit(&doc, &o, &read) {
            Ok(e) => e,
            Err(e) => return fail(e),
        };
        let path = path_of(edit.file.as_deref());
        let written = read(edit.file.as_deref())
            .and_then(|source| edit.apply(&source))
            .and_then(|changed| {
                std::fs::write(&path, changed)
                    .map_err(|e| format!("cannot write {}: {e}", path.display()))
            });
        match written {
            Ok(()) => serde_json::json!({ "ok": true, "file": edit.file, "line": edit.line }),
            Err(e) => fail(e),
        }
    }

    /// The fonts the drawing could use, for the font picker.
    fn fonts(&self) -> serde_json::Value {
        let input = self.input();
        let mut list = font_list::list(
            input.base_dir(),
            &self.opts.fonts_dirs,
            None,
            self.opts.download,
        );
        list["ok"] = true.into();
        list
    }

    /// A font file of `family` with the letters of its name, for the picker
    /// to show the name in it.
    fn font_sample(&self, family: Option<&str>) -> serde_json::Value {
        let Some(family) = family else {
            return serde_json::json!({ "ok": false, "text": "which family?" });
        };
        let dirs = self.opts.font_options(&self.input()).extra_dirs;
        match font_list::sample(family, family, &dirs, None, self.opts.download) {
            Ok((bytes, mime)) => serde_json::json!({
                "ok": true,
                "family": family,
                "mime": mime,
                "data": base64::engine::general_purpose::STANDARD.encode(bytes),
            }),
            Err(e) => {
                serde_json::json!({ "ok": false, "family": family, "text": format!("{e:#}") })
            }
        }
    }

    /// Copy a Google family into the drawing's fonts folder.
    fn copy_font(&self, family: Option<&str>) -> serde_json::Value {
        let Some(family) = family else {
            return serde_json::json!({ "ok": false, "text": "which family?" });
        };
        let dest = font_list::fonts_folder(self.input().base_dir());
        match font_list::copy_into(family, &dest, None, self.opts.download) {
            Ok(files) => {
                serde_json::json!({ "ok": true, "files": files.len(), "dir": dest.display().to_string() })
            }
            Err(e) => serde_json::json!({ "ok": false, "text": format!("{e:#}") }),
        }
    }

    /// Show the drawing's fonts folder (made if missing) in the file
    /// manager, where the app can; otherwise say where it is.
    fn open_fonts(&self) -> serde_json::Value {
        let dir = font_list::fonts_folder(self.input().base_dir());
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return serde_json::json!({ "ok": false, "text": format!("cannot make {}: {e}", dir.display()) });
        }
        match &self.saver {
            Some(saver) => {
                saver.reveal(&dir);
                serde_json::json!({ "ok": true, "dir": dir.display().to_string() })
            }
            None => serde_json::json!({ "ok": false, "dir": dir.display().to_string() }),
        }
    }

    /// Show a file this server saved, in the file manager.
    fn reveal(&self, path: Option<&str>) -> serde_json::Value {
        let path = path.map(PathBuf::from);
        match (&self.saver, path) {
            (Some(saver), Some(path)) if self.saved.lock().unwrap().contains(&path) => {
                saver.reveal(&path);
                serde_json::json!({ "ok": true })
            }
            _ => serde_json::json!({ "ok": false, "text": "not a file this preview saved" }),
        }
    }

    /// Lint's findings and their counts.
    fn lint(&self, opts: &open::Options) -> serde_json::Value {
        let linted = lint::lint_file(&self.input(), opts, false, &mut |w| self.warn(w));
        match linted {
            Ok(Linted { diags, opened }) => {
                let count = |l: Level| diags.iter().filter(|d| d.level == l).count();
                let findings: Vec<serde_json::Value> = diags
                    .iter()
                    .map(|d| {
                        serde_json::json!({
                            "line": d.line,
                            "level": d.level.to_string(),
                            "layer": d.layer(),
                            "message": d.msg,
                            "imported": d.imported_json(),
                        })
                    })
                    .collect();
                serde_json::json!({
                    "compiled": opened.is_some(),
                    "errors": count(Level::Error),
                    "warnings": count(Level::Warning),
                    "hints": count(Level::Hint),
                    "findings": findings,
                })
            }
            Err(e) => serde_json::json!({ "error": format!("{e:#}") }),
        }
    }

    /// Send `change` down the stream whenever the file changes, until the
    /// page goes away.
    fn events(&self, mut stream: TcpStream) {
        if http::write_event_stream_head(&mut stream).is_err() {
            return;
        }
        let mut seen = *self.version.lock().unwrap();
        loop {
            let version = self.version.lock().unwrap();
            let (version, _) = self
                .changed
                .wait_timeout_while(version, KEEP_ALIVE, |v| {
                    *v == seen && !self.stopped.load(Ordering::SeqCst)
                })
                .unwrap();
            if self.stopped.load(Ordering::SeqCst) {
                return;
            }
            let message: &[u8] = if *version == seen {
                b": keep-alive\n\n"
            } else {
                seen = *version;
                b"data: change\n\n"
            };
            drop(version);
            if stream
                .write_all(message)
                .and_then(|_| stream.flush())
                .is_err()
            {
                return;
            }
        }
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GET `path` from the server at `url` with `host`, as raw text.
    fn get(url: &str, path: &str, host: &str) -> String {
        use std::io::Read;
        let addr = url.trim_start_matches("http://").trim_end_matches('/');
        let mut stream = TcpStream::connect(addr).unwrap();
        write!(stream, "GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn looks_closer_at_an_area_of_the_drawing() {
        let dir = std::env::temp_dir().join(format!("kaku-serve-detail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("card.kaku");
        std::fs::write(
            &path,
            "board Card 200x100 #FFFFFF\n  rect Dot 10,10 20x30 #FF0000\n",
        )
        .unwrap();
        let server = Server::bind(&path, open::Options::default(), 0, Box::new(|_| {})).unwrap();
        let url = server.url();
        let handle = server.spawn();
        let look = body(&get(
            &url,
            "/api/detail?x=0&y=0&w=50&h=40&scale=4",
            url.trim_start_matches("http://").trim_end_matches('/'),
        ));
        assert_eq!(look["ok"], true, "{look}");
        let area = &look["area"];
        assert_eq!(
            [
                &area["x"],
                &area["y"],
                &area["width"],
                &area["height"],
                &area["scale"]
            ],
            [0.0, 0.0, 50.0, 40.0, 4.0]
        );
        let data = base64::engine::general_purpose::STANDARD
            .decode(look["data"].as_str().unwrap())
            .unwrap();
        // 50x40 at 4x, and no layer map: it is the whole picture's.
        assert_eq!(&data[16..24], &[0, 0, 0, 200, 0, 0, 0, 160]);
        assert!(look.get("layers").is_none());
        let bad = body(&get(
            &url,
            "/api/detail?x=0&y=0&w=0&h=40&scale=4",
            url.trim_start_matches("http://").trim_end_matches('/'),
        ));
        assert_eq!(bad["ok"], false);
        drop(handle);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn sends_the_drawing_as_svg_with_outlined_text_or_as_a_png() {
        let dir = std::env::temp_dir().join(format!("kaku-serve-svg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("card.kaku");
        std::fs::write(
            &path,
            "board Card 200x100 #FFFFFF\n  text Title 10,10 \"Hello\" size=16\n",
        )
        .unwrap();
        let server = Server::bind(&path, open::Options::default(), 0, Box::new(|_| {})).unwrap();
        let url = server.url();
        let host = url
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string();
        let handle = server.spawn();
        let drawn = body(&get(&url, "/api/render", &host));
        assert_eq!(drawn["ok"], true, "{drawn}");
        assert_eq!(drawn["format"], "svg");
        let svg = base64::engine::general_purpose::STANDARD
            .decode(drawn["data"].as_str().unwrap())
            .unwrap();
        let svg = String::from_utf8(svg).unwrap();
        assert!(svg.starts_with("<svg"), "{svg}");
        assert!(!svg.contains("<text"), "the text is outlines: {svg}");
        // A unit of the SVG is a canvas unit, whatever the scale.
        assert_eq!(drawn["layers"]["scale"], 1.0);
        assert_eq!(drawn["layers"]["width"], 200.0);
        drop(handle);

        let server = Server::bind(&path, open::Options::default(), 0, Box::new(|_| {}))
            .unwrap()
            .with_svg(false);
        let url = server.url();
        let host = url
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string();
        let handle = server.spawn();
        let drawn = body(&get(&url, "/api/render", &host));
        assert_eq!(drawn["format"], "png");
        let png = base64::engine::general_purpose::STANDARD
            .decode(drawn["data"].as_str().unwrap())
            .unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        assert_eq!(drawn["layers"]["scale"], SCALE);
        drop(handle);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn serves_the_page_and_the_drawing_until_dropped() {
        let dir = std::env::temp_dir().join(format!("kaku-serve-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("card.kaku");
        std::fs::write(&path, "board Card 200x100 #FFFFFF\n").unwrap();
        let server = Server::bind(&path, open::Options::default(), 0, Box::new(|_| {})).unwrap();
        let url = server.url();
        let host = url
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string();
        let handle = server.spawn();

        let page = get(&url, "/", &host);
        assert!(page.starts_with("HTTP/1.1 200 OK"), "{page}");
        assert!(page.contains("<title>card.kaku · kaku</title>"));
        let lists = get(&url, "/api/lists", &host);
        assert!(lists.contains(r#""name":"Card""#), "{lists}");
        assert!(get(&url, "/media/host.js", &host).starts_with("HTTP/1.1 200 OK"));
        assert!(get(&url, "/media/../Cargo.toml", &host).starts_with("HTTP/1.1 404"));
        // Another name for 127.0.0.1, as a web site rebinding its own gets.
        assert!(get(&url, "/", "evil.example").starts_with("HTTP/1.1 403"));

        drop(handle);
        std::thread::sleep(Duration::from_millis(100));
        assert!(TcpStream::connect(host.as_str()).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// POST `path` to the server at `url` as the preview page does, with
    /// its header unless `page` is false.
    fn post(url: &str, path: &str, page: bool) -> String {
        use std::io::Read;
        let addr = url.trim_start_matches("http://").trim_end_matches('/');
        let mut stream = TcpStream::connect(addr).unwrap();
        let header = if page { "X-Kaku: 1\r\n" } else { "" };
        write!(
            stream,
            "POST {path} HTTP/1.1\r\nHost: {addr}\r\n{header}Content-Length: 0\r\n\r\n"
        )
        .unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        out
    }

    /// The JSON body of a response.
    fn body(response: &str) -> serde_json::Value {
        serde_json::from_str(response.split("\r\n\r\n").nth(1).unwrap()).unwrap()
    }

    /// Saves where it was told, and remembers what it was asked to show.
    struct To(PathBuf, Arc<Mutex<Vec<PathBuf>>>);

    impl Saver for To {
        fn choose(&self, _folder: &Path, name: &str) -> Option<PathBuf> {
            (name != "cancel.svg").then(|| self.0.join(name))
        }
        fn reveal(&self, path: &Path) {
            self.1.lock().unwrap().push(path.to_path_buf());
        }
    }

    #[test]
    fn an_imported_layer_says_where_it_is_written() {
        let dir = std::env::temp_dir().join(format!("kaku-serve-import-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("ds.kaku"),
            "component Chip w=hug h=20 #EEEEEE layout=row padding=0,6\n  text Label \"Hi\"\n",
        )
        .unwrap();
        let path = dir.join("card.kaku");
        std::fs::write(
            &path,
            "import \"ds.kaku\"\nboard Card 200x100 #FFFFFF\n  use Chip 10,10\n  use Chip 10,40\n",
        )
        .unwrap();
        let server = Server::bind(&path, open::Options::default(), 0, Box::new(|_| {})).unwrap();
        let url = server.url();
        let host = url
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string();
        let handle = server.spawn();
        let drawn = body(&get(&url, "/api/render", &host));
        assert_eq!(drawn["ok"], true, "{drawn}");
        let layers = drawn["layers"]["layers"].as_array().unwrap();
        let labels: Vec<_> = layers
            .iter()
            .filter(|l| l["path"] == "Card/Chip/Label")
            .collect();
        assert_eq!(labels.len(), 2);
        // The line of the `import`, as for everything imported, and where
        // in that file: the same for both copies.
        assert_eq!(labels[0]["line"], 1);
        let at = dir.join("ds.kaku:2");
        assert_eq!(labels[0]["imported"], at.to_str().unwrap());
        assert_eq!(labels[1]["imported"], labels[0]["imported"]);
        let card = layers.iter().find(|l| l["path"] == "Card").unwrap();
        assert!(card.get("imported").is_none());
        drop(handle);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn lists_tries_and_writes_token_values() {
        let dir = std::env::temp_dir().join(format!("kaku-serve-tokens-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("card.kaku");
        let src = "tokens Base\n  color color brand=#4338CA # the brand\n  border-radius radius r=4\nboard Card 200x100 #FFFFFF\n  rect Dot 10,10 20x30 {color.brand} r={radius.r}\n";
        std::fs::write(&path, src).unwrap();
        let server = Server::bind(&path, open::Options::default(), 0, Box::new(|_| {})).unwrap();
        let url = server.url();
        let host = url
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string();
        let handle = server.spawn();

        let list = body(&get(&url, "/api/tokens", &host));
        assert_eq!(list["ok"], true, "{list}");
        assert_eq!(list["tokens"][0]["value"], "#4338CA");
        // A value tried, not written: the list and the picture show it.
        let tried = body(&get(
            &url,
            "/api/tokens?token=color.brand%3D%23FF0000",
            &host,
        ));
        assert_eq!(tried["tokens"][0]["value"], "#FF0000");
        let drawn = body(&get(&url, "/api/render?token=radius.r%3D9", &host));
        assert_eq!(drawn["ok"], true, "{drawn}");
        let layers = drawn["layers"]["layers"].as_array().unwrap();
        let dot = layers.iter().find(|l| l["path"] == "Card/Dot").unwrap();
        assert_eq!(
            dot["tokens"],
            serde_json::json!(["color.brand", "radius.r"])
        );
        // What it paints, for the drawer's contrast: its fill and that fill's token.
        assert_eq!(dot["fillToken"], "color.brand");
        assert_eq!(dot["fill"], "#4338CA");
        let card = layers.iter().find(|l| l["path"] == "Card").unwrap();
        assert_eq!(card["fill"], "#FFFFFF");
        assert!(card.get("fillToken").is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), src);

        // Written, where it is, the comment kept.
        let edit = body(&post(
            &url,
            "/api/tokens/edit?token=color.brand%3D%230F766E",
            true,
        ));
        assert_eq!(edit["ok"], true, "{edit}");
        assert_eq!(edit["line"], 2);
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.contains("brand=#0F766E # the brand\n"), "{written}");
        // A value that doesn't work out is refused, and nothing is written.
        let bad = body(&post(&url, "/api/tokens/edit?token=radius.r%3Dblue", true));
        assert_eq!(bad["ok"], false);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), written);
        // Another page can't write.
        assert!(
            post(&url, "/api/tokens/edit?token=radius.r%3D2", false).starts_with("HTTP/1.1 403")
        );
        drop(handle);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn lists_shows_and_copies_fonts() {
        let dir = std::env::temp_dir().join(format!("kaku-serve-fonts-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("fonts")).unwrap();
        let font = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/docs/examples/tabooki/fonts/RethinkSans-Regular.ttf"
        );
        std::fs::copy(font, dir.join("fonts/RethinkSans-Regular.ttf")).unwrap();
        let path = dir.join("card.kaku");
        std::fs::write(&path, "board Card 200x100 #FFFFFF\n").unwrap();
        let opts = open::Options {
            download: false,
            ..open::Options::default()
        };
        let server = Server::bind(&path, opts, 0, Box::new(|_| {})).unwrap();
        let url = server.url();
        let host = url
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string();
        let handle = server.spawn();

        // The drawing's fonts folder, with what is in it.
        let list = body(&get(&url, "/api/fonts", &host));
        assert_eq!(list["ok"], true, "{list}");
        assert_eq!(list["folders"][0]["families"][0]["family"], "Rethink Sans");
        assert!(list["fontsDir"].as_str().unwrap().ends_with("fonts"));
        // A sample of a folder's font is its file.
        let sample = body(&get(&url, "/api/fonts/sample?family=Rethink%20Sans", &host));
        assert_eq!(sample["ok"], true, "{sample}");
        assert_eq!(sample["mime"], "font/ttf");
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(sample["data"].as_str().unwrap())
            .unwrap();
        assert_eq!(bytes, std::fs::read(font).unwrap());
        // With downloads off, nothing is fetched for one kaku doesn't have.
        let copied = body(&post(&url, "/api/fonts/copy?family=Not%20A%20Font", true));
        assert_eq!(copied["ok"], false, "{copied}");
        assert!(
            copied["text"]
                .as_str()
                .unwrap()
                .contains("downloads are off")
        );
        // Only this page may copy.
        assert!(post(&url, "/api/fonts/copy?family=Lora", false).starts_with("HTTP/1.1 403"));
        drop(handle);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn exports_layers_and_the_drawing_for_the_page_alone() {
        let dir = std::env::temp_dir().join(format!("kaku-serve-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("card.kaku");
        std::fs::write(
            &path,
            "board Card 200x100 #FFFFFF\n  rect Dot 10,10 20x30 #FF0000\n",
        )
        .unwrap();

        // Without a saver, the page downloads what it gets.
        let server = Server::bind(&path, open::Options::default(), 0, Box::new(|_| {})).unwrap();
        let url = server.url();
        let handle = server.spawn();
        let svg = body(&post(
            &url,
            "/api/export?format=svg&node=Dot&name=Card%2FDot",
            true,
        ));
        assert_eq!(svg["ok"], true, "{svg}");
        assert_eq!(svg["file"], "Card-Dot.svg");
        assert_eq!(svg["mime"], "image/svg+xml");
        let data = base64::engine::general_purpose::STANDARD
            .decode(svg["data"].as_str().unwrap())
            .unwrap();
        assert!(String::from_utf8(data).unwrap().contains("<svg"));
        let figma = body(&post(&url, "/api/export?format=figma&name=card", true));
        assert_eq!(figma["file"], "card.figma.json", "{figma}");
        assert_eq!(
            body(&post(&url, "/api/export?format=pdf", true))["ok"],
            false
        );
        // Another page can't make it save or show anything.
        assert!(post(&url, "/api/export?format=svg", false).starts_with("HTTP/1.1 403"));
        drop(handle);

        // With one, it saves where the saver says, and shows only that.
        let shown = Arc::new(Mutex::new(Vec::new()));
        let server = Server::bind(&path, open::Options::default(), 0, Box::new(|_| {}))
            .unwrap()
            .with_saver(Box::new(To(dir.clone(), Arc::clone(&shown))));
        let url = server.url();
        let handle = server.spawn();
        let saved = body(&post(&url, "/api/export?format=penpot&name=card", true));
        assert_eq!(saved["ok"], true, "{saved}");
        let file = dir.join("card.penpot");
        assert_eq!(saved["path"], file.display().to_string());
        assert_eq!(&std::fs::read(&file).unwrap()[..2], b"PK");
        let png = body(&post(
            &url,
            "/api/export?format=png&node=Dot&name=Dot",
            true,
        ));
        assert_eq!(png["file"], "Dot.png", "{png}");
        let bytes = std::fs::read(dir.join("Dot.png")).unwrap();
        // 20x30 at 1x.
        assert_eq!(&bytes[16..24], &[0, 0, 0, 20, 0, 0, 0, 30]);
        let cancelled = body(&post(&url, "/api/export?format=svg&name=cancel", true));
        assert_eq!(cancelled["cancelled"], true);

        let reveal = |p: &Path| {
            let q = p
                .display()
                .to_string()
                .replace('%', "%25")
                .replace(' ', "%20");
            body(&post(&url, &format!("/api/reveal?path={q}"), true))["ok"].clone()
        };
        assert_eq!(reveal(&file), true);
        assert_eq!(reveal(&path), false);
        assert_eq!(*shown.lock().unwrap(), vec![file]);
        drop(handle);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn watches_the_files_the_drawing_imports() {
        let dir = std::env::temp_dir().join(format!("kaku-serve-imports-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("ds")).unwrap();
        let path = dir.join("card.kaku");
        std::fs::write(&path, "import \"ds/tokens.kaku\"\nboard Card 200x100\n").unwrap();
        std::fs::write(dir.join("ds/tokens.kaku"), "import \"more.kaku\"\n").unwrap();
        let server = Server::bind(&path, open::Options::default(), 0, Box::new(|_| {})).unwrap();
        assert_eq!(
            server.shared.files(),
            [
                path.clone(),
                dir.join("ds/tokens.kaku"),
                dir.join("ds/more.kaku")
            ]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn export_names_are_file_names() {
        assert_eq!(export_name("Headline", "png"), "Headline.png");
        assert_eq!(export_name("a/b: c?", "svg"), "a-b- c-.svg");
        assert_eq!(export_name(" .. ", "jpg"), "layer.jpg");
        assert_eq!(Export::parse("figma").unwrap().extension(), "figma.json");
        assert_eq!(Export::parse("pdf"), None);
    }

    #[test]
    fn the_page_escapes_what_it_shows() {
        assert_eq!(escape_html(r#"<a & "b">"#), "&lt;a &amp; &quot;b&quot;&gt;");
    }
}

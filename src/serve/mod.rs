//! A drawing's preview, served on 127.0.0.1 and redrawn whenever its file
//! changes: what `kaku serve` shows in the browser and kaku-viewer in its
//! windows.
//!
//! The page is the VS Code extension's preview: `web/` has copies of its
//! files (`scripts/sync-docs.sh` keeps them), and `web/host.js` stands in
//! for VS Code, asking this server for what the extension asks the CLI.

mod http;

use std::collections::HashSet;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use base64::Engine;

use crate::diag::{self, Diag, Level};
use crate::lint::{self, Linted};
use crate::open::{self, Input};
use crate::picture;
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
    ("preview.js", JS, include_str!("web/preview.js")),
    ("preview.css", CSS, include_str!("web/preview.css")),
];
const JS: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const BODY: &str = include_str!("web/preview.html");

/// What a server does with a warning that doesn't stop a render, such as
/// a font that could not be found. Each is given once.
pub type Warn = Box<dyn Fn(&str) + Send + Sync>;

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
    /// Counts the file's changes.
    version: Mutex<u64>,
    changed: Condvar,
    /// Warnings already given, so that redrawing doesn't repeat them.
    warned: Mutex<HashSet<String>>,
    warn: Warn,
    stopped: AtomicBool,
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
        });
        Ok(Server { shared, listener })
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

    /// Look at the file every [`POLL`], and wake the event streams when
    /// it has changed.
    fn watch(&self) {
        let mut last = stamp(&self.path);
        while !self.stopped.load(Ordering::SeqCst) {
            std::thread::sleep(POLL);
            let now = stamp(&self.path);
            if now != last {
                last = now;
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
        if req.method != "GET" {
            return Response::error(405, "only GET");
        }
        let theme = req.param("theme");
        match req.path.as_str() {
            "/" => Response::ok("text/html; charset=utf-8", self.page()),
            "/api/render" => Response::json(&self.render(req.param("target"), theme)),
            "/api/lists" => Response::json(&self.lists(theme)),
            "/api/lint" => Response::json(&self.lint(theme)),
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

    /// How to open the file, with the page's theme in place of `--theme`.
    fn opts(&self, theme: Option<&str>) -> open::Options {
        open::Options {
            themes: theme.map(String::from).into_iter().collect(),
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
    fn render(&self, target: Option<&str>, theme: Option<&str>) -> serde_json::Value {
        let opts = self.opts(theme);
        let picture = picture::Options {
            scale: SCALE,
            preview: Some(MAX_SIZE),
            node: target.map(String::from),
            ..picture::Options::default()
        };
        let input = self.input();
        let drawn = open::open(&input, &opts).and_then(|opened| {
            let opened = match opened {
                Ok(o) => o,
                Err(diags) => return Ok(Err(diags)),
            };
            let drawn = picture::draw(&input, opened, &picture, &opts, false, &mut |w| {
                self.warn(w)
            })?;
            Ok(Ok(drawn))
        });
        match drawn {
            Ok(Ok(drawn)) => serde_json::json!({
                "ok": true,
                "data": base64::engine::general_purpose::STANDARD.encode(&drawn.bytes),
                "layers": drawn.layer_map(),
            }),
            Ok(Err(diags)) => self.compile_error(diags),
            Err(e) => serde_json::json!({ "ok": false, "text": format!("{e:#}") }),
        }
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
                "message": d.msg,
                "count": errors.len(),
            }))
        });
        serde_json::json!({ "ok": false, "text": text.join("\n"), "place": place })
    }

    /// The pages and boards when the drawing compiles, and its themes when
    /// it parses: `null` otherwise, for the page to keep the last ones.
    fn lists(&self, theme: Option<&str>) -> serde_json::Value {
        let input = self.input();
        let (themes, active) = open::theme_names(&input).unzip();
        let targets = match open::open(&input, &self.opts(theme)) {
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

    /// Lint's findings and their counts.
    fn lint(&self, theme: Option<&str>) -> serde_json::Value {
        let linted = lint::lint_file(&self.input(), &self.opts(theme), false, &mut |w| {
            self.warn(w)
        });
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

    #[test]
    fn the_page_escapes_what_it_shows() {
        assert_eq!(escape_html(r#"<a & "b">"#), "&lt;a &amp; &quot;b&quot;&gt;");
    }
}

//! kaku-viewer: a window for each .kaku drawing or .penpot file opened,
//! showing it as the VS Code extension's preview does and redrawing it
//! whenever its file is saved.
//!
//! Each window shows the page of a [`kaku::serve::Server`], listening on
//! 127.0.0.1 for its one drawing; closing the window stops it. Drawings
//! open from the File menu, by dropping them on a window, from the Finder
//! (a double-click, or Open With) and from the command line. What a
//! window's right-click menu exports is saved where a save dialog says.

// No console window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use kaku::open;
use kaku::serve::{Handle, Saver, Server};
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{
    AppHandle, DragDropEvent, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent, Wry,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

/// The label of the window shown when no drawing is open.
const WELCOME: &str = "welcome";

/// The drawings open: a window's label, and the server its page comes from.
#[derive(Default)]
struct Viewer {
    windows: Mutex<HashMap<String, Handle>>,
}

fn main() {
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Viewer::default())
        .menu(menu)
        .on_menu_event(|app, event| {
            if event.id() == "open" {
                choose(app);
            }
        })
        .invoke_handler(tauri::generate_handler![open_dialog])
        .build(tauri::generate_context!())
        .expect("kaku-viewer could not start");

    app.run(move |app, event| match event {
        RunEvent::Ready => {
            for file in &files {
                show(app, file);
            }
            if files.is_empty() {
                welcome_unless_opened(app);
            }
        }
        // A double-click in the Finder, or Open With.
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            for url in urls {
                if let Ok(path) = url.to_file_path() {
                    show(app, &path);
                }
            }
        }
        RunEvent::WindowEvent {
            event: WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }),
            ..
        } => {
            for path in paths {
                show(app, &path);
            }
        }
        RunEvent::WindowEvent {
            label,
            event: WindowEvent::Destroyed,
            ..
        } => {
            // Dropping its handle stops the drawing's server.
            app.state::<Viewer>().windows.lock().unwrap().remove(&label);
        }
        // A click on the Dock icon with no window open.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen {
            has_visible_windows: false,
            ..
        } => welcome(app),
        // Mac apps stay open with no window; elsewhere, closing the last
        // window quits.
        #[cfg(target_os = "macos")]
        RunEvent::ExitRequested {
            code: None, api, ..
        } => api.prevent_exit(),
        _ => {}
    });
}

fn menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let open = MenuItemBuilder::with_id("open", "Open…")
        .accelerator("CmdOrCtrl+O")
        .build(app)?;
    let file = SubmenuBuilder::new(app, "File")
        .item(&open)
        .separator()
        .close_window()
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .copy()
        .select_all()
        .build()?;
    let view = SubmenuBuilder::new(app, "View").fullscreen().build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .build()?;
    let mut menu = MenuBuilder::new(app);
    #[cfg(target_os = "macos")]
    {
        let about = SubmenuBuilder::new(app, "kaku-viewer")
            .about(None)
            .separator()
            .services()
            .separator()
            .hide()
            .hide_others()
            .show_all()
            .separator()
            .quit()
            .build()?;
        menu = menu.item(&about);
    }
    menu.items(&[&file, &edit, &view, &window]).build()
}

/// The welcome window's button.
#[tauri::command]
fn open_dialog(app: AppHandle) {
    choose(&app);
}

/// Ask for drawings to open.
fn choose(app: &AppHandle) {
    let shown = app.clone();
    app.dialog()
        .file()
        .set_title("Open a drawing")
        .add_filter("Drawings", &["kaku", "penpot"])
        .pick_files(move |picked| {
            for file in picked.into_iter().flatten() {
                if let Ok(path) = file.into_path() {
                    show(&shown, &path);
                }
            }
        });
}

/// Whether kaku-viewer shows the file at `path`.
fn is_drawing(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("kaku") || e.eq_ignore_ascii_case("penpot"))
}

/// Show the drawing at `path` in a window of its own, or bring forward the
/// one it is already in.
fn show(app: &AppHandle, path: &Path) {
    let path = match std::fs::canonicalize(path) {
        Ok(p) => p,
        Err(e) => return error(app, &format!("Cannot open {}: {e}.", path.display())),
    };
    if !is_drawing(&path) {
        return error(
            app,
            &format!(
                "{} is not a drawing: kaku-viewer shows .kaku and .penpot files.",
                path.display()
            ),
        );
    }
    let viewer = app.state::<Viewer>();
    let open_in = viewer
        .windows
        .lock()
        .unwrap()
        .iter()
        .find(|(_, h)| h.path() == path)
        .map(|(label, _)| label.clone());
    if let Some(window) = open_in.and_then(|label| app.get_webview_window(&label)) {
        window.set_focus().ok();
        return;
    }

    let opts = open::Options {
        download: true,
        ..open::Options::default()
    };
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    let label = format!("drawing-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let warn = Box::new(|w: &str| eprintln!("warning: {w}"));
    // The drawing as SVG, for the webview to draw; KAKU_PNG_PREVIEW=1 has
    // kaku draw a PNG instead, as exports look.
    let svg = std::env::var_os("KAKU_PNG_PREVIEW").is_none_or(|v| v != "1");
    let server = match Server::bind(&path, opts, 0, warn) {
        Ok(s) => s
            .with_saver(Box::new(Dialogs {
                app: app.clone(),
                label: label.clone(),
            }))
            .with_svg(svg),
        Err(e) => return error(app, &format!("Cannot show {}: {e:#}.", path.display())),
    };
    let url = server.url().parse().expect("the server's address is a URL");
    let handle = server.spawn();

    let title = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let built = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url))
        .title(title)
        .inner_size(1100.0, 760.0)
        .min_inner_size(480.0, 320.0)
        .build();
    match built {
        Ok(_) => {
            viewer.windows.lock().unwrap().insert(label, handle);
            if let Some(w) = app.get_webview_window(WELCOME) {
                w.close().ok();
            }
        }
        Err(e) => error(app, &format!("Cannot open a window: {e}.")),
    }
}

/// Where a window's exports go: a save dialog on that window, and the
/// file shown in the Finder (or Explorer) afterwards.
struct Dialogs {
    app: AppHandle,
    /// The window the drawing is in.
    label: String,
}

impl Saver for Dialogs {
    fn choose(&self, folder: &Path, name: &str) -> Option<PathBuf> {
        // Called on the server's thread, so waiting on the dialog is fine.
        let mut dialog = self
            .app
            .dialog()
            .file()
            .set_title("Export")
            .set_directory(folder)
            .set_file_name(name);
        if let Some(window) = self.app.get_webview_window(&self.label) {
            dialog = dialog.set_parent(&window);
        }
        dialog.blocking_save_file()?.into_path().ok()
    }

    fn reveal(&self, path: &Path) {
        reveal(path);
    }
}

/// Show `path` selected in the file manager.
fn reveal(path: &Path) {
    use std::process::Command;
    #[cfg(target_os = "macos")]
    let shown = Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(target_os = "windows")]
    let shown = Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let shown = Command::new("xdg-open")
        .arg(path.parent().unwrap_or(path))
        .spawn();
    if let Err(e) = shown {
        eprintln!("warning: cannot show {}: {e}", path.display());
    }
}

/// The window shown with no drawing open: its button and ⌘O open one.
fn welcome(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WELCOME) {
        window.set_focus().ok();
        return;
    }
    let built = WebviewWindowBuilder::new(app, WELCOME, WebviewUrl::App("index.html".into()))
        .title("kaku-viewer")
        .inner_size(480.0, 340.0)
        .resizable(false)
        .build();
    if let Err(e) = built {
        error(app, &format!("Cannot open a window: {e}."));
    }
}

/// The welcome window, unless a drawing opens in the meantime: the Finder
/// hands over the files it opens the app with only once it has started.
fn welcome_unless_opened(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        if app.state::<Viewer>().windows.lock().unwrap().is_empty() {
            welcome(&app);
        }
    });
}

fn error(app: &AppHandle, text: &str) {
    app.dialog()
        .message(text)
        .kind(MessageDialogKind::Error)
        .title("kaku-viewer")
        .show(|_| {});
}

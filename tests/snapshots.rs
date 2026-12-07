//! Snapshot tests: every `.kaku` drawing in the repository is rendered,
//! described, linted and counted (`stats`), and the results are compared
//! with the ones stored in `tests/snapshots/`. They catch changes to what
//! kaku draws, how it lays drawings out and what it reports, which unit
//! tests mostly miss. `kaku help`'s list of topics has a snapshot too.
//!
//! kaku runs with a home of its own, whose font cache holds the fonts in
//! `tests/fonts/` (see its README) and nothing else, and with downloads off,
//! so the results don't depend on the machine.
//!
//! After a deliberate change, rewrite the snapshots and review the difference:
//!
//! ```sh
//! KAKU_UPDATE_SNAPSHOTS=1 cargo test --test snapshots
//! git diff --stat tests/snapshots
//! ```
//!
//! When an image differs, the new one is written next to the test build, in
//! `target/tmp/snapshots/`, for comparison.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

/// Where the drawings are.
const SOURCES: &[&str] = &[
    "claude-plugin/skills/kaku/examples",
    "docs/examples",
    "docs/examples/habits",
    "docs/logo",
    "figma/test/fixtures",
    "vscode/test/fixtures",
];

/// Images are rendered at this scale, to keep the stored ones small. The
/// text snapshots hold the exact geometry.
const SCALE: &str = "0.5";

/// A pixel counts as changed when a channel moves by more than this, which
/// absorbs anti-aliasing noise between platforms.
const CHANNEL_TOLERANCE: u8 = 8;

/// An image matches when at most this share of its pixels changed.
const CHANGED_SHARE: f64 = 0.001;

fn drawings() -> Vec<PathBuf> {
    let mut found = Vec::new();
    for dir in SOURCES {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "kaku") {
                found.push(path);
            }
        }
    }
    found.sort();
    let mut names: Vec<_> = found.iter().map(|p| name(p)).collect();
    names.dedup();
    assert_eq!(names.len(), found.len(), "two drawings share a file name");
    found
}

fn name(drawing: &Path) -> String {
    drawing.file_stem().unwrap().to_string_lossy().into_owned()
}

fn updating() -> bool {
    std::env::var_os("KAKU_UPDATE_SNAPSHOTS").is_some_and(|v| v != "0")
}

fn scratch() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("snapshots");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A home for kaku whose font cache holds the test fonts. They go in the
/// cache rather than --fonts-dir because they are the files kaku downloads,
/// which Google Fonts sometimes names oddly inside (Figtree's say "Figtree
/// Light"); kaku trusts the cache's file names, --fonts-dir the names inside.
fn home() -> &'static Path {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let home = scratch().join("home");
        let _ = std::fs::remove_dir_all(&home);
        let cache = if cfg!(target_os = "macos") {
            home.join("Library/Caches")
        } else {
            home.join(".cache")
        };
        let fonts = cache.join("kaku/fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        for entry in std::fs::read_dir("tests/fonts").unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "ttf") {
                std::fs::copy(&path, fonts.join(path.file_name().unwrap())).unwrap();
            }
        }
        home
    })
}

/// Runs kaku with the test fonts only.
fn kaku(args: &[&str]) -> Output {
    let home = home();
    let output = Command::new(env!("CARGO_BIN_EXE_kaku"))
        .args(args)
        .arg("--no-font-download")
        .env("HOME", home)
        .env("XDG_CACHE_HOME", home.join(".cache"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("font '"),
        "kaku {} needs a font that tests/fonts lacks (see tests/fonts/README.md):\n{stderr}",
        args.join(" ")
    );
    output
}

fn snapshot_path(drawing: &Path, ext: &str) -> PathBuf {
    Path::new("tests/snapshots").join(format!("{}.{ext}", name(drawing)))
}

/// Compares text output with its snapshot, or rewrites it. Returns a
/// description of the difference.
fn check_text(drawing: &Path, ext: &str, actual: &str) -> Option<String> {
    let path = snapshot_path(drawing, ext);
    if updating() {
        std::fs::write(&path, actual).unwrap();
        return None;
    }
    let Ok(expected) = std::fs::read_to_string(&path) else {
        return Some(format!("{}: no snapshot", path.display()));
    };
    if expected == actual {
        return None;
    }
    let (expected_lines, actual_lines): (Vec<_>, Vec<_>) =
        (expected.lines().collect(), actual.lines().collect());
    let line = (0..expected_lines.len().max(actual_lines.len()))
        .find(|&i| expected_lines.get(i) != actual_lines.get(i))
        .unwrap_or(0);
    Some(format!(
        "{}:{}: differs\n  expected: {}\n  actual:   {}",
        path.display(),
        line + 1,
        expected_lines.get(line).unwrap_or(&"(end of file)"),
        actual_lines.get(line).unwrap_or(&"(end of file)"),
    ))
}

fn report(kind: &str, failures: Vec<String>) {
    assert!(
        failures.is_empty(),
        "{} {kind} snapshot(s) differ (KAKU_UPDATE_SNAPSHOTS=1 rewrites them):\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn describe() {
    let mut failures = Vec::new();
    for drawing in drawings() {
        let output = kaku(&["describe", drawing.to_str().unwrap()]);
        assert!(
            output.status.success(),
            "kaku describe {} failed",
            drawing.display()
        );
        failures.extend(check_text(&drawing, "describe.txt", &stdout(&output)));
    }
    report("describe", failures);
}

#[test]
fn lint() {
    let mut failures = Vec::new();
    for drawing in drawings() {
        // Lint exits with an error when it finds errors; some fixtures have
        // them on purpose, so the exit code is part of the snapshot.
        let output = kaku(&["lint", drawing.to_str().unwrap()]);
        let text = format!(
            "{}exit: {}\n",
            stdout(&output),
            output.status.code().unwrap_or(-1)
        );
        failures.extend(check_text(&drawing, "lint.txt", &text));
    }
    report("lint", failures);
}

#[test]
fn stats() {
    let mut failures = Vec::new();
    for drawing in drawings() {
        let output = kaku(&["stats", drawing.to_str().unwrap()]);
        assert!(
            output.status.success(),
            "kaku stats {} failed",
            drawing.display()
        );
        failures.extend(check_text(&drawing, "stats.txt", &stdout(&output)));
    }
    report("stats", failures);
}

#[test]
fn render() {
    let mut failures = Vec::new();
    for drawing in drawings() {
        let expected_path = snapshot_path(&drawing, "png");
        let out = if updating() {
            expected_path.clone()
        } else {
            scratch().join(format!("{}.png", name(&drawing)))
        };
        let output = kaku(&[
            drawing.to_str().unwrap(),
            "-s",
            SCALE,
            "-e",
            out.to_str().unwrap(),
        ]);
        assert!(
            output.status.success(),
            "rendering {} failed",
            drawing.display()
        );
        if updating() {
            continue;
        }
        failures.extend(compare_image(&expected_path, &out));
    }
    report("image", failures);
}

/// `kaku help`'s list of topics, which agents read before they look one up:
/// its names, summaries and sizes.
#[test]
fn help_topics() {
    let output = Command::new(env!("CARGO_BIN_EXE_kaku"))
        .arg("help")
        .output()
        .unwrap();
    assert!(output.status.success(), "kaku help failed");
    report(
        "help",
        check_text(Path::new("help"), "txt", &stdout(&output))
            .into_iter()
            .collect(),
    );
}

/// `kaku help COMMAND` is still the command's own help, as `--help` prints
/// it, with a pointer to the topic about it.
#[test]
fn help_for_a_command() {
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_kaku"))
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "kaku {} failed", args.join(" "));
        stdout(&output)
    };
    let help = run(&["help", "lint"]);
    let flag = run(&["lint", "--help"]);
    assert!(help.starts_with(&flag), "{help}");
    assert!(help[flag.len()..].contains("kaku help checks"), "{help}");
    assert_eq!(run(&["help", "serve"]), run(&["serve", "--help"]));
}

/// Each drawing, built into a .penpot file, renders as the drawing does: what
/// `kaku build` writes and what kaku reads from .penpot files agree.
#[test]
fn penpot_round_trip() {
    if updating() {
        return;
    }
    let mut failures = Vec::new();
    for drawing in drawings() {
        let penpot = scratch().join(format!("{}.penpot", name(&drawing)));
        let output = kaku(&[
            "build",
            drawing.to_str().unwrap(),
            "-o",
            penpot.to_str().unwrap(),
        ]);
        assert!(
            output.status.success(),
            "building {} failed",
            drawing.display()
        );
        let out = scratch().join(format!("{}.penpot.png", name(&drawing)));
        let output = kaku(&[
            penpot.to_str().unwrap(),
            "-s",
            SCALE,
            "-e",
            out.to_str().unwrap(),
        ]);
        assert!(
            output.status.success(),
            "rendering {} failed",
            penpot.display()
        );
        failures.extend(compare_image(&snapshot_path(&drawing, "png"), &out));
    }
    report("round-trip image", failures);
}

/// Compares an image with its snapshot. Returns a description of the
/// difference.
fn compare_image(expected_path: &Path, out: &Path) -> Option<String> {
    let Ok(expected) = image::open(expected_path) else {
        return Some(format!("{}: no snapshot", expected_path.display()));
    };
    let (expected, actual) = (expected.to_rgba8(), image::open(out).unwrap().to_rgba8());
    if expected.dimensions() != actual.dimensions() {
        return Some(format!(
            "{}: size {:?}, now {:?} (see {})",
            expected_path.display(),
            expected.dimensions(),
            actual.dimensions(),
            out.display()
        ));
    }
    let changed = expected
        .pixels()
        .zip(actual.pixels())
        .filter(|(a, b)| {
            a.0.iter()
                .zip(b.0)
                .any(|(x, y)| x.abs_diff(y) > CHANNEL_TOLERANCE)
        })
        .count();
    let share = changed as f64 / (expected.width() * expected.height()) as f64;
    (share > CHANGED_SHARE).then(|| {
        format!(
            "{}: {changed} pixels ({:.2}%) changed (see {})",
            expected_path.display(),
            share * 100.0,
            out.display()
        )
    })
}

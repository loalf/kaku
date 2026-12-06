//! Findings reported by the .kaku compiler and the linter.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Error,
    Warning,
    Hint,
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Level::Error => "error",
            Level::Warning => "warning",
            Level::Hint => "hint",
        })
    }
}

#[derive(Debug, Clone)]
pub struct Diag {
    /// 1-based source line, when the finding comes from a .kaku file.
    pub line: Option<usize>,
    pub level: Level,
    /// Layer path such as `Cooking pot/Pot/Band`; empty for syntax errors.
    pub path: String,
    pub msg: String,
    /// When the finding is in an imported file: that file (as a path from
    /// the current folder, like the drawing's) and the line in it. `line`
    /// is then the line of the drawing's `import` that brought it in.
    pub imported: Option<(String, usize)>,
}

impl Diag {
    pub fn error(line: usize, msg: impl Into<String>) -> Diag {
        Diag {
            line: Some(line),
            level: Level::Error,
            path: String::new(),
            msg: msg.into(),
            imported: None,
        }
    }

    /// The layer path as findings print it (one line, long names shortened);
    /// `None` for syntax errors.
    pub fn layer(&self) -> Option<String> {
        (!self.path.is_empty()).then(|| clean_path(&self.path))
    }

    /// The message, after the imported file and line it is in, if any.
    pub fn located_msg(&self) -> String {
        match &self.imported {
            Some((file, line)) => format!("{file}:{line}: {}", self.msg),
            None => self.msg.clone(),
        }
    }

    /// For JSON reports: `{"file", "line"}` of a finding in an imported
    /// file, `null` otherwise.
    pub fn imported_json(&self) -> serde_json::Value {
        match &self.imported {
            Some((file, line)) => serde_json::json!({ "file": file, "line": line }),
            None => serde_json::Value::Null,
        }
    }

    /// `file:line: level: path: message`, the usual compiler format. A
    /// finding in an imported file gives that file and line.
    pub fn format(&self, file: &str) -> String {
        let loc = match (&self.imported, self.line) {
            (Some((f, l)), _) => format!("{f}:{l}"),
            (None, Some(l)) => format!("{file}:{l}"),
            (None, None) => file.to_string(),
        };
        if self.path.is_empty() {
            format!("{loc}: {}: {}", self.level, self.msg)
        } else {
            format!(
                "{loc}: {}: {}: {}",
                self.level,
                clean_path(&self.path),
                self.msg
            )
        }
    }
}

/// One line, with very long layer names (often a text's content) shortened.
fn clean_path(path: &str) -> String {
    path.split('/')
        .map(|part| {
            let flat: String = part.split_whitespace().collect::<Vec<_>>().join(" ");
            if flat.chars().count() > 40 {
                format!("{}…", flat.chars().take(39).collect::<String>())
            } else {
                flat
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Sort by line (unknown lines last; those in imported files at their
/// `import`, after the drawing's own), then severity.
pub fn sort(diags: &mut [Diag]) {
    diags.sort_by(|a, b| {
        let la = a.line.unwrap_or(usize::MAX);
        let lb = b.line.unwrap_or(usize::MAX);
        la.cmp(&lb)
            .then_with(|| a.imported.cmp(&b.imported))
            .then(a.level.cmp(&b.level))
            .then(a.path.cmp(&b.path))
    });
}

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
}

impl Diag {
    pub fn error(line: usize, msg: impl Into<String>) -> Diag {
        Diag {
            line: Some(line),
            level: Level::Error,
            path: String::new(),
            msg: msg.into(),
        }
    }

    /// The layer path as findings print it (one line, long names shortened);
    /// `None` for syntax errors.
    pub fn layer(&self) -> Option<String> {
        (!self.path.is_empty()).then(|| clean_path(&self.path))
    }

    /// `file:line: level: path: message`, the usual compiler format.
    pub fn format(&self, file: &str) -> String {
        let loc = match self.line {
            Some(l) => format!("{file}:{l}"),
            None => file.to_string(),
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

/// Sort by line (unknown lines last), then severity.
pub fn sort(diags: &mut [Diag]) {
    diags.sort_by(|a, b| {
        let la = a.line.unwrap_or(usize::MAX);
        let lb = b.line.unwrap_or(usize::MAX);
        la.cmp(&lb)
            .then(a.level.cmp(&b.level))
            .then(a.path.cmp(&b.path))
    });
}

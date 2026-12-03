//! A tiny SVG element tree with serialization.

use std::fmt::Write;

#[derive(Debug, Clone)]
pub enum Node {
    El(El),
    Text(String),
}

#[derive(Debug, Clone, Default)]
pub struct El {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub style: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl El {
    pub fn new(tag: &str) -> El {
        El {
            tag: tag.to_string(),
            ..Default::default()
        }
    }

    /// Set (or replace) an attribute.
    pub fn set(&mut self, k: &str, v: impl ToString) -> &mut Self {
        let v = v.to_string();
        if let Some(e) = self.attrs.iter_mut().find(|(n, _)| n == k) {
            e.1 = v;
        } else {
            self.attrs.push((k.to_string(), v));
        }
        self
    }

    pub fn attr(mut self, k: &str, v: impl ToString) -> Self {
        self.set(k, v);
        self
    }

    pub fn attr_opt(mut self, k: &str, v: Option<impl ToString>) -> Self {
        if let Some(v) = v {
            self.set(k, v);
        }
        self
    }

    pub fn get(&self, k: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.as_str())
    }

    pub fn unset(&mut self, k: &str) -> &mut Self {
        self.attrs.retain(|(n, _)| n != k);
        self
    }

    pub fn set_style(&mut self, k: &str, v: impl ToString) -> &mut Self {
        let v = v.to_string();
        if let Some(e) = self.style.iter_mut().find(|(n, _)| n == k) {
            e.1 = v;
        } else {
            self.style.push((k.to_string(), v));
        }
        self
    }

    pub fn get_style(&self, k: &str) -> Option<&str> {
        self.style
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.as_str())
    }

    pub fn unset_style(&mut self, k: &str) -> &mut Self {
        self.style.retain(|(n, _)| n != k);
        self
    }

    pub fn child(mut self, n: impl Into<Node>) -> Self {
        self.children.push(n.into());
        self
    }

    pub fn push(&mut self, n: impl Into<Node>) {
        self.children.push(n.into());
    }

    pub fn extend(&mut self, nodes: impl IntoIterator<Item = Node>) {
        self.children.extend(nodes);
    }

    pub fn write(&self, out: &mut String) {
        out.push('<');
        out.push_str(&self.tag);
        for (k, v) in &self.attrs {
            let _ = write!(out, " {}=\"{}\"", k, escape(v));
        }
        if !self.style.is_empty() {
            out.push_str(" style=\"");
            for (k, v) in &self.style {
                let _ = write!(out, "{}:{};", k, escape(v));
            }
            out.push('"');
        }
        if self.children.is_empty() {
            out.push_str("/>");
            return;
        }
        out.push('>');
        for c in &self.children {
            c.write(out);
        }
        let _ = write!(out, "</{}>", self.tag);
    }
}

impl std::fmt::Display for El {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = String::new();
        self.write(&mut s);
        f.write_str(&s)
    }
}

impl Node {
    pub fn write(&self, out: &mut String) {
        match self {
            Node::El(e) => e.write(out),
            Node::Text(t) => out.push_str(&escape(t)),
        }
    }
}

impl From<El> for Node {
    fn from(e: El) -> Node {
        Node::El(e)
    }
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Characters that are not allowed in XML 1.0.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

//! A tiny SVG element tree with serialization.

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
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            escape_into(out, v);
            out.push('"');
        }
        if !self.style.is_empty() {
            out.push_str(" style=\"");
            for (k, v) in &self.style {
                out.push_str(k);
                out.push(':');
                escape_into(out, v);
                out.push(';');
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
        out.push_str("</");
        out.push_str(&self.tag);
        out.push('>');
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
            Node::Text(t) => escape_into(out, t),
        }
    }
}

impl From<El> for Node {
    fn from(e: El) -> Node {
        Node::El(e)
    }
}

/// Append `s` to `out`, escaped for XML text and quoted attribute values.
pub fn escape_into(out: &mut String, s: &str) {
    // Copy the runs between the bytes that need escaping whole: most values
    // (numbers, ids, base64 image data) have none. Those bytes are all
    // ASCII, which never occurs inside a multi-byte UTF-8 character, so the
    // runs are whole characters.
    let mut run = 0;
    for (i, b) in s.bytes().enumerate() {
        let entity = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\'' => "&apos;",
            // Characters that are not allowed in XML 1.0.
            b if b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r') => "",
            _ => continue,
        };
        out.push_str(&s[run..i]);
        out.push_str(entity);
        run = i + 1;
    }
    out.push_str(&s[run..]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn escaped(s: &str) -> String {
        let mut out = String::from("[");
        escape_into(&mut out, s);
        out
    }

    #[test]
    fn escapes_markup_and_drops_characters_xml_does_not_allow() {
        assert_eq!(escaped("plain 1.5"), "[plain 1.5");
        assert_eq!(
            escaped(r#"<a href="x">Tom & 'Jo'</a>"#),
            "[&lt;a href=&quot;x&quot;&gt;Tom &amp; &apos;Jo&apos;&lt;/a&gt;"
        );
        assert_eq!(escaped("a\u{1}b\tc\nd\re\u{1f}"), "[ab\tc\nd\re");
        assert_eq!(escaped("café <ñ> 日本&"), "[café &lt;ñ&gt; 日本&amp;");
        assert_eq!(escaped(""), "[");
    }

    #[test]
    fn writes_attributes_styles_and_text_escaped() {
        let mut el = El::new("text")
            .attr("title", "a<b")
            .child(Node::Text("x & y".into()));
        el.set_style("font-family", "\"Noto Sans\"");
        assert_eq!(
            el.to_string(),
            r#"<text title="a&lt;b" style="font-family:&quot;Noto Sans&quot;;">x &amp; y</text>"#
        );
        assert_eq!(El::new("rect").attr("x", 1).to_string(), r#"<rect x="1"/>"#);
    }
}

//! Splitting .kaku source into indented lines of tokens.

use crate::diag::Diag;

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    /// A bare word: keyword, name, number, `X,Y`, `WxH`, colour, flag.
    Word(String),
    /// A double-quoted string.
    Str(String),
    /// `key=value` (the value may have been quoted).
    Kv(String, String),
}

#[derive(Debug)]
pub struct Line {
    pub line: usize,
    pub indent: usize,
    pub toks: Vec<Tok>,
}

fn read_quoted(chars: &[char], i: &mut usize, line: usize) -> Result<String, Diag> {
    // chars[*i] is the opening quote.
    *i += 1;
    let mut out = String::new();
    while *i < chars.len() {
        let c = chars[*i];
        *i += 1;
        match c {
            '"' => return Ok(out),
            '\\' if *i < chars.len() => {
                let e = chars[*i];
                *i += 1;
                out.push(match e {
                    'n' => '\n',
                    't' => '\t',
                    other => other,
                });
            }
            _ => out.push(c),
        }
    }
    Err(Diag::error(
        line,
        "unterminated string (missing closing \")",
    ))
}

/// An option key that quotes a name with spaces, as an override target can:
/// `"Meta text"=`, `"Meta text".color=`, `Cta/"Meta text"=`. Each
/// `/`-separated part is bare or quoted, a quoted one followed directly by
/// `/`, `.` or `=`, and `.attr` may follow the last part. Returns the key
/// and the position after its `=`, or `None` when the token is no such key.
fn quoted_key(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut key = String::new();
    let mut j = start;
    let mut quoted = false;
    loop {
        if chars.get(j) == Some(&'"') {
            j += 1;
            loop {
                match *chars.get(j)? {
                    '"' => break,
                    '\\' => {
                        key.push(match *chars.get(j + 1)? {
                            'n' => '\n',
                            't' => '\t',
                            other => other,
                        });
                        j += 2;
                    }
                    c => {
                        key.push(c);
                        j += 1;
                    }
                }
            }
            j += 1;
            quoted = true;
        } else {
            while let Some(&c) = chars.get(j) {
                if matches!(c, '/' | '.' | '=' | '"' | '(' | ')') || c.is_whitespace() {
                    break;
                }
                key.push(c);
                j += 1;
            }
        }
        match chars.get(j) {
            Some('/') => {
                key.push('/');
                j += 1;
            }
            Some('.' | '=') => break,
            _ => return None,
        }
    }
    if !quoted {
        return None;
    }
    if chars[j] == '.' {
        key.push('.');
        j += 1;
        while let Some(&c) = chars.get(j) {
            if c == '=' {
                break;
            }
            if matches!(c, '"' | '/' | '.' | '(' | ')') || c.is_whitespace() {
                return None;
            }
            key.push(c);
            j += 1;
        }
    }
    (chars.get(j) == Some(&'=')).then_some((key, j + 1))
}

/// An option's value, from `i` (just after its `=`). A quoted value is a
/// string; in a list or a path, an item may be quoted too
/// (`hide=Status,"Action bar"`).
fn read_value(chars: &[char], i: &mut usize, line: usize) -> Result<String, Diag> {
    let mut buf = String::new();
    let mut depth = 0usize;
    while *i < chars.len() {
        let c = chars[*i];
        if depth == 0 && c.is_whitespace() {
            break;
        }
        if c == '"' && depth == 0 && (buf.is_empty() || buf.ends_with([',', '/'])) {
            buf.push_str(&read_quoted(chars, i, line)?);
            if !matches!(chars.get(*i), Some(',' | '/')) {
                break;
            }
            continue;
        }
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if !(depth > 0 && c.is_whitespace()) {
            buf.push(c);
        }
        *i += 1;
    }
    Ok(buf)
}

fn lex_line(text: &str, line: usize) -> Result<Vec<Tok>, Diag> {
    Ok(lex_spanned(text, line)?
        .into_iter()
        .map(|(t, _)| t)
        .collect())
}

/// Where each `key=value` option's value is on a line (without its
/// indent): its key, and the value's byte range, quotes included. The
/// design tokens drawer rewrites one value this way and leaves the rest of
/// the line as it was.
pub fn option_spans(text: &str) -> Vec<(String, std::ops::Range<usize>)> {
    let Ok(toks) = lex_spanned(text, 0) else {
        return Vec::new();
    };
    let bytes: Vec<usize> = text
        .char_indices()
        .map(|(b, _)| b)
        .chain([text.len()])
        .collect();
    toks.into_iter()
        .filter_map(|(t, span)| match (t, span) {
            (Tok::Kv(k, _), Some((a, b))) => Some((k, bytes[a]..bytes[b])),
            _ => None,
        })
        .collect()
}

/// The tokens of a line, each option with its value's span in chars.
/// A token, with the char span of its value when it is an option's.
type Spanned = (Tok, Option<(usize, usize)>);

fn lex_spanned(text: &str, line: usize) -> Result<Vec<Spanned>, Diag> {
    let chars: Vec<char> = text.chars().collect();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        if let Some((key, after)) = quoted_key(&chars, i) {
            i = after;
            let value = read_value(&chars, &mut i, line)?;
            toks.push((Tok::Kv(key, value), Some((after, i))));
            continue;
        }
        if chars[i] == '"' {
            toks.push((Tok::Str(read_quoted(&chars, &mut i, line)?), None));
            continue;
        }
        let mut buf = String::new();
        let mut key: Option<String> = None;
        let mut value_at = 0;
        let mut depth = 0usize;
        while i < chars.len() {
            let c = chars[i];
            if depth == 0 && c.is_whitespace() {
                break;
            }
            match c {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                '=' if depth == 0 => {
                    key = Some(std::mem::take(&mut buf));
                    i += 1;
                    value_at = i;
                    buf = read_value(&chars, &mut i, line)?;
                    break;
                }
                _ => {}
            }
            if !(depth > 0 && c.is_whitespace()) {
                buf.push(c);
            }
            i += 1;
        }
        match key {
            Some(k) if k.is_empty() => {
                return Err(Diag::error(
                    line,
                    format!(
                        "missing option name before '={buf}' (quote a name with spaces right before its =: \"Meta text\"=...)"
                    ),
                ));
            }
            Some(k) => toks.push((Tok::Kv(k, buf), Some((value_at, i)))),
            // `#` alone or `//` starts a comment.
            None if buf == "#" || buf.starts_with("//") => break,
            None => toks.push((Tok::Word(buf), None)),
        }
    }
    Ok(toks)
}

#[cfg(test)]
pub fn lex(src: &str) -> Result<Vec<Line>, Vec<Diag>> {
    lex_from(src, 0)
}

/// The lines of `src`, numbered from `before + 1`: an imported file's lines
/// come after those of the files read before it (see `import.rs`).
pub fn lex_from(src: &str, before: usize) -> Result<Vec<Line>, Vec<Diag>> {
    let mut out = Vec::new();
    let mut errors = Vec::new();
    for (n, raw) in src.lines().enumerate() {
        let line = before + n + 1;
        let body = raw.trim_start();
        if body.is_empty()
            || body.starts_with("//")
            || body == "#"
            || body.starts_with("# ")
            || body.starts_with("#\t")
        {
            continue;
        }
        let lead = &raw[..raw.len() - body.len()];
        if lead.contains('\t') {
            errors.push(Diag::error(line, "indent with spaces, not tabs"));
            continue;
        }
        match lex_line(body, line) {
            Ok(toks) if toks.is_empty() => {}
            Ok(toks) => out.push(Line {
                line,
                indent: lead.len(),
                toks,
            }),
            Err(e) => errors.push(e),
        }
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(s: &str) -> Vec<Tok> {
        lex_line(s, 1).unwrap()
    }

    #[test]
    fn words_strings_options() {
        assert_eq!(
            toks(r#"rect Body 90,172 220x152 pot r=0,0,44,44 label="a \"b\"" # note"#),
            vec![
                Tok::Word("rect".into()),
                Tok::Word("Body".into()),
                Tok::Word("90,172".into()),
                Tok::Word("220x152".into()),
                Tok::Word("pot".into()),
                Tok::Kv("r".into(), "0,0,44,44".into()),
                Tok::Kv("label".into(), "a \"b\"".into()),
            ]
        );
    }

    #[test]
    fn parentheses_keep_spaces_together() {
        assert_eq!(
            toks("rect A 0,0 10x10 fill=linear(#fff, #000, 90)"),
            vec![
                Tok::Word("rect".into()),
                Tok::Word("A".into()),
                Tok::Word("0,0".into()),
                Tok::Word("10x10".into()),
                Tok::Kv("fill".into(), "linear(#fff,#000,90)".into()),
            ]
        );
    }

    #[test]
    fn quoted_names_in_keys_and_lists() {
        let kv = |k: &str, v: &str| Tok::Kv(k.into(), v.into());
        assert_eq!(
            toks(r#"use Row "Meta text"="20 min" "Meta text".color=#fff Cta/"Big label"=Go"#)[2..],
            [
                kv("Meta text", "20 min"),
                kv("Meta text.color", "#fff"),
                kv("Cta/Big label", "Go"),
            ]
        );
        assert_eq!(
            toks(r#"use Row hide=Status,"Action bar" show="Tab bar"/Label,Icon"#)[2..],
            [
                kv("hide", "Status,Action bar"),
                kv("show", "Tab bar/Label,Icon"),
            ]
        );
        // A string followed by anything else is still a string.
        assert_eq!(
            toks(r#"text T "Hi"size=12 "a"b"#)[2..],
            [
                Tok::Str("Hi".into()),
                kv("size", "12"),
                Tok::Str("a".into()),
                Tok::Word("b".into()),
            ]
        );
        assert!(
            lex_line(r#"use Row "Meta text" ="x""#, 1)
                .unwrap_err()
                .msg
                .contains("quote a name with spaces right before its =")
        );
    }

    #[test]
    fn option_spans_cover_the_written_values() {
        let line = r#"color color.bg editor=#FFFFFF "a b"="x y" family="Plus Jakarta" # c"#;
        let spans = option_spans(line);
        let got: Vec<(&str, &str)> = spans
            .iter()
            .map(|(k, r)| (k.as_str(), &line[r.clone()]))
            .collect();
        assert_eq!(
            got,
            [
                ("editor", "#FFFFFF"),
                ("a b", "\"x y\""),
                ("family", "\"Plus Jakarta\"")
            ]
        );
        // Bytes, not chars: what comes before may be wider than one byte.
        let line = "font-family font café=Inter";
        let (_, r) = &option_spans(line)[0];
        assert_eq!(&line[r.clone()], "Inter");
    }

    #[test]
    fn comments_and_indent() {
        let lines = lex("# title\nboard B 10x10\n  rect R 0,0 1x1 // c\n").unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].indent, 2);
        assert_eq!(lines[1].toks.len(), 4);
        assert!(lex("board B 1x1\n\trect R 0,0 1x1").is_err());
    }
}

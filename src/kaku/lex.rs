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

fn lex_line(text: &str, line: usize) -> Result<Vec<Tok>, Diag> {
    let chars: Vec<char> = text.chars().collect();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        if chars[i] == '"' {
            toks.push(Tok::Str(read_quoted(&chars, &mut i, line)?));
            continue;
        }
        let mut buf = String::new();
        let mut key: Option<String> = None;
        let mut depth = 0usize;
        while i < chars.len() {
            let c = chars[i];
            if depth == 0 && c.is_whitespace() {
                break;
            }
            match c {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                '=' if key.is_none() && depth == 0 => {
                    key = Some(std::mem::take(&mut buf));
                    i += 1;
                    if i < chars.len() && chars[i] == '"' {
                        buf = read_quoted(&chars, &mut i, line)?;
                        break;
                    }
                    continue;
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
                    format!("missing option name before '={buf}'"),
                ));
            }
            Some(k) => toks.push(Tok::Kv(k, buf)),
            // `#` alone or `//` starts a comment.
            None if buf == "#" || buf.starts_with("//") => break,
            None => toks.push(Tok::Word(buf)),
        }
    }
    Ok(toks)
}

pub fn lex(src: &str) -> Result<Vec<Line>, Vec<Diag>> {
    let mut out = Vec::new();
    let mut errors = Vec::new();
    for (n, raw) in src.lines().enumerate() {
        let line = n + 1;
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
    fn comments_and_indent() {
        let lines = lex("# title\nboard B 10x10\n  rect R 0,0 1x1 // c\n").unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].indent, 2);
        assert_eq!(lines[1].toks.len(), 4);
        assert!(lex("board B 1x1\n\trect R 0,0 1x1").is_err());
    }
}

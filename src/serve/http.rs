//! Just enough HTTP/1.1 for `kaku serve`: GET requests, one per connection,
//! and responses with a body or an event stream.

use std::io::{self, Read, Write};

/// The most a request's line and headers may take.
const MAX_HEAD: usize = 16 * 1024;

/// A request's line and headers (`kaku serve` takes no bodies).
#[derive(Debug)]
pub(super) struct Request {
    pub(super) method: String,
    /// The path, decoded, without the query.
    pub(super) path: String,
    query: Vec<(String, String)>,
    headers: Vec<(String, String)>,
}

impl Request {
    /// Read a request's head from `stream`.
    pub(super) fn read(stream: &mut impl Read) -> io::Result<Request> {
        let mut head = Vec::new();
        let mut buf = [0u8; 1024];
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            if head.len() > MAX_HEAD {
                return Err(bad("request head too large"));
            }
            let n = stream.read(&mut buf)?;
            if n == 0 {
                return Err(bad("connection closed mid-request"));
            }
            head.extend_from_slice(&buf[..n]);
        }
        let head = String::from_utf8_lossy(&head);
        Request::parse(&head).ok_or_else(|| bad("malformed request"))
    }

    /// Parse `METHOD TARGET HTTP/1.x` and the header lines after it.
    pub(super) fn parse(head: &str) -> Option<Request> {
        let mut lines = head.split("\r\n");
        let mut parts = lines.next()?.split(' ');
        let (method, target, version) = (parts.next()?, parts.next()?, parts.next()?);
        if !version.starts_with("HTTP/1.") || parts.next().is_some() {
            return None;
        }
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let query = query
            .split('&')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let (k, v) = p.split_once('=').unwrap_or((p, ""));
                (decode(k), decode(v))
            })
            .collect();
        let headers = lines
            .take_while(|l| !l.is_empty())
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
            .collect();
        Some(Request {
            method: method.to_string(),
            path: decode_path(path),
            query,
            headers,
        })
    }

    /// A query parameter; `None` when missing or empty.
    pub(super) fn param(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
            .filter(|v| !v.is_empty())
    }

    /// Every value of a query parameter that may repeat, empty ones left out.
    pub(super) fn params<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.query
            .iter()
            .filter(move |(k, v)| k == name && !v.is_empty())
            .map(|(_, v)| v.as_str())
    }

    /// A header, by its name in any case.
    pub(super) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

/// Decode a query component: `+` is a space, `%XX` a byte.
pub(super) fn decode(s: &str) -> String {
    decode_path(&s.replace('+', " "))
}

/// Decode a path: `%XX` is a byte, and `+` stays itself.
fn decode_path(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(hi), Some(lo)) = (
                bytes.get(i + 1).copied().and_then(hex),
                bytes.get(i + 2).copied().and_then(hex),
            )
        {
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A complete response, sent with `Connection: close`.
pub(super) struct Response {
    pub(super) status: u16,
    pub(super) content_type: &'static str,
    pub(super) body: Vec<u8>,
}

impl Response {
    pub(super) fn ok(content_type: &'static str, body: impl Into<Vec<u8>>) -> Response {
        Response {
            status: 200,
            content_type,
            body: body.into(),
        }
    }

    pub(super) fn json(value: &serde_json::Value) -> Response {
        Response::ok("application/json", value.to_string())
    }

    /// An error page: the status and a line of text.
    pub(super) fn error(status: u16, text: &str) -> Response {
        Response {
            status,
            content_type: "text/plain; charset=utf-8",
            body: format!("{text}\n").into_bytes(),
        }
    }

    pub(super) fn write_to(&self, out: &mut impl Write) -> io::Result<()> {
        write!(
            out,
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
             Connection: close\r\n\r\n",
            self.status,
            reason(self.status),
            self.content_type,
            self.body.len()
        )?;
        out.write_all(&self.body)?;
        out.flush()
    }
}

/// The head of an event stream (`text/event-stream`), which stays open.
pub(super) fn write_event_stream_head(out: &mut impl Write) -> io::Result<()> {
    out.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
          Cache-Control: no-store\r\nConnection: keep-alive\r\n\r\n",
    )?;
    out.flush()
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_line_the_query_and_the_headers() {
        let r = Request::parse(
            "GET /api/render?target=1b2c&theme=Mode%2FDark+high&empty= HTTP/1.1\r\n\
             Host: 127.0.0.1:4000\r\nAccept: */*\r\n\r\n",
        )
        .unwrap();
        assert_eq!(r.method, "GET");
        assert_eq!(r.path, "/api/render");
        assert_eq!(r.param("target"), Some("1b2c"));
        assert_eq!(r.param("theme"), Some("Mode/Dark high"));
        assert_eq!(r.param("empty"), None);
        assert_eq!(r.param("missing"), None);
        assert_eq!(r.header("HOST"), Some("127.0.0.1:4000"));
        assert!(Request::parse("GET /\r\n\r\n").is_none());
        assert!(Request::parse("GET / SPDY/3\r\n\r\n").is_none());
    }

    #[test]
    fn reads_a_head_that_arrives_in_pieces() {
        let mut stream: &[u8] = b"GET /media/preview.js HTTP/1.1\r\nHost: x\r\n\r\n";
        let r = Request::read(&mut stream).unwrap();
        assert_eq!(r.path, "/media/preview.js");
        let mut cut: &[u8] = b"GET / HTTP/1.1\r\nHost: x\r\n";
        assert!(Request::read(&mut cut).is_err());
    }

    #[test]
    fn decodes_utf8_and_leaves_bad_escapes_alone() {
        assert_eq!(decode("Caf%C3%A9+Noir"), "Café Noir");
        assert_eq!(decode("100%"), "100%");
        assert_eq!(decode("%zz%4"), "%zz%4");
        assert_eq!(decode_path("/a+b%20c"), "/a+b c");
    }

    #[test]
    fn writes_a_response() {
        let mut out = Vec::new();
        Response::error(404, "nothing here")
            .write_to(&mut out)
            .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("HTTP/1.1 404 Not Found\r\n"));
        assert!(text.contains("Content-Length: 13\r\n"));
        assert!(text.ends_with("\r\n\r\nnothing here\n"));
    }
}

//! Reads a request piece by piece.

use super::chunked::Chunked;
use super::headers::Headers;
use super::method::Method;
use super::status::Status;

pub const MAX_HEAD: usize = 32 * 1024;

impl Request {
    /// HTTP/1.1 keeps the connection open unless told `close`; 1.0 only if told `keep-alive`.
    pub fn keep_alive(&self) -> bool {
        let connection = self.headers.get("Connection").unwrap_or_default();
        if self.version == "HTTP/1.0" {
            connection.eq_ignore_ascii_case("keep-alive")
        } else {
            !connection.eq_ignore_ascii_case("close")
        }
    }
}

#[derive(Debug, Clone)]
pub struct Request {
    pub method: Method,
    /// The target as sent, e.g. `/a%20b?x=1`.
    pub target: String,
    /// Decoded path, e.g. `/a b`.
    pub path: String,
    /// Raw query string, without the `?`.
    pub query: String,
    pub version: String,
    pub headers: Headers,
    pub body: Vec<u8>,
}

#[derive(Debug)]
enum State {
    Head,
    Body(Request, usize),
    Chunked(Request, Chunked),
}

/// Keeps its place between reads, so a request can arrive in any number of pieces.
#[derive(Debug)]
pub struct RequestParser {
    state: State,
    limit: usize,
}

impl Default for RequestParser {
    fn default() -> Self {
        Self {
            state: State::Head,
            limit: 0,
        }
    }
}

impl RequestParser {
    /// Takes bytes from the front of `buf`. Returns the request once it is complete;
    /// bytes after it stay in `buf` for the next request.
    /// `body_limit` is asked once the head is read (the limit depends on the server).
    pub fn feed(
        &mut self,
        buf: &mut Vec<u8>,
        body_limit: impl Fn(&Request) -> usize,
    ) -> Result<Option<Request>, Status> {
        loop {
            match std::mem::replace(&mut self.state, State::Head) {
                State::Head => {
                    let Some(request) = take_head(buf)? else {
                        return Ok(None);
                    };
                    self.limit = body_limit(&request);
                    self.state = body_state(request, self.limit)?;
                }
                State::Body(mut request, remaining) => {
                    let n = remaining.min(buf.len());
                    request.body.extend(buf.drain(..n));
                    if n == remaining {
                        return Ok(Some(request));
                    }
                    self.state = State::Body(request, remaining - n);
                    return Ok(None);
                }
                State::Chunked(mut request, mut chunked) => {
                    if chunked.feed(buf, self.limit)? {
                        request.body = chunked.body;
                        return Ok(Some(request));
                    }
                    self.state = State::Chunked(request, chunked);
                    return Ok(None);
                }
            }
        }
    }

    /// True while nothing of the next request has been read.
    pub fn is_idle(&self) -> bool {
        matches!(self.state, State::Head)
    }
}

fn body_state(request: Request, limit: usize) -> Result<State, Status> {
    let encoding = request.headers.get("Transfer-Encoding");
    let length = request.headers.get("Content-Length");
    match (encoding, length) {
        (Some(_), Some(_)) => Err(Status::BadRequest),
        (Some(encoding), None) if encoding.eq_ignore_ascii_case("chunked") => {
            Ok(State::Chunked(request, Chunked::new()))
        }
        (Some(_), None) => Err(Status::BadRequest),
        (None, Some(length)) => {
            let length: usize = length.trim().parse().map_err(|_| Status::BadRequest)?;
            if length > limit {
                return Err(Status::PayloadTooLarge);
            }
            Ok(State::Body(request, length))
        }
        (None, None) => Ok(State::Body(request, 0)),
    }
}

/// Removes the request line and headers from `buf` once they are all there.
fn take_head(buf: &mut Vec<u8>) -> Result<Option<Request>, Status> {
    // Empty lines before a request are allowed (RFC 9112, 2.2).
    let blank = buf
        .iter()
        .take_while(|&&b| b == b'\r' || b == b'\n')
        .count();
    buf.drain(..blank);

    let Some(end) = head_end(buf) else {
        return if buf.len() > MAX_HEAD {
            Err(Status::BadRequest)
        } else {
            Ok(None)
        };
    };
    if end > MAX_HEAD {
        return Err(Status::BadRequest);
    }
    let head: Vec<u8> = buf.drain(..end).collect();
    let head = String::from_utf8(head).map_err(|_| Status::BadRequest)?;
    parse_head(&head).map(Some)
}

/// Where the head ends: after the first empty line (`\n\n` or `\n\r\n`).
fn head_end(buf: &[u8]) -> Option<usize> {
    (0..buf.len()).find_map(|i| match buf.get(i..) {
        Some([b'\n', b'\n', ..]) => Some(i + 2),
        Some([b'\n', b'\r', b'\n', ..]) => Some(i + 3),
        _ => None,
    })
}

fn parse_head(head: &str) -> Result<Request, Status> {
    let mut lines = head.lines().map(|line| line.trim_end_matches('\r'));
    let request_line = lines.next().unwrap_or_default();
    let parts: Vec<&str> = request_line.split(' ').collect();
    let [method, target, version] = parts[..] else {
        return Err(Status::BadRequest);
    };
    let method = Method::parse(method).ok_or(Status::BadRequest)?;
    if !target.starts_with('/') || !matches!(version, "HTTP/1.1" | "HTTP/1.0") {
        return Err(Status::BadRequest);
    }
    let (raw_path, query) = target.split_once('?').unwrap_or((target, ""));
    let path = percent_decode(raw_path).ok_or(Status::BadRequest)?;

    let mut headers = Headers::new();
    for line in lines.take_while(|line| !line.is_empty()) {
        let (name, value) = line.split_once(':').ok_or(Status::BadRequest)?;
        if name.is_empty() || name.contains(char::is_whitespace) {
            return Err(Status::BadRequest);
        }
        headers.add(name, value.trim());
    }
    if version == "HTTP/1.1" && !headers.has("Host") {
        return Err(Status::BadRequest);
    }
    let lengths: Vec<&str> = headers.get_all("Content-Length").collect();
    if lengths.windows(2).any(|pair| pair[0] != pair[1]) {
        return Err(Status::BadRequest);
    }

    Ok(Request {
        method,
        target: target.to_string(),
        path,
        query: query.to_string(),
        version: version.to_string(),
        headers,
        body: Vec::new(),
    })
}

/// `%20` -> ` `. `None` on a broken escape, bad UTF-8 or a NUL byte.
pub fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        if byte == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(byte);
            i += 1;
        }
    }
    let decoded = String::from_utf8(out).ok()?;
    (!decoded.contains('\0')).then_some(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_all(data: &[u8], limit: usize) -> Result<Option<Request>, Status> {
        RequestParser::default().feed(&mut data.to_vec(), |_| limit)
    }

    #[test]
    fn simple_get() {
        let request = parse_all(
            b"GET /a%20b/c?x=1&y=%20 HTTP/1.1\r\nHost: localhost\r\nX-A:  1 \r\n\r\n",
            0,
        )
        .unwrap()
        .unwrap();
        assert_eq!(request.method, Method::Get);
        assert_eq!(request.path, "/a b/c");
        assert_eq!(request.query, "x=1&y=%20");
        assert_eq!(request.headers.get("host"), Some("localhost"));
        assert_eq!(request.headers.get("x-a"), Some("1"));
        assert!(request.body.is_empty());
    }

    #[test]
    fn byte_by_byte_with_body_and_next_request() {
        let data = b"\r\nPOST /up HTTP/1.1\nHost: x\nContent-Length: 5\n\nhelloGET";
        let mut parser = RequestParser::default();
        let mut buf = Vec::new();
        let mut request = None;
        for byte in data {
            buf.push(*byte);
            if let Some(done) = parser.feed(&mut buf, |_| 100).unwrap() {
                request = Some(done);
                break;
            }
        }
        let request = request.unwrap();
        assert_eq!(request.method, Method::Post);
        assert_eq!(request.body, b"hello");
        assert!(parser.is_idle());
    }

    #[test]
    fn chunked_body() {
        let data = b"POST / HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let request = parse_all(data, 100).unwrap().unwrap();
        assert_eq!(request.body, b"hello world");
    }

    #[test]
    fn waits_for_more() {
        assert!(parse_all(b"GET / HTTP/1.1\r\nHost: x\r\n", 0)
            .unwrap()
            .is_none());
        assert!(parse_all(
            b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 9\r\n\r\nabc",
            100
        )
        .unwrap()
        .is_none());
    }

    #[test]
    fn bad_requests() {
        for data in [
            &b"GET\r\n\r\n"[..],
            b"GET / HTTP/1.1 extra\r\nHost: x\r\n\r\n",
            b"get / HTTP/1.1\r\nHost: x\r\n\r\n",
            b"GET nopath HTTP/1.1\r\nHost: x\r\n\r\n",
            b"GET / HTTP/2.0\r\nHost: x\r\n\r\n",
            b"GET / HTTP/1.1\r\n\r\n",
            b"GET / HTTP/1.1\r\nHost: x\r\nno colon\r\n\r\n",
            b"GET /%zz HTTP/1.1\r\nHost: x\r\n\r\n",
            b"GET /%00 HTTP/1.1\r\nHost: x\r\n\r\n",
            b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: abc\r\n\r\n",
            b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n",
            b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n",
            b"POST / HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: gzip\r\n\r\n",
        ] {
            let result = parse_all(data, 100).map(|r| r.is_some());
            assert_eq!(result, Err(Status::BadRequest), "{}", String::from_utf8_lossy(data));
        }
    }

    #[test]
    fn head_too_big() {
        let mut data = b"GET / HTTP/1.1\r\nHost: x\r\nX: ".to_vec();
        data.resize(MAX_HEAD + 10, b'a');
        assert_eq!(
            parse_all(&data, 0).map(|r| r.is_some()),
            Err(Status::BadRequest)
        );
    }

    #[test]
    fn body_too_big() {
        let data = b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 11\r\n\r\n";
        assert_eq!(
            parse_all(data, 10).map(|r| r.is_some()),
            Err(Status::PayloadTooLarge)
        );
        let data =
            b"POST / HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n6\r\nhello!\r\n6\r\n";
        assert_eq!(
            parse_all(data, 10).map(|r| r.is_some()),
            Err(Status::PayloadTooLarge)
        );
    }
}

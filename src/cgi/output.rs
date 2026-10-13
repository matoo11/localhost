//! Splits the script output into headers + body.

use crate::http::response::Response;
use crate::http::status::Status;

/// `None` if the output has no header block (the script is broken).
pub fn parse(output: &[u8]) -> Option<Response> {
    let (head_len, body_start) = (0..output.len()).find_map(|i| match output.get(i..) {
        Some([b'\r', b'\n', b'\r', b'\n', ..]) => Some((i, i + 4)),
        Some([b'\n', b'\n', ..]) => Some((i, i + 2)),
        _ => None,
    })?;
    let head = String::from_utf8_lossy(output.get(..head_len)?).to_string();
    let body = output.get(body_start..)?.to_vec();

    let mut status = None;
    let mut headers = Vec::new();
    for line in head.lines().map(|line| line.trim_end_matches('\r')) {
        let (name, value) = line.split_once(':')?;
        let value = value.trim();
        if name.eq_ignore_ascii_case("Status") {
            let code = value.split(' ').next()?.parse().ok()?;
            status = Some(Status::from_code(code)?);
        } else if !name.eq_ignore_ascii_case("Content-Length")
            && !name.eq_ignore_ascii_case("Connection")
        {
            headers.push((name.to_string(), value.to_string()));
        }
    }
    let has_location = headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("Location"));
    let status = status.unwrap_or(if has_location {
        Status::Found
    } else {
        Status::Ok
    });

    let mut response = Response::new(status).body(body);
    for (name, value) in headers {
        response = response.header(&name, &value);
    }
    if !response.headers.has("Content-Type") && !has_location {
        response = response.header("Content-Type", "text/html; charset=utf-8");
    }
    Some(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_and_body() {
        let response = parse(b"Content-Type: text/plain\r\nX-A: 1\r\n\r\nhello\n\nworld").unwrap();
        assert_eq!(response.status, Status::Ok);
        assert_eq!(response.headers.get("content-type"), Some("text/plain"));
        assert_eq!(response.headers.get("X-A"), Some("1"));
        assert_eq!(response.body, b"hello\n\nworld");
    }

    #[test]
    fn status_and_location() {
        let response = parse(b"Status: 404 Not Found\nContent-Type: text/html\n\nnope").unwrap();
        assert_eq!(response.status, Status::NotFound);

        let response = parse(b"Location: /\n\n").unwrap();
        assert_eq!(response.status, Status::Found);
    }

    #[test]
    fn broken() {
        assert!(parse(b"just text, no headers").is_none());
        assert!(parse(b"no colon here\n\nbody").is_none());
        assert!(parse(b"Status: abc\n\n").is_none());
    }
}

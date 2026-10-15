//! POST: raw body and multipart forms.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::error;
use crate::config::settings::RouteSettings;
use crate::http::request::Request;
use crate::http::response::Response;
use crate::http::status::Status;

pub fn upload(route: &RouteSettings, request: &Request) -> Response {
    let Some(dir) = &route.upload_dir else {
        return error(Status::Forbidden);
    };
    let content_type = request.headers.get("Content-Type").unwrap_or_default();
    let files = match boundary(content_type) {
        Some(boundary) => match multipart_files(&request.body, &boundary) {
            Some(files) if !files.is_empty() => files,
            _ => return error(Status::BadRequest),
        },
        None => {
            let name = request
                .path
                .strip_prefix(&route.path)
                .unwrap_or_default()
                .to_string();
            vec![(name, request.body.as_slice())]
        }
    };

    let mut saved = Vec::new();
    for (name, content) in files {
        let path = free_path(dir, &safe_name(&name));
        if fs::write(&path, content).is_err() {
            return error(Status::InternalServerError);
        }
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        saved.push(format!(
            "{}/{}",
            route.path.trim_end_matches('/'),
            file_name
        ));
    }

    let links: String = saved
        .iter()
        .map(|url| format!("<li><a href=\"{url}\">{url}</a></li>\n"))
        .collect();
    let html = format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Uploaded</title></head>\n\
         <body><h1>201 Created</h1><ul>\n{links}</ul></body></html>\n"
    );
    let location = saved.first().cloned().unwrap_or_default();
    Response::html(Status::Created, &html).header("Location", &location)
}

/// `multipart/form-data; boundary=----abc` -> `----abc`
fn boundary(content_type: &str) -> Option<String> {
    let (kind, params) = content_type.split_once(';')?;
    if !kind.trim().eq_ignore_ascii_case("multipart/form-data") {
        return None;
    }
    params.split(';').find_map(|param| {
        let (key, value) = param.split_once('=')?;
        (key.trim().eq_ignore_ascii_case("boundary"))
            .then(|| value.trim().trim_matches('"').to_string())
    })
}

/// The parts that carry a file, as (file name, content).
fn multipart_files<'a>(body: &'a [u8], boundary: &str) -> Option<Vec<(String, &'a [u8])>> {
    let delimiter = format!("--{boundary}");
    let next_part = format!("\r\n--{boundary}");
    let mut pos = find(body, delimiter.as_bytes(), 0)? + delimiter.len();
    let mut files = Vec::new();
    loop {
        let rest = body.get(pos..)?;
        if rest.starts_with(b"--") {
            return Some(files);
        }
        pos += 2; // the \r\n after the delimiter
        let head_end = find(body, b"\r\n\r\n", pos)?;
        let head = String::from_utf8_lossy(body.get(pos..head_end)?);
        let start = head_end + 4;
        let end = find(body, next_part.as_bytes(), start)?;
        if let Some(name) = file_name(&head) {
            files.push((name, body.get(start..end)?));
        }
        pos = end + next_part.len();
    }
}

/// `filename="a.txt"` from the part's `Content-Disposition`. Empty: no file chosen.
fn file_name(head: &str) -> Option<String> {
    let disposition = head.lines().find(|line| {
        line.to_ascii_lowercase()
            .starts_with("content-disposition:")
    })?;
    let start = disposition.find("filename=\"")? + "filename=\"".len();
    let name = disposition.get(start..)?.split('"').next()?;
    (!name.is_empty()).then(|| name.to_string())
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|i| i + from)
}

/// Keeps only the last part of the name and safe characters: `../../etc/x y` -> `x_y`.
fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = base
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '-' | '_' => c,
            _ => '_',
        })
        .collect();
    let clean = clean.trim_start_matches('.');
    if clean.is_empty() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("upload-{nanos}.bin")
    } else {
        clean.to_string()
    }
}

/// `a.txt`, or `1-a.txt`, `2-a.txt` ... if it already exists.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let mut path = dir.join(name);
    let mut n = 1;
    while path.exists() {
        path = dir.join(format!("{n}-{name}"));
        n += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_names() {
        assert_eq!(safe_name("photo.png"), "photo.png");
        assert_eq!(safe_name("../../etc/passwd"), "passwd");
        assert_eq!(safe_name("C:\\x\\my file.txt"), "my_file.txt");
        assert_eq!(safe_name(".hidden"), "hidden");
        assert!(safe_name("..").starts_with("upload-"));
    }

    #[test]
    fn finds_boundary() {
        assert_eq!(
            boundary("multipart/form-data; boundary=----abc").as_deref(),
            Some("----abc")
        );
        assert_eq!(
            boundary("multipart/form-data; charset=utf-8; boundary=\"q\"").as_deref(),
            Some("q")
        );
        assert_eq!(boundary("text/plain"), None);
    }

    #[test]
    fn parses_multipart() {
        let body = b"--XX\r\n\
Content-Disposition: form-data; name=\"note\"\r\n\r\n\
just text\r\n\
--XX\r\n\
Content-Disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\n\
Content-Type: text/plain\r\n\r\n\
line1\r\nline2\r\n\
--XX\r\n\
Content-Disposition: form-data; name=\"empty\"; filename=\"\"\r\n\r\n\
\r\n\
--XX--\r\n";
        let files = multipart_files(body, "XX").unwrap();
        assert_eq!(files, vec![("a.txt".to_string(), &b"line1\r\nline2"[..])]);
        assert_eq!(multipart_files(b"--XX\r\nbroken", "XX"), None);
    }
}

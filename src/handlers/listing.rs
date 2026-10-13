//! The "Index of /..." page.

use std::fs;
use std::path::Path;

use super::error;
use crate::http::response::Response;
use crate::http::status::Status;

pub fn listing(dir: &Path, url_path: &str) -> Response {
    let Ok(entries) = fs::read_dir(dir) else {
        return error(Status::Forbidden);
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            if is_dir {
                format!("{name}/")
            } else {
                name
            }
        })
        .collect();
    names.sort();

    let title = escape_html(url_path);
    let mut html = format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Index of {title}</title></head>\n\
         <body><h1>Index of {title}</h1><hr><ul>\n<li><a href=\"../\">../</a></li>\n"
    );
    for name in names {
        html.push_str(&format!(
            "<li><a href=\"{}\">{}</a></li>\n",
            percent_encode(&name),
            escape_html(&name)
        ));
    }
    html.push_str("</ul><hr></body></html>\n");
    Response::html(Status::Ok, &html)
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_names() {
        assert_eq!(percent_encode("my file?.txt"), "my%20file%3F.txt");
        assert_eq!(escape_html("<a&b>"), "&lt;a&amp;b&gt;");
    }
}

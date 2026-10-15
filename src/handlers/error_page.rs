//! Default and custom error pages.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::config::settings::ServerSettings;
use crate::http::response::{Response, SERVER_NAME};
use crate::http::status::Status;

pub fn default_page(status: Status) -> Response {
    let title = format!("{} {}", status.code(), status.reason());
    let html = format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>{title}</title></head>\n\
         <body><center><h1>{title}</h1></center><hr><center>{SERVER_NAME}</center></body></html>\n"
    );
    Response::html(status, &html)
}

/// Swaps the body of an error response for the server's `error_page` file, if it has one.
pub fn with_custom_page(server: &ServerSettings, response: Response) -> Response {
    with_pages(&server.error_pages, response)
}

pub fn with_pages(pages: &HashMap<u16, PathBuf>, mut response: Response) -> Response {
    if response.status.code() < 400 {
        return response;
    }
    let Some(path) = pages.get(&response.status.code()) else {
        return response;
    };
    let Ok(body) = fs::read(path) else {
        return response;
    };
    response
        .headers
        .set("Content-Type", "text/html; charset=utf-8");
    response.body = body;
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_or_default() {
        let path = std::env::temp_dir().join(format!("localhost_404_{}.html", std::process::id()));
        fs::write(&path, "my 404").unwrap();
        let mut server = ServerSettings::default();
        server.error_pages.insert(404, path);
        server.error_pages.insert(500, "missing/file.html".into());

        let custom = with_custom_page(&server, default_page(Status::NotFound));
        assert_eq!(custom.body, b"my 404");

        let fallback = with_custom_page(&server, default_page(Status::InternalServerError));
        assert!(String::from_utf8_lossy(&fallback.body).contains("500 Internal Server Error"));

        let ok = with_custom_page(&server, Response::html(Status::Ok, "fine"));
        assert_eq!(ok.body, b"fine");
    }
}

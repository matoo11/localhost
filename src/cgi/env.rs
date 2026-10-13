//! PATH_INFO, QUERY_STRING, CONTENT_LENGTH ...

use std::path::Path;

use super::Script;
use crate::http::request::Request;
use crate::http::response::SERVER_NAME;

pub struct ServerInfo<'a> {
    pub name: &'a str,
    pub port: u16,
    pub remote_addr: &'a str,
}

pub fn build(
    request: &Request,
    script: &Script,
    script_file: &Path,
    server: &ServerInfo,
) -> Vec<(String, String)> {
    let mut env = vec![
        ("GATEWAY_INTERFACE", "CGI/1.1".to_string()),
        ("SERVER_PROTOCOL", request.version.clone()),
        ("SERVER_SOFTWARE", SERVER_NAME.to_string()),
        ("SERVER_NAME", server.name.to_string()),
        ("SERVER_PORT", server.port.to_string()),
        ("REMOTE_ADDR", server.remote_addr.to_string()),
        ("REQUEST_METHOD", request.method.as_str().to_string()),
        ("REQUEST_URI", request.target.clone()),
        ("SCRIPT_NAME", script.url.clone()),
        ("SCRIPT_FILENAME", script_file.display().to_string()),
        ("PATH_INFO", script.path_info.clone()),
        ("QUERY_STRING", request.query.clone()),
        ("REDIRECT_STATUS", "200".to_string()),
        ("PATH", std::env::var("PATH").unwrap_or_default()),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_string(), value))
    .collect::<Vec<_>>();

    if !request.body.is_empty() || request.headers.has("Content-Length") {
        env.push(("CONTENT_LENGTH".into(), request.body.len().to_string()));
    }
    if let Some(content_type) = request.headers.get("Content-Type") {
        env.push(("CONTENT_TYPE".into(), content_type.to_string()));
    }
    // Every header as HTTP_NAME: Cookie -> HTTP_COOKIE, User-Agent -> HTTP_USER_AGENT.
    for (name, value) in request.headers.iter() {
        let name = name.to_ascii_uppercase().replace('-', "_");
        if name != "CONTENT_LENGTH" && name != "CONTENT_TYPE" {
            env.push((format!("HTTP_{name}"), value.to_string()));
        }
    }
    env
}

//! Catches config mistakes before the server starts.
//!
//! The parser already rejects unknown options, bad ports and unclosed `{`.
//! These checks look at the whole config once it is read.

use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::path::Path;

use super::settings::{Config, RouteSettings, ServerSettings};

/// Returns the first mistake found, as a message for the user.
pub fn check(config: &Config) -> Result<(), String> {
    if config.servers.is_empty() {
        return Err("no 'server' block".to_string());
    }
    // (host, port, server_name) already used by an earlier server
    let mut seen = HashSet::new();
    for (index, server) in config.servers.iter().enumerate() {
        let label = server_label(index, server);
        check_server(server).map_err(|error| format!("{label}: {error}"))?;

        // A server with no server_name answers any Host: store it as "".
        let names = if server.server_names.is_empty() {
            vec![String::new()]
        } else {
            server.server_names.clone()
        };
        for listen in &server.listens {
            for name in &names {
                let key = (listen.host.clone(), listen.port, name.clone());
                if !seen.insert(key) {
                    return Err(format!(
                        "{label}: another server already uses {}:{} with server_name '{name}'",
                        listen.host, listen.port
                    ));
                }
            }
        }
    }
    Ok(())
}

/// `server 2 (site2.local)`, used at the start of error messages.
fn server_label(index: usize, server: &ServerSettings) -> String {
    match server.server_names.first() {
        Some(name) => format!("server {} ({name})", index + 1),
        None => format!("server {}", index + 1),
    }
}

fn check_server(server: &ServerSettings) -> Result<(), String> {
    if server.listens.is_empty() {
        return Err("no 'listen'".to_string());
    }
    for listen in &server.listens {
        if listen.host.parse::<Ipv4Addr>().is_err() {
            return Err(format!("bad host '{}' (use an IPv4 address)", listen.host));
        }
        if listen.port == 0 {
            return Err("port 0 is not allowed".to_string());
        }
    }
    for code in server.error_pages.keys() {
        if !(400..=599).contains(code) {
            return Err(format!("error_page code {code} is not an error (400-599)"));
        }
    }
    let mut paths = HashSet::new();
    for route in &server.routes {
        if !paths.insert(route.path.as_str()) {
            return Err(format!("location {} appears twice", route.path));
        }
        check_route(route).map_err(|error| format!("location {}: {error}", route.path))?;
    }
    Ok(())
}

fn check_route(route: &RouteSettings) -> Result<(), String> {
    if let Some(redirect) = &route.redirect {
        if !matches!(redirect.code, 301 | 302 | 307 | 308) {
            return Err(format!(
                "redirect code {} must be 301, 302, 307 or 308",
                redirect.code
            ));
        }
        return Ok(());
    }
    match &route.root {
        Some(root) => must_be_folder(root, "root")?,
        None => return Err("needs a 'root' or a 'redirect'".to_string()),
    }
    if let Some(upload_dir) = &route.upload_dir {
        must_be_folder(upload_dir, "upload_dir")?;
    }
    for (extension, interpreter) in &route.cgi {
        if !interpreter.is_file() {
            return Err(format!(
                "cgi {extension}: interpreter {} not found",
                interpreter.display()
            ));
        }
    }
    Ok(())
}

fn must_be_folder(path: &Path, option: &str) -> Result<(), String> {
    if path.is_dir() {
        Ok(())
    } else {
        Err(format!("{option} folder {} not found", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::parser::parse;

    fn error_of(source: &str) -> String {
        match parse(source) {
            Ok(config) => check(&config).err().unwrap_or_default(),
            Err(error) => format!("parse error: {error}"),
        }
    }

    #[test]
    fn server_conf_is_valid() {
        assert_eq!(error_of(include_str!("../../config/server.conf")), "");
    }

    #[test]
    fn empty_file() {
        assert_eq!(error_of("# nothing\n"), "no 'server' block");
    }

    #[test]
    fn no_listen() {
        assert_eq!(
            error_of("server { server_name a; }"),
            "server 1 (a): no 'listen'"
        );
    }

    #[test]
    fn bad_listen() {
        assert!(error_of("server { listen 127.0.0.1:0; }").contains("port 0"));
        assert!(error_of("server { listen nope:80; }").contains("bad host"));
    }

    #[test]
    fn duplicate_server() {
        let source = "server { listen 127.0.0.1:80; server_name a; }
                      server { listen 127.0.0.1:80; server_name a; }";
        assert!(error_of(source).starts_with("server 2 (a): another server already uses"));
        // Same port, different names: allowed (virtual hosts).
        let source = "server { listen 127.0.0.1:80; server_name a; }
                      server { listen 127.0.0.1:80; server_name b; }";
        assert_eq!(error_of(source), "");
    }

    #[test]
    fn bad_routes() {
        let wrap = |route: &str| format!("server {{ listen 127.0.0.1:80; {route} }}");
        assert!(error_of(&wrap("location / { root nope_dir; }"))
            .contains("root folder nope_dir not found"));
        assert!(error_of(&wrap("location / { }")).contains("needs a 'root' or a 'redirect'"));
        assert!(error_of(&wrap("location / { redirect 200 /x; }")).contains("redirect code 200"));
        assert!(
            error_of(&wrap("location / { root www; } location / { root www; }"))
                .contains("appears twice")
        );
        assert!(
            error_of(&wrap("location / { root www; cgi .py /no/python; }"))
                .contains("interpreter /no/python not found")
        );
    }
}

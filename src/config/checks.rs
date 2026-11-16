//! Catches config mistakes before the server starts.
//!
//! The parser already rejects unknown options, bad ports and unclosed `{`.
//! These checks look at the whole config once it is read.

use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::path::Path;

use super::settings::{Config, RouteSettings, ServerSettings};

/// Returns the first mistake found, as a message for the user.
/// Strict version: one bad server fails the whole config (used by the tests).
#[cfg_attr(not(test), allow(dead_code))]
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

/// Like `check`, but a bad server is dropped instead of failing the whole
/// config. Returns the servers that passed, and one message per dropped server.
/// Fails only when no server is left.
pub fn check_each(config: Config) -> Result<(Config, Vec<String>), String> {
    let mut kept = Config::default();
    let mut skipped = Vec::new();
    // (host, port, server_name) already used by a kept server
    let mut seen = HashSet::new();
    for (index, server) in config.servers.into_iter().enumerate() {
        let label = server_label(index, &server);
        if let Err(error) = check_server(&server) {
            skipped.push(format!("{label}: {error}"));
            continue;
        }
        let names = if server.server_names.is_empty() {
            vec![String::new()]
        } else {
            server.server_names.clone()
        };
        let mut keys = Vec::new();
        let mut taken = None;
        for listen in &server.listens {
            for name in &names {
                let key = (listen.host.clone(), listen.port, name.clone());
                if seen.contains(&key) {
                    taken = Some(format!(
                        "{label}: another server already uses {}:{} with server_name '{name}'",
                        listen.host, listen.port
                    ));
                }
                keys.push(key);
            }
        }
        match taken {
            Some(error) => skipped.push(error),
            None => {
                seen.extend(keys);
                kept.servers.push(server);
            }
        }
    }
    if kept.servers.is_empty() {
        return Err(match skipped.last() {
            Some(error) => format!("no working 'server' block (last error: {error})"),
            None => "no 'server' block".to_string(),
        });
    }
    Ok((kept, skipped))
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
    let mut listens = HashSet::new();
    for listen in &server.listens {
        if listen.host.parse::<Ipv4Addr>().is_err() {
            return Err(format!("bad host '{}' (use an IPv4 address)", listen.host));
        }
        if listen.port == 0 {
            return Err("port 0 is not allowed".to_string());
        }
        if !listens.insert((listen.host.as_str(), listen.port)) {
            return Err(format!(
                "listen {}:{} appears twice",
                listen.host, listen.port
            ));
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
    fn same_port_twice_in_one_server() {
        let source = "server { listen 127.0.0.1:8080; listen 127.0.0.1:8080; server_name a; }";
        assert_eq!(
            error_of(source),
            "server 1 (a): listen 127.0.0.1:8080 appears twice"
        );
        let (config, skipped) = check_each(
            parse(
                "server { listen 127.0.0.1:8080; listen 127.0.0.1:8080; server_name a; }
                 server { listen 127.0.0.1:8081; server_name b; }",
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(config.servers.len(), 1);
        assert_eq!(skipped, vec!["server 1 (a): listen 127.0.0.1:8080 appears twice"]);
        // Same port on different hosts is fine.
        let source = "server { listen 127.0.0.1:8080; listen 0.0.0.0:8080; }";
        assert!(!error_of(source).contains("appears twice"));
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

    #[test]
    fn check_each_keeps_the_good_servers() {
        let source = "server { listen 127.0.0.1:80; server_name a; location / { root www; } }
                      server { listen 127.0.0.1:80; server_name b; location / { root nope_dir; } }
                      server { listen 127.0.0.1:80; server_name a; location / { root www; } }
                      server { listen 127.0.0.1:80; server_name c; location / { root www; } }";
        let (config, skipped) = check_each(parse(source).unwrap()).unwrap();
        let names: Vec<_> = config.servers.iter().map(|s| s.server_names[0].clone()).collect();
        assert_eq!(names, vec!["a", "c"]);
        assert_eq!(skipped.len(), 2);
        assert!(skipped[0].starts_with("server 2 (b): location /: root folder nope_dir"));
        assert!(skipped[1].starts_with("server 3 (a): another server already uses"));
    }

    #[test]
    fn check_each_fails_when_nothing_is_left() {
        let source = "server { listen 127.0.0.1:0; }";
        assert!(check_each(parse(source).unwrap())
            .err()
            .unwrap_or_default()
            .contains("port 0"));
        assert_eq!(
            check_each(parse("# nothing\n").unwrap()).err().unwrap_or_default(),
            "no 'server' block"
        );
    }
}

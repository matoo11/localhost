//! Which server? Which route? Is the method allowed?

use crate::config::settings::{Config, Listen, RouteSettings, ServerSettings};

/// The server on this host:port whose `server_name` matches the Host header,
/// or the first server on this host:port.
pub fn find_server<'a>(
    config: &'a Config,
    listen: &Listen,
    host_header: Option<&str>,
) -> Option<&'a ServerSettings> {
    let mut candidates = config
        .servers
        .iter()
        .filter(|server| server.listens.contains(listen));
    let host = host_header
        .map(|host| host.rsplit_once(':').map_or(host, |(name, _)| name))
        .unwrap_or_default();
    candidates
        .clone()
        .find(|server| {
            server
                .server_names
                .iter()
                .any(|name| name.eq_ignore_ascii_case(host))
        })
        .or_else(|| candidates.next())
}

/// The route with the longest prefix that matches the path on a `/` boundary:
/// `/uploads` matches `/uploads` and `/uploads/a.txt`, not `/uploadsX`.
pub fn find_route<'a>(server: &'a ServerSettings, path: &str) -> Option<&'a RouteSettings> {
    server
        .routes
        .iter()
        .filter(|route| prefix_matches(&route.path, path))
        .max_by_key(|route| route.path.len())
}

fn prefix_matches(prefix: &str, path: &str) -> bool {
    match path.strip_prefix(prefix) {
        Some(rest) => prefix.ends_with('/') || rest.is_empty() || rest.starts_with('/'),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::parser::parse;

    fn listen(port: u16) -> Listen {
        Listen {
            host: "127.0.0.1".into(),
            port,
        }
    }

    #[test]
    fn picks_server_by_host() {
        let config = parse(
            "server { listen 127.0.0.1:80; server_name first; }
             server { listen 127.0.0.1:80; server_name second.local; }
             server { listen 127.0.0.1:81; server_name other; }",
        )
        .unwrap();
        let name = |host| {
            find_server(&config, &listen(80), host)
                .and_then(|s| s.server_names.first())
                .cloned()
        };
        assert_eq!(name(Some("second.local:80")), Some("second.local".into()));
        assert_eq!(name(Some("SECOND.local")), Some("second.local".into()));
        assert_eq!(name(Some("unknown")), Some("first".into()));
        assert_eq!(name(None), Some("first".into()));
        assert!(find_server(&config, &listen(82), None).is_none());
    }

    #[test]
    fn picks_longest_prefix() {
        let config = parse(
            "server { listen 127.0.0.1:80;
                location / { } location /up { } location /up/deep { } }",
        )
        .unwrap();
        let server = &config.servers[0];
        let route = |path| find_route(server, path).map(|r| r.path.as_str());
        assert_eq!(route("/"), Some("/"));
        assert_eq!(route("/index.html"), Some("/"));
        assert_eq!(route("/up"), Some("/up"));
        assert_eq!(route("/up/a.txt"), Some("/up"));
        assert_eq!(route("/upload"), Some("/"));
        assert_eq!(route("/up/deep/x"), Some("/up/deep"));

        let config = parse("server { listen 127.0.0.1:80; location /only { } }").unwrap();
        assert!(find_route(&config.servers[0], "/other").is_none());
    }
}

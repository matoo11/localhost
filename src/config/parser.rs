//! Turns the words into settings.
//!
//! The file is a list of `server { }` blocks. Inside a server: options
//! (`name arg arg;`) and `location /path { }` blocks with their own options.
//! Errors look like `line 12: ...`.

use std::path::PathBuf;

use super::settings::{Config, Listen, Redirect, RouteSettings, ServerSettings};
use super::tokenizer::{tokenize, Token, TokenKind};

/// Reads the whole config text into a `Config`.
/// Strict version: the first mistake fails the whole file (used by the tests).
#[cfg_attr(not(test), allow(dead_code))]
pub fn parse(source: &str) -> Result<Config, String> {
    let mut parser = Parser {
        tokens: tokenize(source),
        pos: 0,
    };
    let mut config = Config::default();
    while let Some(token) = parser.next() {
        match token.kind {
            TokenKind::Word(ref w) if w == "server" => {
                config.servers.push(parser.server(token.line)?);
            }
            other => {
                return Err(format!(
                    "line {}: expected 'server', found {}",
                    token.line,
                    other.describe()
                ))
            }
        }
    }
    Ok(config)
}

/// Like `parse`, but a mistake inside one `server { }` block only drops that
/// block: its error goes into the returned list and the other servers are kept.
/// Mistakes that hide where a block ends (an unclosed `{`, text outside any
/// server) still fail the whole file.
pub fn parse_each(source: &str) -> Result<(Config, Vec<String>), String> {
    let mut parser = Parser {
        tokens: tokenize(source),
        pos: 0,
    };
    let mut config = Config::default();
    let mut skipped = Vec::new();
    while let Some(token) = parser.next() {
        match token.kind {
            TokenKind::Word(ref w) if w == "server" => {
                let start = parser.pos;
                match parser.server(token.line) {
                    Ok(server) => config.servers.push(server),
                    Err(error) => {
                        if !parser.skip_block(start) {
                            return Err(error);
                        }
                        skipped.push(format!("server on line {}: {error}", token.line));
                    }
                }
            }
            other => {
                return Err(format!(
                    "line {}: expected 'server', found {}",
                    token.line,
                    other.describe()
                ))
            }
        }
    }
    Ok((config, skipped))
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.pos).cloned();
        self.pos += 1;
        token
    }

    /// Moves past the `{ ... }` block that starts at `start`, counting nested
    /// braces. Returns false if the block is never closed.
    fn skip_block(&mut self, start: usize) -> bool {
        let mut depth = 0usize;
        for (index, token) in self.tokens.iter().enumerate().skip(start) {
            match token.kind {
                TokenKind::Open => depth += 1,
                TokenKind::Close if depth <= 1 => {
                    self.pos = index + 1;
                    return true;
                }
                TokenKind::Close => depth -= 1,
                _ => {}
            }
        }
        false
    }

    /// The line of the last token, for errors at the end of the file.
    fn last_line(&self) -> usize {
        self.tokens.last().map_or(1, |t| t.line)
    }

    fn expect_open(&mut self, block: &str, line: usize) -> Result<(), String> {
        match self.next() {
            Some(Token {
                kind: TokenKind::Open,
                ..
            }) => Ok(()),
            Some(token) => Err(format!(
                "line {}: expected '{{' after '{block}', found {}",
                token.line,
                token.kind.describe()
            )),
            None => Err(format!("line {line}: expected '{{' after '{block}'")),
        }
    }

    /// Reads the words after an option name, up to the `;`.
    fn args(&mut self, name: &str, line: usize) -> Result<Vec<String>, String> {
        let mut args = Vec::new();
        loop {
            match self.next() {
                Some(Token {
                    kind: TokenKind::Word(word),
                    ..
                }) => args.push(word),
                Some(Token {
                    kind: TokenKind::Semicolon,
                    ..
                }) => return Ok(args),
                _ => return Err(format!("line {line}: missing ';' after '{name}'")),
            }
        }
    }

    fn server(&mut self, line: usize) -> Result<ServerSettings, String> {
        self.expect_open("server", line)?;
        let mut server = ServerSettings::default();
        loop {
            let Some(token) = self.next() else {
                return Err(format!(
                    "line {}: 'server' block opened on line {line} is never closed",
                    self.last_line()
                ));
            };
            match token.kind {
                TokenKind::Close => return Ok(server),
                TokenKind::Word(ref w) if w == "location" => {
                    let route = self.location(token.line)?;
                    server.routes.push(route);
                }
                TokenKind::Word(name) => {
                    let args = self.args(&name, token.line)?;
                    server_option(&mut server, &name, &args, token.line)?;
                }
                other => {
                    return Err(format!(
                        "line {}: unexpected {} in server block",
                        token.line,
                        other.describe()
                    ))
                }
            }
        }
    }

    fn location(&mut self, line: usize) -> Result<RouteSettings, String> {
        let path = match self.next() {
            Some(Token {
                kind: TokenKind::Word(path),
                ..
            }) if path.starts_with('/') => path,
            _ => {
                return Err(format!(
                    "line {line}: 'location' needs a path starting with '/'"
                ))
            }
        };
        self.expect_open("location", line)?;
        let mut route = RouteSettings::new(&path);
        loop {
            let Some(token) = self.next() else {
                return Err(format!(
                    "line {}: 'location {path}' block opened on line {line} is never closed",
                    self.last_line()
                ));
            };
            match token.kind {
                TokenKind::Close => return Ok(route),
                TokenKind::Word(name) => {
                    let args = self.args(&name, token.line)?;
                    route_option(&mut route, &name, &args, token.line)?;
                }
                other => {
                    return Err(format!(
                        "line {}: unexpected {} in location block",
                        token.line,
                        other.describe()
                    ))
                }
            }
        }
    }
}

fn server_option(
    server: &mut ServerSettings,
    name: &str,
    args: &[String],
    line: usize,
) -> Result<(), String> {
    match (name, args) {
        ("listen", [address]) => server.listens.push(parse_listen(address, line)?),
        ("server_name", names) if !names.is_empty() => {
            server.server_names.extend(names.iter().cloned())
        }
        ("client_max_body_size", [size]) => {
            server.client_max_body_size = size.parse().map_err(|_| {
                format!("line {line}: client_max_body_size must be a number of bytes, got '{size}'")
            })?
        }
        ("error_page", [code, path]) => {
            let code = parse_code(code, line)?;
            server.error_pages.insert(code, PathBuf::from(path));
        }
        ("listen" | "server_name" | "client_max_body_size" | "error_page", _) => {
            return Err(wrong_args(name, line))
        }
        _ => {
            return Err(format!(
                "line {line}: unknown option '{name}' in server block"
            ))
        }
    }
    Ok(())
}

fn route_option(
    route: &mut RouteSettings,
    name: &str,
    args: &[String],
    line: usize,
) -> Result<(), String> {
    match (name, args) {
        ("methods", methods) if !methods.is_empty() => {
            route.methods.clear();
            for method in methods {
                if !matches!(method.as_str(), "GET" | "POST" | "DELETE") {
                    return Err(format!("line {line}: unknown method '{method}'"));
                }
                route.methods.push(method.clone());
            }
        }
        ("root", [path]) => route.root = Some(PathBuf::from(path)),
        ("index", [file]) => route.index = Some(file.clone()),
        ("autoindex", [value]) => {
            route.autoindex = match value.as_str() {
                "on" => true,
                "off" => false,
                _ => return Err(format!("line {line}: autoindex must be 'on' or 'off'")),
            }
        }
        ("redirect", [code, target]) => {
            route.redirect = Some(Redirect {
                code: parse_code(code, line)?,
                target: target.clone(),
            })
        }
        ("upload_dir", [path]) => route.upload_dir = Some(PathBuf::from(path)),
        ("cgi", [extension, interpreter]) if extension.starts_with('.') => {
            route
                .cgi
                .insert(extension.clone(), PathBuf::from(interpreter));
        }
        ("methods" | "root" | "index" | "autoindex" | "redirect" | "upload_dir" | "cgi", _) => {
            return Err(wrong_args(name, line))
        }
        _ => {
            return Err(format!(
                "line {line}: unknown option '{name}' in location block"
            ))
        }
    }
    Ok(())
}

/// `127.0.0.1:8080`, or just `8080` for all addresses.
fn parse_listen(address: &str, line: usize) -> Result<Listen, String> {
    let (host, port) = address.rsplit_once(':').unwrap_or(("0.0.0.0", address));
    let port = port
        .parse()
        .map_err(|_| format!("line {line}: bad port in '{address}'"))?;
    Ok(Listen {
        host: host.to_string(),
        port,
    })
}

fn parse_code(code: &str, line: usize) -> Result<u16, String> {
    code.parse()
        .map_err(|_| format!("line {line}: bad status code '{code}'"))
}

fn wrong_args(name: &str, line: usize) -> String {
    let usage = match name {
        "listen" => "listen host:port;",
        "server_name" => "server_name name ...;",
        "client_max_body_size" => "client_max_body_size bytes;",
        "error_page" => "error_page code path;",
        "methods" => "methods GET POST DELETE;",
        "root" => "root folder;",
        "index" => "index file;",
        "autoindex" => "autoindex on|off;",
        "redirect" => "redirect code target;",
        "upload_dir" => "upload_dir folder;",
        _ => "cgi .ext interpreter;",
    };
    format!("line {line}: wrong arguments for '{name}', expected: {usage}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_server_conf() {
        let config = parse(include_str!("../../config/server.conf")).unwrap();
        assert_eq!(config.servers.len(), 2);

        let main = &config.servers[0];
        assert_eq!(main.listens.len(), 2);
        assert_eq!(main.listens[1].port, 8081);
        assert_eq!(main.server_names, vec!["localhost"]);
        assert_eq!(main.client_max_body_size, 10485760);
        assert_eq!(main.error_pages.len(), 6);
        assert_eq!(main.routes.len(), 4);

        let uploads = &main.routes[1];
        assert_eq!(uploads.path, "/uploads");
        assert!(uploads.allows("DELETE") && uploads.autoindex);

        let old = &main.routes[2];
        assert_eq!(old.redirect.as_ref().map(|r| r.code), Some(301));

        let cgi = &main.routes[3];
        assert_eq!(cgi.cgi.get(".py"), Some(&PathBuf::from("/usr/bin/python3")));
    }

    fn error_of(source: &str) -> String {
        parse(source).err().unwrap_or_default()
    }

    #[test]
    fn missing_semicolon() {
        assert_eq!(
            error_of("server {\n listen 80\n}"),
            "line 2: missing ';' after 'listen'"
        );
    }

    #[test]
    fn unclosed_block() {
        assert!(error_of("server {\n listen 80;\n").contains("never closed"));
        assert!(error_of("server {\n location / {\n root www;\n}").contains("never closed"));
    }

    #[test]
    fn unknown_option() {
        assert_eq!(
            error_of("server {\n\n  colour red;\n}"),
            "line 3: unknown option 'colour' in server block"
        );
    }

    #[test]
    fn bad_port() {
        assert!(error_of("server { listen 1.2.3.4:99999; }").contains("bad port"));
        assert!(error_of("server { listen 1.2.3.4:abc; }").contains("bad port"));
    }

    #[test]
    fn bad_values() {
        assert!(error_of("server { location / { methods PUT; } }").contains("unknown method"));
        assert!(error_of("server { location / { autoindex yes; } }").contains("'on' or 'off'"));
        assert!(error_of("server { location / { root; } }").contains("wrong arguments"));
        assert!(error_of("location / { }").contains("expected 'server'"));
    }

    #[test]
    fn parse_each_skips_only_the_broken_server() {
        let source = "server { listen 127.0.0.1:80; server_name a; }
                      server { listen 127.0.0.1:80; colour red; location / { root www; } }
                      server { listen 127.0.0.1:80\n }
                      server { listen 127.0.0.1:80; server_name b; }";
        let (config, skipped) = parse_each(source).unwrap();
        let names: Vec<_> = config.servers.iter().map(|s| s.server_names.clone()).collect();
        assert_eq!(names, vec![vec!["a".to_string()], vec!["b".to_string()]]);
        assert_eq!(skipped.len(), 2);
        assert!(skipped[0].contains("unknown option 'colour'"));
        assert!(skipped[1].contains("missing ';'"));
    }

    #[test]
    fn parse_each_still_fails_on_unclosed_block() {
        let source = "server { listen 127.0.0.1:80; }
                      server { listen 127.0.0.1:80; colour red;";
        assert!(parse_each(source).is_err());
        assert!(parse_each("location / { }").is_err());
    }
}

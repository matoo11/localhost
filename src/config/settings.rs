//! ServerSettings and RouteSettings: plain structs filled by the parser.

use std::collections::HashMap;
use std::path::PathBuf;

/// Used when a server block has no `client_max_body_size` (1 MiB).
pub const DEFAULT_MAX_BODY_SIZE: usize = 1024 * 1024;

/// The whole config file: one entry per `server { }` block, in file order.
/// The first server on a host:port is the default for that port.
#[derive(Debug, Clone, Default)]
pub struct Config {
    pub servers: Vec<ServerSettings>,
}

/// One `listen host:port;` line.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Listen {
    pub host: String,
    pub port: u16,
}

/// One `server { }` block.
#[derive(Debug, Clone)]
pub struct ServerSettings {
    /// `listen 127.0.0.1:8080;` (can appear more than once)
    pub listens: Vec<Listen>,
    /// `server_name localhost;` (empty: matches any Host)
    pub server_names: Vec<String>,
    /// `client_max_body_size 10485760;` in bytes
    pub client_max_body_size: usize,
    /// `error_page 404 www/errors/404.html;`
    pub error_pages: HashMap<u16, PathBuf>,
    /// `location /path { }` blocks, in file order
    pub routes: Vec<RouteSettings>,
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            listens: Vec::new(),
            server_names: Vec::new(),
            client_max_body_size: DEFAULT_MAX_BODY_SIZE,
            error_pages: HashMap::new(),
            routes: Vec::new(),
        }
    }
}

/// `redirect 301 /new;`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    pub code: u16,
    pub target: String,
}

/// One `location /path { }` block.
#[derive(Debug, Clone)]
pub struct RouteSettings {
    /// The URL prefix, e.g. `/uploads`
    pub path: String,
    /// `methods GET POST DELETE;` (default: GET only)
    pub methods: Vec<String>,
    /// `root www;` the folder the URL maps into
    pub root: Option<PathBuf>,
    /// `index index.html;` served for a folder
    pub index: Option<String>,
    /// `autoindex on;` list a folder that has no index file
    pub autoindex: bool,
    /// `redirect 301 /;`
    pub redirect: Option<Redirect>,
    /// `upload_dir www/uploads;` where POST saves files
    pub upload_dir: Option<PathBuf>,
    /// `cgi .py /usr/bin/python3;` file extension -> interpreter
    pub cgi: HashMap<String, PathBuf>,
}

impl RouteSettings {
    pub fn new(path: &str) -> Self {
        Self {
            path: path.to_string(),
            methods: vec!["GET".to_string()],
            root: None,
            index: None,
            autoindex: false,
            redirect: None,
            upload_dir: None,
            cgi: HashMap::new(),
        }
    }

    pub fn allows(&self, method: &str) -> bool {
        self.methods.iter().any(|m| m == method)
    }
}

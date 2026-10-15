//! Running CGI scripts.

pub mod env;
pub mod output;
pub mod process;

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use crate::config::settings::RouteSettings;

/// Everything the event loop needs to start a script.
pub struct CgiJob {
    pub interpreter: PathBuf,
    pub script: PathBuf,
    pub env: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub error_pages: HashMap<u16, PathBuf>,
}

pub struct Script {
    pub interpreter: PathBuf,
    pub path: PathBuf,
    /// URL of the script itself, e.g. `/cgi-bin/hello.py`.
    pub url: String,
    /// What comes after the script in the URL, e.g. `/a/b`.
    pub path_info: String,
}

/// `/cgi-bin/hello.py/a/b` -> script `<root>/hello.py`, PATH_INFO `/a/b`.
/// `None` if no part of the path is an existing file with a CGI extension.
pub fn find_script(route: &RouteSettings, url_path: &str) -> Option<Script> {
    let root = route.root.as_ref()?;
    let rest = url_path.strip_prefix(&route.path).unwrap_or(url_path);
    let mut path = root.clone();
    let mut url = route.path.trim_end_matches('/').to_string();
    let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
    for (i, part) in parts.iter().enumerate() {
        if Path::new(part)
            .components()
            .any(|c| c == Component::ParentDir)
        {
            return None;
        }
        path.push(part);
        url.push('/');
        url.push_str(part);
        let extension = Path::new(part)
            .extension()
            .map(|ext| format!(".{}", ext.to_string_lossy()));
        let interpreter = extension.and_then(|ext| route.cgi.get(&ext));
        if let Some(interpreter) = interpreter {
            if !path.is_file() {
                return None;
            }
            let path_info: String = parts
                .get(i + 1..)
                .unwrap_or_default()
                .iter()
                .map(|p| format!("/{p}"))
                .collect();
            return Some(Script {
                interpreter: interpreter.clone(),
                path,
                url,
                path_info,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_script_and_path_info() {
        let mut route = RouteSettings::new("/cgi-bin");
        route.root = Some(PathBuf::from("src"));
        route.cgi.insert(".rs".into(), PathBuf::from("/bin/cat"));

        let script = find_script(&route, "/cgi-bin/main.rs/user/12").unwrap();
        assert_eq!(script.path, PathBuf::from("src/main.rs"));
        assert_eq!(script.url, "/cgi-bin/main.rs");
        assert_eq!(script.path_info, "/user/12");

        let script = find_script(&route, "/cgi-bin/cgi/mod.rs").unwrap();
        assert_eq!(script.path_info, "");

        assert!(find_script(&route, "/cgi-bin/missing.rs").is_none());
        assert!(find_script(&route, "/cgi-bin/../Cargo.toml").is_none());
        assert!(find_script(&route, "/cgi-bin/cgi/").is_none());
    }
}

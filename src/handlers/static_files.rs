//! GET a file.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use super::{error, listing};
use crate::config::settings::RouteSettings;
use crate::http::mime;
use crate::http::response::Response;
use crate::http::status::Status;

/// `/uploads/a.txt` with `location /uploads { root www/uploads; }` -> `www/uploads/a.txt`.
/// `None` if the path tries to leave the root with `..`.
pub fn file_path(route: &RouteSettings, url_path: &str) -> Option<PathBuf> {
    let root = route.root.as_ref()?;
    let rest = url_path.strip_prefix(&route.path).unwrap_or(url_path);
    let mut path = root.clone();
    for component in Path::new(rest).components() {
        match component {
            Component::Normal(part) => path.push(part),
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir | Component::Prefix(_) => return None,
        }
    }
    Some(path)
}

pub fn serve(route: &RouteSettings, url_path: &str) -> Response {
    let Some(path) = file_path(route, url_path) else {
        return error(Status::Forbidden);
    };
    let metadata = match fs::metadata(&path) {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == ErrorKind::PermissionDenied => return error(Status::Forbidden),
        Err(_) => return error(Status::NotFound),
    };
    if !inside_root(route, &path) {
        return error(Status::Forbidden);
    }
    if metadata.is_dir() {
        return serve_dir(route, url_path, &path);
    }
    if !metadata.is_file() {
        return error(Status::Forbidden);
    }
    serve_file(&path)
}

fn serve_dir(route: &RouteSettings, url_path: &str, dir: &Path) -> Response {
    // Like nginx: `/folder` -> `/folder/`, so relative links inside it work.
    if !url_path.ends_with('/') {
        let target = format!("{url_path}/");
        return Response::new(Status::MovedPermanently).header("Location", &target);
    }
    if let Some(index) = &route.index {
        let index_path = dir.join(index);
        if index_path.is_file() {
            return serve_file(&index_path);
        }
    }
    if route.autoindex {
        return listing::listing(dir, url_path);
    }
    error(Status::Forbidden)
}

fn serve_file(path: &Path) -> Response {
    match fs::read(path) {
        Ok(body) => Response::with_body(Status::Ok, mime::from_path(path), body),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => error(Status::Forbidden),
        Err(e) if e.kind() == ErrorKind::NotFound => error(Status::NotFound),
        Err(_) => error(Status::InternalServerError),
    }
}

/// Blocks symlinks that point outside the root.
pub fn inside_root(route: &RouteSettings, path: &Path) -> bool {
    let Some(root) = &route.root else {
        return false;
    };
    match (fs::canonicalize(root), fs::canonicalize(path)) {
        (Ok(root), Ok(path)) => path.starts_with(root),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(name: &str) -> (RouteSettings, PathBuf) {
        let dir = std::env::temp_dir().join(format!("localhost_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("with_index")).unwrap();
        fs::create_dir_all(dir.join("no_index")).unwrap();
        fs::write(dir.join("a.txt"), "hello").unwrap();
        fs::write(dir.join("with_index/index.html"), "<h1>index</h1>").unwrap();
        fs::write(dir.join("no_index/b.txt"), "b").unwrap();
        let mut route = RouteSettings::new("/files");
        route.root = Some(dir.clone());
        route.index = Some("index.html".into());
        (route, dir)
    }

    fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
        response.headers.get(name)
    }

    #[test]
    fn maps_url_to_path() {
        let (route, dir) = setup("map");
        assert_eq!(file_path(&route, "/files/a.txt"), Some(dir.join("a.txt")));
        assert_eq!(file_path(&route, "/files/x/./y"), Some(dir.join("x/y")));
        assert_eq!(file_path(&route, "/files/../secret"), None);
        assert_eq!(file_path(&route, "/files/x/../../etc/passwd"), None);
    }

    #[test]
    fn serves_files_and_folders() {
        let (mut route, _dir) = setup("serve");

        let file = serve(&route, "/files/a.txt");
        assert_eq!(file.status, Status::Ok);
        assert_eq!(file.body, b"hello");
        assert_eq!(
            header(&file, "Content-Type"),
            Some("text/plain; charset=utf-8")
        );

        assert_eq!(serve(&route, "/files/missing.txt").status, Status::NotFound);
        assert_eq!(
            serve(&route, "/files/../Cargo.toml").status,
            Status::Forbidden
        );

        let redirect = serve(&route, "/files/with_index");
        assert_eq!(redirect.status, Status::MovedPermanently);
        assert_eq!(header(&redirect, "Location"), Some("/files/with_index/"));

        assert_eq!(serve(&route, "/files/with_index/").body, b"<h1>index</h1>");
        assert_eq!(serve(&route, "/files/no_index/").status, Status::Forbidden);

        route.autoindex = true;
        let listing = serve(&route, "/files/no_index/");
        assert_eq!(listing.status, Status::Ok);
        assert!(String::from_utf8_lossy(&listing.body).contains("b.txt"));
    }
}

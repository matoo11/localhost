//! DELETE a file.

use std::fs;
use std::io::ErrorKind;

use super::error;
use super::static_files::{file_path, inside_root};
use crate::config::settings::RouteSettings;
use crate::http::response::Response;
use crate::http::status::Status;

pub fn delete(route: &RouteSettings, url_path: &str) -> Response {
    let Some(path) = file_path(route, url_path) else {
        return error(Status::Forbidden);
    };
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == ErrorKind::PermissionDenied => return error(Status::Forbidden),
        Err(_) => return error(Status::NotFound),
    };
    if !metadata.is_file() || !inside_root(route, &path) {
        return error(Status::Forbidden);
    }
    match fs::remove_file(&path) {
        Ok(()) => Response::new(Status::NoContent),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => error(Status::Forbidden),
        Err(e) if e.kind() == ErrorKind::NotFound => error(Status::NotFound),
        Err(_) => error(Status::InternalServerError),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deletes_files_only() {
        let dir = std::env::temp_dir().join(format!("localhost_delete_{}", std::process::id()));
        fs::create_dir_all(dir.join("folder")).unwrap();
        fs::write(dir.join("a.txt"), "x").unwrap();
        let mut route = RouteSettings::new("/up");
        route.root = Some(dir.clone());

        assert_eq!(delete(&route, "/up/a.txt").status, Status::NoContent);
        assert!(!dir.join("a.txt").exists());
        assert_eq!(delete(&route, "/up/a.txt").status, Status::NotFound);
        assert_eq!(delete(&route, "/up/folder").status, Status::Forbidden);
        assert_eq!(delete(&route, "/up/../x").status, Status::Forbidden);
    }
}

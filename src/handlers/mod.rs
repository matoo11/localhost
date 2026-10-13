//! What we do with a request once we know its route.

pub mod delete;
pub mod error_page;
pub mod listing;
pub mod redirect;
pub mod static_files;
pub mod upload;

use crate::config::settings::{Config, Listen, DEFAULT_MAX_BODY_SIZE};
use crate::http::request::Request;
use crate::http::response::Response;
use crate::http::status::Status;
use crate::router::{find_route, find_server};

pub fn body_limit(config: &Config, listen: &Listen, request: &Request) -> usize {
    find_server(config, listen, request.headers.get("Host"))
        .map_or(DEFAULT_MAX_BODY_SIZE, |server| server.client_max_body_size)
}

pub fn handle(config: &Config, listen: &Listen, request: &Request) -> Response {
    let Some(server) = find_server(config, listen, request.headers.get("Host")) else {
        return error(Status::InternalServerError);
    };
    let Some(route) = find_route(server, &request.path) else {
        return error(Status::NotFound);
    };
    if !route.allows(request.method.as_str()) {
        return error(Status::MethodNotAllowed).header("Allow", &route.methods.join(", "));
    }
    if let Some(target) = &route.redirect {
        return redirect::redirect(target);
    }
    // Placeholder until static files (task 14).
    Response::text(
        Status::Ok,
        &format!("Hello: {} {}\n", request.method.as_str(), request.path),
    )
}

/// Plain error answer until error pages (task 15).
pub fn error(status: Status) -> Response {
    Response::text(status, &format!("{} {}\n", status.code(), status.reason()))
}

//! What we do with a request once we know its route.

pub mod delete;
pub mod error_page;
pub mod listing;
pub mod redirect;
pub mod static_files;
pub mod upload;

use std::panic::{catch_unwind, AssertUnwindSafe};

use crate::config::settings::{Config, Listen, ServerSettings, DEFAULT_MAX_BODY_SIZE};
use crate::http::method::Method;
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
    // Last safety net: a bug in a handler gives 500 instead of killing the server.
    let response = catch_unwind(AssertUnwindSafe(|| route_request(server, request)))
        .unwrap_or_else(|_| error(Status::InternalServerError));
    error_page::with_custom_page(server, response)
}

/// For errors found before we have a full request (400, 413, 408):
/// use the default server of this host:port.
pub fn error_for(config: &Config, listen: &Listen, status: Status) -> Response {
    let response = error(status);
    match find_server(config, listen, None) {
        Some(server) => error_page::with_custom_page(server, response),
        None => response,
    }
}

pub fn error(status: Status) -> Response {
    error_page::default_page(status)
}

fn route_request(server: &ServerSettings, request: &Request) -> Response {
    let Some(route) = find_route(server, &request.path) else {
        return error(Status::NotFound);
    };
    if !route.allows(request.method.as_str()) {
        return error(Status::MethodNotAllowed).header("Allow", &route.methods.join(", "));
    }
    if let Some(target) = &route.redirect {
        return redirect::redirect(target);
    }
    match request.method {
        Method::Get => static_files::serve(route, &request.path),
        // Placeholder until uploads and DELETE (task 16).
        _ => Response::text(
            Status::Ok,
            &format!("Hello: {} {}\n", request.method.as_str(), request.path),
        ),
    }
}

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
use crate::session::{self, SessionStore};

/// Built-in page that shows the session at work.
pub const SESSION_DEMO: &str = "/session";

pub fn body_limit(config: &Config, listen: &Listen, request: &Request) -> usize {
    find_server(config, listen, request.headers.get("Host"))
        .map_or(DEFAULT_MAX_BODY_SIZE, |server| server.client_max_body_size)
}

pub fn handle(
    config: &Config,
    listen: &Listen,
    sessions: &mut SessionStore,
    request: &Request,
) -> Response {
    let Some(server) = find_server(config, listen, request.headers.get("Host")) else {
        return error(Status::InternalServerError);
    };
    if request.path == SESSION_DEMO && request.method == Method::Get {
        return session_demo(sessions, request);
    }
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
        Method::Post => upload::upload(route, request),
        Method::Delete => delete::delete(route, &request.path),
        Method::Other(_) => error(Status::MethodNotAllowed),
    }
}

fn session_demo(sessions: &mut SessionStore, request: &Request) -> Response {
    let (id, is_new) = sessions.touch(request.headers.get("Cookie"));
    let visits = sessions.get(&id).map_or(1, |s| s.visits);
    let html = format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Session</title></head>\n\
         <body><h1>You visited this page {visits} time(s)</h1>\n\
         <p>Your session id: <code>{id}</code></p>\n\
         <p>Reload the page to count up. Delete the cookie to start again.</p>\n\
         <p><a href=\"/\">Back to home</a></p></body></html>\n"
    );
    let response = Response::html(Status::Ok, &html);
    if is_new {
        response.header("Set-Cookie", &session::set_cookie(&id))
    } else {
        response
    }
}

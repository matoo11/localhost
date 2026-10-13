//! 301 / 302 from the config.

use crate::config::settings::Redirect;
use crate::http::response::Response;
use crate::http::status::Status;

pub fn redirect(redirect: &Redirect) -> Response {
    let status = Status::from_code(redirect.code).unwrap_or(Status::Found);
    let html = format!(
        "<html><body><h1>{} {}</h1><a href=\"{}\">{}</a></body></html>\n",
        status.code(),
        status.reason(),
        redirect.target,
        redirect.target
    );
    Response::html(status, &html).header("Location", &redirect.target)
}

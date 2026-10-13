//! Reads the config path, starts the server.

mod cgi;
mod client;
mod config;
mod handlers;
mod http;
mod net;
mod router;
mod session;

use std::process::exit;

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "config/server.conf".to_string());
    let source = match std::fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("localhost: cannot read {path}: {error}");
            exit(1);
        }
    };
    let config = match config::parser::parse(&source) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("localhost: {path}: {error}");
            exit(1);
        }
    };
    if let Err(error) = config::checks::check(&config) {
        eprintln!("localhost: {path}: {error}");
        exit(1);
    }
    net::listener::ignore_sigpipe();
    let listeners = match net::listener::open_listeners(&config) {
        Ok(listeners) => listeners,
        Err(error) => {
            eprintln!("localhost: cannot listen on {error}");
            exit(1);
        }
    };
    for listener in &listeners {
        println!(
            "listening on http://{}:{}",
            listener.listen.host, listener.listen.port
        );
    }
    let result =
        net::event_loop::Server::new(config, listeners).and_then(|mut server| server.run());
    if let Err(error) = result {
        eprintln!("localhost: {error}");
        exit(1);
    }
}

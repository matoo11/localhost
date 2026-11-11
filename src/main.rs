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
    // A broken server block is skipped with a warning; the other servers
    // still start. We only stop when nothing usable is left.
    let (config, skipped) = match config::parser::parse_each(&source) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("localhost: {path}: {error}");
            exit(1);
        }
    };
    for error in &skipped {
        eprintln!("localhost: {path}: skipping {error}");
    }
    let (config, skipped) = match config::checks::check_each(config) {
        Ok(checked) => checked,
        Err(error) => {
            eprintln!("localhost: {path}: {error}");
            exit(1);
        }
    };
    for error in &skipped {
        eprintln!("localhost: {path}: skipping {error}");
    }
    net::listener::ignore_sigpipe();
    let (listeners, failed) = net::listener::open_each(&config);
    for error in &failed {
        eprintln!("localhost: cannot listen on {error} (skipped)");
    }
    if listeners.is_empty() {
        eprintln!("localhost: no address could be opened");
        exit(1);
    }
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

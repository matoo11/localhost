//! Reads the config path, starts the server.

mod cgi;
mod client;
mod config;
mod handlers;
mod http;
mod net;
mod router;
mod session;

use std::os::fd::AsRawFd;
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
    let epoll = match net::epoll::Epoll::new() {
        Ok(epoll) => epoll,
        Err(error) => {
            eprintln!("localhost: epoll: {error}");
            exit(1);
        }
    };
    for listener in &listeners {
        if let Err(error) = epoll.add(listener.socket.as_raw_fd(), net::epoll::READ) {
            eprintln!("localhost: epoll: {error}");
            exit(1);
        }
        println!(
            "listening on http://{}:{}",
            listener.listen.host, listener.listen.port
        );
    }
}

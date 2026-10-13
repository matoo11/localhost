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
    for server in &config.servers {
        let listens: Vec<String> = server
            .listens
            .iter()
            .map(|l| format!("{}:{}", l.host, l.port))
            .collect();
        println!(
            "server {:?} on {} with {} route(s)",
            server.server_names,
            listens.join(", "),
            server.routes.len()
        );
    }
}

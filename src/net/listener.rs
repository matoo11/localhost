//! Opens a non-blocking socket on host:port.

use std::io;
use std::net::TcpListener;

use crate::config::settings::{Config, Listen};

/// One open socket. Several servers can share it (virtual hosts):
/// the router picks the server later, from the `Host` header.
pub struct Listener {
    pub socket: TcpListener,
    pub listen: Listen,
}

/// Every unique host:port in the config, in file order.
fn unique_listens(config: &Config) -> Vec<&Listen> {
    let mut unique: Vec<&Listen> = Vec::new();
    for server in &config.servers {
        for listen in &server.listens {
            if !unique.contains(&listen) {
                unique.push(listen);
            }
        }
    }
    unique
}

/// Binds one host:port and makes it non-blocking.
fn open_one(listen: &Listen) -> io::Result<Listener> {
    let address = format!("{}:{}", listen.host, listen.port);
    let socket = TcpListener::bind(&address)
        .map_err(|error| io::Error::new(error.kind(), format!("{address}: {error}")))?;
    socket.set_nonblocking(true)?;
    Ok(Listener {
        socket,
        listen: listen.clone(),
    })
}

/// Opens one listener for each unique host:port in the config.
/// Strict version: the first failure stops everything (used by the tests).
#[cfg_attr(not(test), allow(dead_code))]
pub fn open_listeners(config: &Config) -> io::Result<Vec<Listener>> {
    unique_listens(config).into_iter().map(open_one).collect()
}

/// Opens one listener for each unique host:port in the config. An address
/// that cannot be opened (port in use, `0.0.0.0:P` next to `127.0.0.1:P`, ...)
/// is skipped with a message, so the other addresses keep working.
pub fn open_each(config: &Config) -> (Vec<Listener>, Vec<String>) {
    let mut listeners = Vec::new();
    let mut failed = Vec::new();
    for listen in unique_listens(config) {
        match open_one(listen) {
            Ok(listener) => listeners.push(listener),
            Err(error) => failed.push(error.to_string()),
        }
    }
    (listeners, failed)
}

/// Writing to a socket the browser already closed sends SIGPIPE, which
/// would kill the server. Ignore it: the write returns an error instead.
pub fn ignore_sigpipe() {
    // SAFETY: setting a signal to SIG_IGN has no other effect.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::parser::parse;

    #[test]
    fn one_socket_per_unique_address() {
        // Port 0: the system picks a free port, so every listen is unique.
        let config = parse(
            "server { listen 127.0.0.1:0; listen 127.0.0.1:0; }
             server { listen 127.0.0.1:0; }",
        )
        .unwrap();
        // The three `listen 127.0.0.1:0` lines are the same address.
        assert_eq!(open_listeners(&config).unwrap().len(), 1);
    }

    #[test]
    fn port_in_use_is_an_error() {
        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = taken.local_addr().unwrap().port();
        let config = parse(&format!("server {{ listen 127.0.0.1:{port}; }}")).unwrap();
        let error = open_listeners(&config).err().unwrap();
        assert!(error.to_string().contains(&format!("127.0.0.1:{port}")));
    }

    #[test]
    fn open_each_skips_only_the_failed_address() {
        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = taken.local_addr().unwrap().port();
        let config = parse(&format!(
            "server {{ listen 127.0.0.1:{port}; listen 127.0.0.1:0; }}"
        ))
        .unwrap();
        let (listeners, failed) = open_each(&config);
        assert_eq!(listeners.len(), 1);
        assert_eq!(listeners[0].listen.port, 0);
        assert_eq!(failed.len(), 1);
        assert!(failed[0].contains(&format!("127.0.0.1:{port}")));
    }

    #[test]
    fn open_each_survives_wildcard_next_to_one_address() {
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let config = parse(&format!(
            "server {{ listen 0.0.0.0:{port}; }}
             server {{ listen 127.0.0.1:{port}; }}"
        ))
        .unwrap();
        // On Linux the second bind fails (EADDRINUSE). Either way the
        // wildcard socket stays open and nothing aborts.
        let (listeners, failed) = open_each(&config);
        assert_eq!(listeners[0].listen.host, "0.0.0.0");
        assert_eq!(listeners.len() + failed.len(), 2);
    }
}

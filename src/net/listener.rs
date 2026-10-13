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

/// Opens one listener for each unique host:port in the config.
pub fn open_listeners(config: &Config) -> io::Result<Vec<Listener>> {
    let mut unique: Vec<&Listen> = Vec::new();
    for server in &config.servers {
        for listen in &server.listens {
            if !unique.contains(&listen) {
                unique.push(listen);
            }
        }
    }
    let mut listeners = Vec::new();
    for listen in unique {
        let address = format!("{}:{}", listen.host, listen.port);
        let socket = TcpListener::bind(&address)
            .map_err(|error| io::Error::new(error.kind(), format!("{address}: {error}")))?;
        socket.set_nonblocking(true)?;
        listeners.push(Listener {
            socket,
            listen: listen.clone(),
        });
    }
    Ok(listeners)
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
}

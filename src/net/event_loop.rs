//! THE loop: one epoll_wait, then at most one accept, read or write per event.

use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::time::{Duration, Instant};

use crate::client::{Client, Progress};
use crate::config::settings::Config;
use crate::handlers;
use crate::net::epoll::{Epoll, Event, READ, WRITE};
use crate::net::listener::Listener;
use crate::session::SessionStore;

const CLIENT_TIMEOUT: Duration = Duration::from_secs(30);
const TICK_MS: i32 = 1000;

pub struct Server {
    config: Config,
    epoll: Epoll,
    listeners: HashMap<RawFd, Listener>,
    clients: HashMap<RawFd, Client>,
    sessions: SessionStore,
}

impl Server {
    pub fn new(config: Config, listeners: Vec<Listener>) -> io::Result<Self> {
        let epoll = Epoll::new()?;
        let mut by_fd = HashMap::new();
        for listener in listeners {
            let fd = listener.socket.as_raw_fd();
            epoll.add(fd, READ)?;
            by_fd.insert(fd, listener);
        }
        Ok(Self {
            config,
            epoll,
            listeners: by_fd,
            clients: HashMap::new(),
            sessions: SessionStore::default(),
        })
    }

    pub fn run(&mut self) -> io::Result<()> {
        loop {
            self.turn()?;
        }
    }

    fn turn(&mut self) -> io::Result<()> {
        for event in self.epoll.wait(TICK_MS)? {
            if self.listeners.contains_key(&event.fd) {
                self.accept(event.fd);
            } else {
                self.handle_client(event);
            }
        }
        self.close_expired();
        Ok(())
    }

    fn accept(&mut self, listener_fd: RawFd) {
        let Some(listener) = self.listeners.get(&listener_fd) else {
            return;
        };
        let listen = listener.listen.clone();
        let Ok((stream, _address)) = listener.socket.accept() else {
            return;
        };
        if stream.set_nonblocking(true).is_err() {
            return;
        }
        let fd = stream.as_raw_fd();
        if self.epoll.add(fd, READ).is_ok() {
            self.clients
                .insert(fd, Client::new(stream, listen, CLIENT_TIMEOUT));
        }
    }

    fn handle_client(&mut self, event: Event) {
        let fd = event.fd;
        let Some(client) = self.clients.get_mut(&fd) else {
            return;
        };
        let progress = if event.writable {
            client.write_once(CLIENT_TIMEOUT)
        } else if event.readable {
            client.read_once(CLIENT_TIMEOUT)
        } else {
            Progress::Closed
        };
        match progress {
            Progress::Closed => self.close(fd),
            Progress::Continue if event.readable => self.respond_if_ready(fd),
            Progress::Continue => {}
            Progress::Done if client.keep_alive => {
                client.write_buf.clear();
                client.written = 0;
                if self.epoll.modify(fd, READ).is_err() {
                    self.close(fd);
                    return;
                }
                // A pipelined request may already be waiting in read_buf.
                self.respond_if_ready(fd);
            }
            Progress::Done => self.close(fd),
        }
    }

    /// If read_buf holds a complete request, prepare the response and switch to WRITE.
    fn respond_if_ready(&mut self, fd: RawFd) {
        let Some(client) = self.clients.get_mut(&fd) else {
            return;
        };
        let config = &self.config;
        let listen = &client.listen;
        let parsed = client.parser.feed(&mut client.read_buf, |request| {
            handlers::body_limit(config, listen, request)
        });
        let (response, keep_alive) = match parsed {
            Ok(None) => return,
            Ok(Some(request)) => (
                handlers::handle(config, listen, &mut self.sessions, &request),
                request.keep_alive(),
            ),
            // The rest of a bad request is unknown, so we cannot keep the connection.
            Err(status) => (handlers::error_for(config, listen, status), false),
        };
        client.keep_alive = keep_alive;
        client.write_buf = response.to_bytes(keep_alive);
        client.written = 0;
        if self.epoll.modify(fd, WRITE).is_err() {
            self.close(fd);
        }
    }

    fn close_expired(&mut self) {
        let now = Instant::now();
        let expired: Vec<RawFd> = self
            .clients
            .iter()
            .filter(|(_, client)| client.deadline <= now)
            .map(|(fd, _)| *fd)
            .collect();
        for fd in expired {
            self.close(fd);
        }
    }

    fn close(&mut self, fd: RawFd) {
        let _ = self.epoll.delete(fd);
        self.clients.remove(&fd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::parser::parse;
    use crate::net::listener::open_listeners;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    fn start() -> std::net::SocketAddr {
        let config = parse("server { listen 127.0.0.1:0; location / { root www; index index.html; } }").unwrap();
        let listeners = open_listeners(&config).unwrap();
        let address = listeners[0].socket.local_addr().unwrap();
        std::thread::spawn(move || Server::new(config, listeners).unwrap().run());
        address
    }

    fn read_all(browser: &mut TcpStream) -> String {
        let mut answer = String::new();
        browser.read_to_string(&mut answer).unwrap();
        answer
    }

    #[test]
    fn close_and_errors() {
        let address = start();
        let mut browser = TcpStream::connect(address).unwrap();
        browser
            .write_all(b"GET /index.html HTTP/1.1\r\nHost: x\r\n")
            .unwrap();
        browser.write_all(b"Connection: close\r\n\r\n").unwrap();
        let answer = read_all(&mut browser);
        assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(answer.contains("Connection: close\r\n"));
        assert!(answer.contains("It works!"));

        let mut browser = TcpStream::connect(address).unwrap();
        browser.write_all(b"GET / HTTP/1.0\r\n\r\n").unwrap();
        assert!(read_all(&mut browser).contains("Connection: close\r\n"));

        let mut browser = TcpStream::connect(address).unwrap();
        browser.write_all(b"BROKEN\r\n\r\n").unwrap();
        assert!(read_all(&mut browser).starts_with("HTTP/1.1 400 Bad Request\r\n"));
    }

    #[test]
    fn keep_alive_and_pipelining() {
        let address = start();
        let mut browser = TcpStream::connect(address).unwrap();
        let mut buf = [0u8; 4096];

        browser
            .write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        let n = browser.read(&mut buf).unwrap();
        let first = String::from_utf8_lossy(&buf[..n]).to_string();
        assert!(first.contains("Connection: keep-alive\r\n"));
        assert!(first.contains("It works!"));

        // Two requests in one packet, the last one closes.
        browser
            .write_all(b"GET /index.html HTTP/1.1\r\nHost: x\r\n\r\nGET /missing HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            .unwrap();
        let rest = read_all(&mut browser);
        assert!(rest.contains("It works!"));
        assert!(rest.contains("HTTP/1.1 404 Not Found"));
    }
}

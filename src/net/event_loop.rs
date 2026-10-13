//! THE loop: one epoll_wait, then at most one accept, read or write per event.

use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::time::{Duration, Instant};

use crate::client::{Client, Progress};
use crate::net::epoll::{Epoll, Event, READ, WRITE};
use crate::net::listener::Listener;

const CLIENT_TIMEOUT: Duration = Duration::from_secs(30);
const TICK_MS: i32 = 1000;

const HELLO: &[u8] = b"HTTP/1.1 200 OK\r\n\
Content-Type: text/plain\r\n\
Content-Length: 6\r\n\
Connection: close\r\n\
\r\n\
Hello\n";

pub struct Server {
    epoll: Epoll,
    listeners: HashMap<RawFd, Listener>,
    clients: HashMap<RawFd, Client>,
}

impl Server {
    pub fn new(listeners: Vec<Listener>) -> io::Result<Self> {
        let epoll = Epoll::new()?;
        let mut by_fd = HashMap::new();
        for listener in listeners {
            let fd = listener.socket.as_raw_fd();
            epoll.add(fd, READ)?;
            by_fd.insert(fd, listener);
        }
        Ok(Self {
            epoll,
            listeners: by_fd,
            clients: HashMap::new(),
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
        let Ok((stream, _address)) = listener.socket.accept() else {
            return;
        };
        if stream.set_nonblocking(true).is_err() {
            return;
        }
        let fd = stream.as_raw_fd();
        if self.epoll.add(fd, READ).is_ok() {
            self.clients.insert(fd, Client::new(stream, CLIENT_TIMEOUT));
        }
    }

    fn handle_client(&mut self, event: Event) {
        let Some(client) = self.clients.get_mut(&event.fd) else {
            return;
        };
        let progress = if event.writable {
            client.write_once(CLIENT_TIMEOUT)
        } else if event.readable {
            let progress = client.read_once(CLIENT_TIMEOUT);
            // Until we parse requests, any full header block gets HELLO.
            if progress == Progress::Continue && has_header_end(&client.read_buf) {
                client.read_buf.clear();
                client.write_buf = HELLO.to_vec();
                client.written = 0;
                if self.epoll.modify(event.fd, WRITE).is_err() {
                    self.close(event.fd);
                    return;
                }
            }
            progress
        } else {
            Progress::Closed
        };
        if progress != Progress::Continue {
            self.close(event.fd);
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

fn has_header_end(buf: &[u8]) -> bool {
    buf.windows(4).any(|window| window == b"\r\n\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::parser::parse;
    use crate::net::listener::open_listeners;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    #[test]
    fn answers_hello_and_closes() {
        let config = parse("server { listen 127.0.0.1:0; }").unwrap();
        let listeners = open_listeners(&config).unwrap();
        let address = listeners[0].socket.local_addr().unwrap();
        std::thread::spawn(move || Server::new(listeners).unwrap().run());

        let mut browser = TcpStream::connect(address).unwrap();
        browser.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n").unwrap();
        browser.write_all(b"\r\n").unwrap();
        let mut answer = String::new();
        browser.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(answer.ends_with("\r\n\r\nHello\n"));
    }
}

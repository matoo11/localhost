//! THE loop: one epoll_wait, then at most one accept, read or write per event.

use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::process::Child;
use std::time::{Duration, Instant};

use crate::cgi::{output, process, CgiJob};
use crate::client::{Client, Progress};
use crate::config::settings::Config;
use crate::handlers::{self, error_page, Outcome, Peer};
use crate::http::response::Response;
use crate::http::status::Status;
use crate::net::epoll::{Epoll, Event, NONE, READ, WRITE};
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
    /// CGI pipe fd -> the client fd it belongs to.
    pipes: HashMap<RawFd, RawFd>,
    /// Finished or killed scripts we still have to `waitpid`.
    zombies: Vec<Child>,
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
            pipes: HashMap::new(),
            zombies: Vec::new(),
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
            } else if let Some(&client_fd) = self.pipes.get(&event.fd) {
                self.handle_pipe(event, client_fd);
            } else {
                self.handle_client(event);
            }
        }
        self.close_expired();
        self.zombies
            .retain_mut(|child| matches!(child.try_wait(), Ok(None)));
        Ok(())
    }

    fn accept(&mut self, listener_fd: RawFd) {
        let Some(listener) = self.listeners.get(&listener_fd) else {
            return;
        };
        let listen = listener.listen.clone();
        let Ok((stream, address)) = listener.socket.accept() else {
            return;
        };
        if stream.set_nonblocking(true).is_err() {
            return;
        }
        let fd = stream.as_raw_fd();
        if self.epoll.add(fd, READ).is_ok() {
            let peer = address.ip().to_string();
            self.clients
                .insert(fd, Client::new(stream, listen, peer, CLIENT_TIMEOUT));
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

    /// If read_buf holds a complete request, handle it.
    fn respond_if_ready(&mut self, fd: RawFd) {
        let Some(client) = self.clients.get_mut(&fd) else {
            return;
        };
        let config = &self.config;
        let peer = Peer {
            listen: &client.listen,
            addr: &client.peer,
        };
        let parsed = client.parser.feed(&mut client.read_buf, |request| {
            handlers::body_limit(config, peer.listen, request)
        });
        let (outcome, keep_alive) = match parsed {
            Ok(None) => return,
            Ok(Some(request)) => (
                handlers::handle(config, &peer, &mut self.sessions, &request),
                request.keep_alive(),
            ),
            // The rest of a bad request is unknown, so we cannot keep the connection.
            Err(status) => (
                Outcome::Done(handlers::error_for(config, peer.listen, status)),
                false,
            ),
        };
        client.keep_alive = keep_alive;
        match outcome {
            Outcome::Done(response) => self.send(fd, response),
            Outcome::Cgi(job) => self.start_cgi(fd, job),
        }
    }

    fn send(&mut self, fd: RawFd, response: Response) {
        let Some(client) = self.clients.get_mut(&fd) else {
            return;
        };
        client.write_buf = response.to_bytes(client.keep_alive);
        client.written = 0;
        if self.epoll.modify(fd, WRITE).is_err() {
            self.close(fd);
        }
    }

    fn start_cgi(&mut self, fd: RawFd, job: CgiJob) {
        let error_pages = job.error_pages.clone();
        let failed = || {
            error_page::with_pages(&error_pages, handlers::error(Status::InternalServerError))
        };
        let Ok(cgi) = process::spawn(job) else {
            return self.send(fd, failed());
        };
        let pipes = [(cgi.stdin_fd(), WRITE), (cgi.stdout_fd(), READ)];
        let Some(client) = self.clients.get_mut(&fd) else {
            return self.release_cgi(cgi, true);
        };
        client.cgi = Some(cgi);
        // Ignore the browser until the script is done (hang-ups are still reported).
        let mut ok = self.epoll.modify(fd, NONE).is_ok();
        for (pipe, interest) in pipes {
            if let Some(pipe) = pipe {
                ok = ok && self.epoll.add(pipe, interest).is_ok();
                self.pipes.insert(pipe, fd);
            }
        }
        if !ok {
            self.drop_cgi(fd);
            self.send(fd, failed());
        }
    }

    fn handle_pipe(&mut self, event: Event, client_fd: RawFd) {
        let Some(cgi) = self
            .clients
            .get_mut(&client_fd)
            .and_then(|client| client.cgi.as_mut())
        else {
            self.forget_pipe(event.fd);
            return;
        };
        if cgi.stdin_fd() == Some(event.fd) {
            if cgi.write_input() != Progress::Continue {
                // All written (or the script stopped reading): closing stdin sends EOF.
                cgi.stdin = None;
                self.forget_pipe(event.fd);
            }
        } else if cgi.read_output() != Progress::Continue {
            cgi.stdout = None;
            self.forget_pipe(event.fd);
            self.finish_cgi(client_fd);
        }
    }

    /// The script closed its output: turn it into the response.
    fn finish_cgi(&mut self, client_fd: RawFd) {
        let Some(cgi) = self
            .clients
            .get_mut(&client_fd)
            .and_then(|client| client.cgi.take())
        else {
            return;
        };
        let response = output::parse(&cgi.output)
            .unwrap_or_else(|| handlers::error(Status::InternalServerError));
        let response = error_page::with_pages(&cgi.error_pages, response);
        self.release_cgi(cgi, false);
        self.send(client_fd, response);
    }

    fn forget_pipe(&mut self, pipe: RawFd) {
        let _ = self.epoll.delete(pipe);
        self.pipes.remove(&pipe);
    }

    /// Stops the client's script, if it has one.
    fn drop_cgi(&mut self, client_fd: RawFd) {
        let cgi = self
            .clients
            .get_mut(&client_fd)
            .and_then(|client| client.cgi.take());
        if let Some(cgi) = cgi {
            self.release_cgi(cgi, true);
        }
    }

    /// Closes the pipes and keeps the script to reap later if it still runs.
    fn release_cgi(&mut self, mut cgi: process::CgiProcess, kill: bool) {
        for pipe in [cgi.stdin_fd(), cgi.stdout_fd()].into_iter().flatten() {
            self.forget_pipe(pipe);
        }
        if matches!(cgi.child.try_wait(), Ok(None)) {
            if kill {
                let _ = cgi.child.kill();
            }
            self.zombies.push(cgi.child);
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
        self.drop_cgi(fd);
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

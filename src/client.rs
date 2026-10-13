//! One connected browser: buffers, state, timer.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use crate::cgi::process::CgiProcess;
use crate::config::settings::Listen;
use crate::http::request::RequestParser;

const READ_CHUNK: usize = 8192;

#[derive(Debug, PartialEq, Eq)]
pub enum Progress {
    Continue,
    Done,
    Closed,
}

pub struct Client {
    pub stream: TcpStream,
    pub listen: Listen,
    pub peer: String,
    pub read_buf: Vec<u8>,
    pub write_buf: Vec<u8>,
    pub written: usize,
    pub deadline: Instant,
    pub parser: RequestParser,
    pub keep_alive: bool,
    pub cgi: Option<CgiProcess>,
}

impl Client {
    pub fn new(stream: TcpStream, listen: Listen, peer: String, timeout: Duration) -> Self {
        Self {
            stream,
            listen,
            peer,
            read_buf: Vec::new(),
            write_buf: Vec::new(),
            written: 0,
            deadline: Instant::now() + timeout,
            parser: RequestParser::default(),
            keep_alive: false,
            cgi: None,
        }
    }

    pub fn read_once(&mut self, timeout: Duration) -> Progress {
        let mut chunk = [0u8; READ_CHUNK];
        match self.stream.read(&mut chunk) {
            Ok(0) => Progress::Closed,
            Ok(n) => {
                self.read_buf
                    .extend_from_slice(chunk.get(..n).unwrap_or_default());
                self.deadline = Instant::now() + timeout;
                Progress::Continue
            }
            Err(error) if is_retry(&error) => Progress::Continue,
            Err(_) => Progress::Closed,
        }
    }

    /// A partial write keeps the rest for the next writable event.
    pub fn write_once(&mut self, timeout: Duration) -> Progress {
        let rest = self.write_buf.get(self.written..).unwrap_or_default();
        if rest.is_empty() {
            return Progress::Done;
        }
        match self.stream.write(rest) {
            Ok(0) => Progress::Closed,
            Ok(n) => {
                self.written += n;
                self.deadline = Instant::now() + timeout;
                if self.written >= self.write_buf.len() {
                    Progress::Done
                } else {
                    Progress::Continue
                }
            }
            Err(error) if is_retry(&error) => Progress::Continue,
            Err(_) => Progress::Closed,
        }
    }
}

/// EAGAIN / EINTR: try again on the next event.
fn is_retry(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

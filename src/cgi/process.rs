//! fork, pipes, exec, kill, waitpid.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use super::CgiJob;
use crate::client::Progress;

const READ_CHUNK: usize = 8192;
pub const CGI_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_OUTPUT: usize = 64 * 1024 * 1024;

pub struct CgiProcess {
    pub child: Child,
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    input: Vec<u8>,
    written: usize,
    pub output: Vec<u8>,
    pub error_pages: HashMap<u16, PathBuf>,
    /// The script is killed (504) if it is not done by then.
    pub deadline: Instant,
}

/// Starts `interpreter script` in the script's folder, with non-blocking pipes.
pub fn spawn(job: CgiJob) -> io::Result<CgiProcess> {
    let mut command = Command::new(&job.interpreter);
    command
        .arg(&job.script)
        .env_clear()
        .envs(job.env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(folder) = job.script.parent() {
        command.current_dir(folder);
    }
    let mut child = command.spawn()?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    for fd in [
        stdin.as_ref().map(AsRawFd::as_raw_fd),
        stdout.as_ref().map(AsRawFd::as_raw_fd),
    ]
    .into_iter()
    .flatten()
    {
        if let Err(error) = set_nonblocking(fd) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    }
    let mut process = CgiProcess {
        child,
        stdin,
        stdout,
        input: job.body,
        written: 0,
        output: Vec::new(),
        error_pages: job.error_pages,
        deadline: Instant::now() + CGI_TIMEOUT,
    };
    if process.input.is_empty() {
        // No body: close stdin now so the script sees EOF.
        process.stdin = None;
    }
    Ok(process)
}

impl CgiProcess {
    pub fn stdin_fd(&self) -> Option<RawFd> {
        self.stdin.as_ref().map(AsRawFd::as_raw_fd)
    }

    pub fn stdout_fd(&self) -> Option<RawFd> {
        self.stdout.as_ref().map(AsRawFd::as_raw_fd)
    }

    /// One `write` of the request body to the script's stdin.
    pub fn write_input(&mut self) -> Progress {
        let Some(stdin) = self.stdin.as_mut() else {
            return Progress::Done;
        };
        let rest = self.input.get(self.written..).unwrap_or_default();
        match stdin.write(rest) {
            Ok(n) => {
                self.written += n;
                if self.written >= self.input.len() {
                    Progress::Done
                } else {
                    Progress::Continue
                }
            }
            Err(e) if is_retry(&e) => Progress::Continue,
            Err(_) => Progress::Closed,
        }
    }

    /// One `read` of the script's stdout. `Done` at EOF.
    pub fn read_output(&mut self) -> Progress {
        let Some(stdout) = self.stdout.as_mut() else {
            return Progress::Done;
        };
        let mut chunk = [0u8; READ_CHUNK];
        match stdout.read(&mut chunk) {
            Ok(0) => Progress::Done,
            Ok(n) => {
                self.output
                    .extend_from_slice(chunk.get(..n).unwrap_or_default());
                if self.output.len() > MAX_OUTPUT {
                    // Too much: stop reading. The script then fails to write and exits (500).
                    return Progress::Closed;
                }
                Progress::Continue
            }
            Err(e) if is_retry(&e) => Progress::Continue,
            Err(_) => Progress::Closed,
        }
    }
}

fn is_retry(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    // SAFETY: plain fcntl calls on an fd we own.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

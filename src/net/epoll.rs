//! Small safe wrapper around libc epoll.
//!
//! Each registered fd is stored as the event's data, so `wait` tells us
//! directly which socket or pipe is ready.

use std::io;
use std::os::fd::RawFd;

/// Interest flags for `add` / `modify`.
pub const READ: u32 = libc::EPOLLIN as u32;
pub const WRITE: u32 = libc::EPOLLOUT as u32;
/// Only hang-ups and errors are reported.
pub const NONE: u32 = 0;

/// How many events one `wait` can return.
const MAX_EVENTS: usize = 256;

/// One ready fd, as returned by `wait`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub fd: RawFd,
    pub readable: bool,
    pub writable: bool,
    /// The other side hung up or the fd has an error.
    pub closed: bool,
}

pub struct Epoll {
    fd: RawFd,
    events: Vec<libc::epoll_event>,
}

impl Epoll {
    pub fn new() -> io::Result<Self> {
        // SAFETY: plain syscall, no pointers.
        let fd = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            fd,
            events: vec![libc::epoll_event { events: 0, u64: 0 }; MAX_EVENTS],
        })
    }

    pub fn add(&self, fd: RawFd, interest: u32) -> io::Result<()> {
        self.ctl(libc::EPOLL_CTL_ADD, fd, interest)
    }

    pub fn modify(&self, fd: RawFd, interest: u32) -> io::Result<()> {
        self.ctl(libc::EPOLL_CTL_MOD, fd, interest)
    }

    pub fn delete(&self, fd: RawFd) -> io::Result<()> {
        self.ctl(libc::EPOLL_CTL_DEL, fd, 0)
    }

    fn ctl(&self, op: libc::c_int, fd: RawFd, interest: u32) -> io::Result<()> {
        let mut event = libc::epoll_event {
            events: interest,
            u64: fd as u64,
        };
        // SAFETY: `event` lives for the whole call.
        if unsafe { libc::epoll_ctl(self.fd, op, fd, &mut event) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Waits for ready fds. `timeout_ms = -1` waits forever.
    /// A signal (`EINTR`) is not an error: it just returns no events.
    pub fn wait(&mut self, timeout_ms: i32) -> io::Result<Vec<Event>> {
        // SAFETY: the buffer holds `events.len()` entries.
        let count = unsafe {
            libc::epoll_wait(
                self.fd,
                self.events.as_mut_ptr(),
                self.events.len() as libc::c_int,
                timeout_ms,
            )
        };
        if count < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                return Ok(Vec::new());
            }
            return Err(error);
        }
        let ready = self.events.iter().take(count as usize).map(|event| {
            // Copy out of the packed struct before reading the fields.
            let flags = event.events;
            let data = event.u64;
            Event {
                fd: data as RawFd,
                readable: flags & libc::EPOLLIN as u32 != 0,
                writable: flags & libc::EPOLLOUT as u32 != 0,
                closed: flags & (libc::EPOLLHUP | libc::EPOLLERR) as u32 != 0,
            }
        });
        Ok(ready.collect())
    }
}

impl Drop for Epoll {
    fn drop(&mut self) {
        // SAFETY: we own this fd and close it once.
        unsafe { libc::close(self.fd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use std::os::fd::AsRawFd;

    #[test]
    fn reports_a_waiting_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut epoll = Epoll::new().unwrap();
        epoll.add(listener.as_raw_fd(), READ).unwrap();

        // Nothing is ready yet.
        assert!(epoll.wait(0).unwrap().is_empty());

        let _client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let events = epoll.wait(1000).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].fd, listener.as_raw_fd());
        assert!(events[0].readable);

        // After delete, epoll stays quiet.
        epoll.delete(listener.as_raw_fd()).unwrap();
        assert!(epoll.wait(0).unwrap().is_empty());
    }
}

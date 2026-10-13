//! Decodes Transfer-Encoding: chunked.

use super::status::Status;

const MAX_LINE: usize = 1024;

#[derive(Debug)]
enum State {
    Size,
    Data(usize),
    DataEnd,
    Trailers,
    Done,
}

#[derive(Debug)]
pub struct Chunked {
    state: State,
    pub body: Vec<u8>,
}

impl Chunked {
    pub fn new() -> Self {
        Self {
            state: State::Size,
            body: Vec::new(),
        }
    }

    /// Takes what it can from `buf`. Returns true once the last chunk is read.
    pub fn feed(&mut self, buf: &mut Vec<u8>, limit: usize) -> Result<bool, Status> {
        loop {
            match self.state {
                State::Size => {
                    let Some(line) = take_line(buf)? else {
                        return Ok(false);
                    };
                    let hex = line.split(';').next().unwrap_or_default().trim();
                    let size = usize::from_str_radix(hex, 16).map_err(|_| Status::BadRequest)?;
                    if self.body.len().saturating_add(size) > limit {
                        return Err(Status::PayloadTooLarge);
                    }
                    self.state = if size == 0 {
                        State::Trailers
                    } else {
                        State::Data(size)
                    };
                }
                State::Data(remaining) => {
                    if buf.is_empty() {
                        return Ok(false);
                    }
                    let n = remaining.min(buf.len());
                    self.body.extend(buf.drain(..n));
                    self.state = if n == remaining {
                        State::DataEnd
                    } else {
                        State::Data(remaining - n)
                    };
                }
                State::DataEnd => {
                    let Some(line) = take_line(buf)? else {
                        return Ok(false);
                    };
                    if !line.is_empty() {
                        return Err(Status::BadRequest);
                    }
                    self.state = State::Size;
                }
                State::Trailers => {
                    let Some(line) = take_line(buf)? else {
                        return Ok(false);
                    };
                    if line.is_empty() {
                        self.state = State::Done;
                    }
                }
                State::Done => return Ok(true),
            }
        }
    }
}

/// Removes one line (ending in `\n` or `\r\n`) from the front of `buf`.
fn take_line(buf: &mut Vec<u8>) -> Result<Option<String>, Status> {
    let Some(end) = buf.iter().position(|&b| b == b'\n') else {
        return if buf.len() > MAX_LINE {
            Err(Status::BadRequest)
        } else {
            Ok(None)
        };
    };
    let line: Vec<u8> = buf.drain(..=end).collect();
    let line = line.strip_suffix(b"\n").unwrap_or(&line);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    String::from_utf8(line.to_vec())
        .map(Some)
        .map_err(|_| Status::BadRequest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_in_pieces() {
        let data = b"4\r\nWiki\r\n6;ext=1\r\npedia \r\n0\r\nX-Trailer: 1\r\n\r\nNEXT";
        let mut chunked = Chunked::new();
        let mut buf = Vec::new();
        let mut done = false;
        for byte in data {
            buf.push(*byte);
            if chunked.feed(&mut buf, 100).unwrap() {
                done = true;
                break;
            }
        }
        assert!(done);
        assert_eq!(chunked.body, b"Wikipedia ");
        buf.extend_from_slice(b"NEXT");
        assert_eq!(buf, b"NEXT");
    }

    #[test]
    fn errors() {
        let feed = |data: &[u8], limit| Chunked::new().feed(&mut data.to_vec(), limit);
        assert_eq!(feed(b"zz\r\n", 100), Err(Status::BadRequest));
        assert_eq!(feed(b"3\r\nabcX\r\n", 100), Err(Status::BadRequest));
        assert_eq!(feed(b"10\r\n", 15), Err(Status::PayloadTooLarge));
        assert_eq!(
            feed(b"ffffffffffffffffffff\r\n", 100),
            Err(Status::BadRequest)
        );
    }
}

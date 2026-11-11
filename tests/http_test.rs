//! Real requests against a running server.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::Duration;

struct Server {
    child: Child,
    port: u16,
    uploads: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start() -> Server {
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let uploads = format!("{}/uploads_{port}", env!("CARGO_TARGET_TMPDIR"));
    let _ = std::fs::remove_dir_all(&uploads);
    std::fs::create_dir_all(&uploads).unwrap();
    let config = format!(
        "server {{
            listen 127.0.0.1:{port};
            client_max_body_size 1048576;
            location / {{ methods GET POST; root www; index index.html; }}
            location /up {{ methods GET POST DELETE; root {uploads}; upload_dir {uploads}; }}
            location /cgi-bin {{ methods GET POST; root www/cgi-bin; cgi .py /usr/bin/python3; }}
        }}"
    );
    let path = format!("{}/http_test_{port}.conf", env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(&path, config).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_localhost"))
        .arg(&path)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..50 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return Server {
                child,
                port,
                uploads,
            };
        }
        sleep(Duration::from_millis(50));
    }
    let mut child = child;
    let _ = child.kill();
    let _ = child.wait();
    panic!("server did not start");
}

impl Server {
    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
    }

    /// Sends the pieces with a small pause between them, then reads until the server closes.
    fn send(&self, pieces: &[&[u8]]) -> String {
        let mut stream = self.connect();
        for piece in pieces {
            stream.write_all(piece).unwrap();
            sleep(Duration::from_millis(5));
        }
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        String::from_utf8_lossy(&answer).to_string()
    }
}

fn status(answer: &str) -> u16 {
    answer
        .get(9..12)
        .and_then(|code| code.parse().ok())
        .unwrap_or(0)
}

#[test]
fn split_packets() {
    let server = start();
    let request = b"GET /index.html HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    let bytes: Vec<&[u8]> = request.chunks(1).collect();
    assert_eq!(status(&server.send(&bytes)), 200);
    assert_eq!(status(&server.send(&[&request[..10], &request[10..]])), 200);
}

#[test]
fn bodies_and_delete() {
    let server = start();
    let fixed = server.send(&[
        b"POST /up/fixed.txt HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: 11\r\n\r\nhello",
        b" world",
    ]);
    assert_eq!(status(&fixed), 201, "{fixed}");
    let saved = std::fs::read_to_string(format!("{}/fixed.txt", server.uploads)).unwrap();
    assert_eq!(saved, "hello world");

    let chunked = server.send(&[
        b"POST /up/chunked.txt HTTP/1.1\r\nHost: x\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n",
        b"5\r\nhello\r\n",
        b"6\r\n world\r\n",
        b"0\r\n\r\n",
    ]);
    assert_eq!(status(&chunked), 201, "{chunked}");
    let saved = std::fs::read_to_string(format!("{}/chunked.txt", server.uploads)).unwrap();
    assert_eq!(saved, "hello world");

    let multipart = "--B\r\nContent-Disposition: form-data; name=\"f\"; filename=\"form.txt\"\r\n\r\nfrom a form\r\n--B--\r\n";
    let request = format!(
        "POST /up HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Type: multipart/form-data; boundary=B\r\nContent-Length: {}\r\n\r\n{multipart}",
        multipart.len()
    );
    assert_eq!(status(&server.send(&[request.as_bytes()])), 201);
    let saved = std::fs::read_to_string(format!("{}/form.txt", server.uploads)).unwrap();
    assert_eq!(saved, "from a form");

    let delete = b"DELETE /up/form.txt HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n";
    assert_eq!(status(&server.send(&[delete])), 204);
    assert_eq!(status(&server.send(&[delete])), 404);

    let not_allowed = b"DELETE /index.html HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n";
    assert_eq!(status(&server.send(&[not_allowed])), 405);
}

#[test]
fn malformed() {
    let server = start();
    for request in [
        &b"hello\r\n\r\n"[..],
        b"GET / HTTP/1.1\r\n\r\n",
        b"GET / HTTP/9.9\r\nHost: x\r\n\r\n",
        b"GET /%zz HTTP/1.1\r\nHost: x\r\n\r\n",
        b"GET / HTTP/1.1\r\nHost: x\r\nbad header\r\n\r\n",
        b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: -1\r\n\r\n",
        b"POST / HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n",
    ] {
        let answer = server.send(&[request]);
        assert_eq!(status(&answer), 400, "{}", String::from_utf8_lossy(request));
    }
}

#[test]
fn oversized() {
    let server = start();
    let body = server.send(&[b"POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 2000000\r\n\r\n"]);
    assert_eq!(status(&body), 413);

    let chunked = format!(
        "POST / HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n",
        2_000_000
    );
    assert_eq!(status(&server.send(&[chunked.as_bytes()])), 413);

    let mut head = b"GET / HTTP/1.1\r\nHost: x\r\nX-Big: ".to_vec();
    head.resize(40_000, b'a');
    assert_eq!(status(&server.send(&[&head])), 400);
}

#[test]
fn keep_alive_and_survival() {
    let server = start();
    let answer = server.send(&[
        b"GET / HTTP/1.1\r\nHost: x\r\n\r\nGET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    ]);
    assert_eq!(answer.matches("HTTP/1.1 200").count(), 2, "{answer}");

    // A client that hangs up mid-request must not hurt the server.
    drop(server.connect().write_all(b"GET / HTT"));
    let ok = server.send(&[b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"]);
    assert_eq!(status(&ok), 200);
}

#[test]
fn sessions() {
    let server = start();
    let get = |cookie: &str| {
        let request =
            format!("GET /session HTTP/1.1\r\nHost: x\r\nConnection: close\r\n{cookie}\r\n");
        server.send(&[request.as_bytes()])
    };
    let first = get("");
    let set_cookie = first
        .lines()
        .find_map(|line| line.strip_prefix("Set-Cookie: "))
        .expect("no Set-Cookie on first visit");
    let id = set_cookie.split(';').next().unwrap();
    assert!(first.contains("visited this page 1 time"));

    let second = get(&format!("Cookie: {id}\r\n"));
    assert!(second.contains("visited this page 2 time"), "{second}");
    assert!(!second.contains("Set-Cookie"));

    let stranger = get("");
    assert!(stranger.contains("visited this page 1 time"));
    assert!(!stranger.contains(id));
}

fn get(server: &Server, target: &str) -> String {
    let request = format!("GET {target} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    server.send(&[request.as_bytes()])
}

#[test]
fn cgi_get_and_query() {
    let server = start();
    let answer = get(&server, "/cgi-bin/hello.py/some/path?x=1&y=two");
    assert_eq!(status(&answer), 200, "{answer}");
    assert!(answer.contains("Content-Type: text/html"));
    assert!(answer.contains("REQUEST_METHOD = GET"));
    assert!(answer.contains("QUERY_STRING = x=1&y=two"));
    assert!(answer.contains("PATH_INFO = /some/path"));
}

#[test]
fn cgi_post_form() {
    let server = start();
    let body = "name=Ali&message=hello+there";
    let request = format!(
        "POST /cgi-bin/form.py HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\
         Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let answer = server.send(&[request.as_bytes()]);
    assert_eq!(status(&answer), 200, "{answer}");
    assert!(answer.contains("Thanks, Ali!"));
    assert!(answer.contains("Your message: hello there"));
}

#[test]
fn cgi_errors() {
    let server = start();
    assert_eq!(status(&get(&server, "/cgi-bin/broken.py")), 500);
    assert_eq!(status(&get(&server, "/cgi-bin/missing.py")), 404);

    let started = std::time::Instant::now();
    assert_eq!(status(&get(&server, "/cgi-bin/slow.py")), 504);
    assert!(started.elapsed() < Duration::from_secs(8));
}

/// Audit: several servers on one port, some of them broken. The broken ones
/// are skipped and the good ones still answer, even when one of their
/// addresses cannot be opened.
#[test]
fn broken_servers_do_not_stop_the_good_ones() {
    let free_port = || {
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    };
    let port = free_port();
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let taken_port = taken.local_addr().unwrap().port();
    let config = format!(
        "server {{
            listen 127.0.0.1:{port};
            server_name broken-option;
            colour red;
            location / {{ root www; }}
        }}
        server {{
            listen 127.0.0.1:{port};
            server_name broken-root;
            location / {{ root no_such_folder; }}
        }}
        server {{
            listen 127.0.0.1:{port};
            listen 127.0.0.1:{taken_port};
            server_name good.local;
            location / {{ root www/site2; index index.html; }}
        }}
        server {{
            listen 127.0.0.1:{port};
            server_name main.local;
            location / {{ root www; index index.html; }}
        }}"
    );
    let path = format!("{}/broken_servers_{port}.conf", env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(&path, config).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_localhost"))
        .arg(&path)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let server = Server {
        child,
        port,
        uploads: String::new(),
    };
    let mut up = false;
    for _ in 0..50 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            up = true;
            break;
        }
        sleep(Duration::from_millis(50));
    }
    assert!(up, "server did not start with one broken config");

    let ask = |host: &str| {
        let request = format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
        server.send(&[request.as_bytes()])
    };
    let site2 = std::fs::read_to_string("www/site2/index.html").unwrap();
    let main = std::fs::read_to_string("www/index.html").unwrap();
    let good = ask("good.local");
    assert_eq!(status(&good), 200, "{good}");
    assert!(good.ends_with(&site2));
    let other = ask("main.local");
    assert_eq!(status(&other), 200, "{other}");
    assert!(other.ends_with(&main));
    // The broken servers were dropped: their names fall back to the first
    // good server on the port.
    assert!(ask("broken-root").ends_with(&site2));
    drop(taken);
}

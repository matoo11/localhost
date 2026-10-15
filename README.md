# localhost

A small HTTP/1.1 server written in Rust. It runs in **one process with one
thread**, uses **`epoll`** for all I/O, and serves static files, uploads,
DELETE, cookies and sessions, and Python CGI scripts. NGINX is the model for
how it behaves.

The only dependency is `libc`, used for `epoll`, `fcntl` and `signal`.

## Features

- GET, POST and DELETE. Other methods get `405` with an `Allow` header.
- Several servers and several ports. Virtual hosts are picked by the `Host` header.
- Static files with the right `Content-Type`, index files and folder listing.
- Uploads: raw bodies and `multipart/form-data` (browser forms).
- Request bodies with `Content-Length` or `Transfer-Encoding: chunked`.
- Keep-alive and pipelined requests.
- Cookies, and a session store with a visit-counter demo at `/session`.
- CGI by file extension (Python), with `PATH_INFO`, `QUERY_STRING` and the rest of the CGI environment.
- Error pages for 400, 403, 404, 405, 408, 413, 500 and 504: custom pages from the config, or built-in ones.
- Timeouts for slow clients (408) and slow scripts (504).
- Never crashes: no `unwrap`/`expect` on outside input, and a panic in a handler becomes a 500.

## Run

```sh
cargo run --release                         # uses config/server.conf
cargo run --release -- path/to/other.conf   # any other config
```

Run it from the project folder: paths in the config are relative to where the
server starts. Then open <http://127.0.0.1:8080/>.

## Config file

The file has `server { }` blocks. Each server has options and
`location /path { }` blocks. Every option ends with `;`, and `#` starts a comment.

```nginx
server {
    listen 127.0.0.1:8080;
    listen 127.0.0.1:8081;
    server_name localhost;
    client_max_body_size 10485760;
    error_page 404 www/errors/404.html;

    location / {
        methods GET;
        root www;
        index index.html;
        autoindex off;
    }
    location /uploads {
        methods GET POST DELETE;
        root www/uploads;
        upload_dir www/uploads;
        autoindex on;
    }
    location /old {
        redirect 301 /;
    }
    location /cgi-bin {
        methods GET POST;
        root www/cgi-bin;
        cgi .py /usr/bin/python3;
    }
}
```

### Server options

| Option | Example | Meaning |
|---|---|---|
| `listen` | `listen 127.0.0.1:8080;` | Host and port. Repeat it for more ports. `listen 8080;` means all addresses. |
| `server_name` | `server_name localhost site2.local;` | Names matched against the `Host` header. |
| `client_max_body_size` | `client_max_body_size 1048576;` | Biggest request body in bytes (default 1 MiB). Bigger bodies get 413. |
| `error_page` | `error_page 404 www/errors/404.html;` | Custom page for an error code. |

The **first server** on a host:port is the default when no `server_name` matches.

### Location options

| Option | Example | Meaning |
|---|---|---|
| `methods` | `methods GET POST DELETE;` | Allowed methods (default GET). Others get 405. |
| `root` | `root www;` | Folder for this URL prefix: `/uploads/a.txt` → `www/uploads/a.txt`. |
| `index` | `index index.html;` | File served when the URL is a folder. |
| `autoindex` | `autoindex on;` | List a folder that has no index file (otherwise 403). |
| `redirect` | `redirect 301 /new;` | Send a 301, 302, 307 or 308 redirect. |
| `upload_dir` | `upload_dir www/uploads;` | Where POST saves files. |
| `cgi` | `cgi .py /usr/bin/python3;` | Run files with this extension through this program. |

The longest matching `location` wins, on whole path segments: `/up` matches
`/up/a.txt` but not `/upload`.

### Config errors

The server checks the config before it starts. On a mistake it prints the
line and the reason, then exits with code 1:

```
localhost: config/server.conf: line 7: missing ';' after 'listen'
localhost: config/server.conf: server 1 (localhost): no 'listen'
localhost: config/server.conf: server 2 (a): another server already uses 127.0.0.1:8080 with server_name 'a'
```

It catches unknown options, a bad port or host, an unclosed `{`, duplicate
servers or locations, missing folders, bad redirect codes and a missing CGI
interpreter.

## How it works

### The event loop (`src/net/event_loop.rs`)

```
loop:
    events = epoll_wait(...)            ← the only place the server waits
    for each ready fd:
        listener   → accept 1 client, watch it for READ
        client     → 1 read or 1 write
        CGI pipe   → 1 write to the script's stdin, or 1 read from its stdout
    finish scripts that exited; 504 for scripts over 5 s
    408 / close for silent clients
```

- **One `epoll_wait`** in the whole program, in `Server::turn`.
- Every socket and pipe is **non-blocking** and is read or written **only after
  epoll reports it ready**, once per event. Partial writes keep the rest for
  the next event.
- `EAGAIN`/`EINTR` are not errors: we try again on the next event.
- `SIGPIPE` is ignored, so writing to a closed browser returns an error
  instead of killing the server.

### A request, step by step

1. `client.rs` reads bytes into the client's buffer.
2. `http/request.rs` parses them **piece by piece**: request line, headers
   (max 32 KiB), then the body by `Content-Length` or chunked
   (`http/chunked.rs`). A broken request gets 400, a too-big body gets 413
   right after the headers.
3. `router.rs` picks the server (`Host` header) and the location (longest prefix).
4. `handlers/` answers: method check (405), redirect, CGI, static file / index /
   listing (GET), upload (POST) or delete (DELETE).
5. Error responses get the custom page from the config, or the built-in one.
6. `http/response.rs` adds `Date`, `Server`, `Content-Length` and `Connection`.
   With keep-alive the client then waits for its next request.

### CGI (`src/cgi/`)

- The URL `/cgi-bin/hello.py/some/path?x=1` runs `www/cgi-bin/hello.py` with
  `PATH_INFO=/some/path` and `QUERY_STRING=x=1`.
- The script starts as `python3 /full/path/hello.py` **inside its own folder**,
  so relative paths in the script work. Its environment has `REQUEST_METHOD`,
  `CONTENT_LENGTH`, `CONTENT_TYPE`, `SCRIPT_NAME`, `SERVER_NAME/PORT`,
  `REMOTE_ADDR`, and every header as `HTTP_*` (`HTTP_COOKIE` ...).
- Its stdin and stdout pipes are non-blocking and **go through the same epoll**.
  The body is written to stdin, and stdin is then closed, so the script gets EOF.
- When the output ends, the headers are split from the body (`Status:`,
  `Location:`, `Content-Type:`).
- A script that crashes or exits with an error gets **500**. One that runs
  over **5 s** is killed and gets **504**. Output over 64 MB is cut off (500).
  Every child is reaped with `try_wait`, so there are no zombies.

### Sessions (`src/session.rs`)

`/session` gives each new browser a random id from `/dev/urandom` in a
`SESSIONID` cookie (`HttpOnly`) and counts its visits. A session idle for
30 minutes is removed.

## Tests

```sh
cargo test               # unit tests + real-server tests
sh tests/run_all.sh      # cargo test + a 10 s stress test
sh tests/stress.sh 30    # stress test only (needs: sudo apt install siege)
```

- **Unit tests** live next to the code, in the `mod tests` block at the bottom
  of each file. They cover the config parser and checks (with broken configs
  written as strings), the request parser (split packets, chunked, malformed,
  too big), routing, static files, uploads, delete, error pages, CGI output,
  sessions, keep-alive and timeouts.
- **`tests/http_test.rs`** starts the real server on a free port and sends raw
  requests: split packets, bodies, malformed requests, oversized requests,
  keep-alive, uploads and delete, sessions, and CGI (GET, POST form, broken
  script → 500, slow script → 504).
- **`tests/stress.sh`** runs `siege -b` against an empty page. It fails if
  availability is under 99.5 %, if the server died, or if open file
  descriptors grew. Without siege it uses `ab` instead.

Memory leaks: `stress.sh` prints memory before and after. For a full check,
run the server under valgrind while sending requests:

```sh
valgrind --leak-check=full ./target/debug/localhost config/server.conf
```

## Try it during the audit

```sh
curl -i http://127.0.0.1:8080/                                  # 200 index
curl -i http://127.0.0.1:8080/nope                              # 404 custom page
curl -i -X DELETE http://127.0.0.1:8080/                        # 405 + Allow
curl -i http://127.0.0.1:8080/old                               # 301 redirect
curl -i --path-as-is http://127.0.0.1:8080/../Cargo.toml        # 403
curl -i http://127.0.0.1:8080/uploads/                          # folder listing
curl -i -F "file=@README.md" http://127.0.0.1:8080/uploads      # 201 upload
curl -i -X DELETE http://127.0.0.1:8080/uploads/README.md       # 204 delete
curl -i -H "Transfer-Encoding: chunked" -d "hi" http://127.0.0.1:8080/uploads/chunk.txt
curl -i "http://127.0.0.1:8080/cgi-bin/hello.py/a/b?x=1"        # CGI
curl -i -d "name=Ali&message=hi" http://127.0.0.1:8080/cgi-bin/form.py
curl -i http://127.0.0.1:8080/cgi-bin/slow.py                   # 504 after 5 s
curl -i http://127.0.0.1:8080/cgi-bin/broken.py                 # 500
curl -i -c jar -b jar http://127.0.0.1:8080/session             # run twice: count goes up
curl -i --resolve site2.local:8080:127.0.0.1 http://site2.local:8080/   # virtual host
curl -i --resolve site2.local:8080:127.0.0.1 -d "$(head -c 2000 /dev/zero | tr '\0' a)" http://site2.local:8080/  # 413
curl -i http://127.0.0.1:8081/                                  # second port
siege -b http://127.0.0.1:8080/empty.html                       # stress
```

## Project layout

```
config/server.conf       the config used for the audit
www/                     the site: index.html, upload.html, empty.html,
                         errors/, uploads/, cgi-bin/, site2/
src/main.rs              reads the config, opens the listeners, runs the loop
src/config/              tokenizer, parser, checks, settings structs
src/net/                 epoll wrapper, listeners, the event loop
src/client.rs            one connection: buffers, deadline, parser, CGI
src/http/                request parser, chunked, headers, response, status, MIME
src/router.rs            server by Host, location by longest prefix
src/handlers/            static files, listing, upload, delete, redirect, error pages
src/cgi/                 find the script, environment, process, output parsing
src/session.rs           cookies and the session store
tests/                   http_test.rs, run_all.sh, stress.sh
```

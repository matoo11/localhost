# localhost — Task checklist

We build the server from zero. Scope is what the audit needs, nothing more:
a friend's finished version of this project (`../localhost-main`) shows that
these tasks are enough. One task = one commit, do them in order.

### Three rules to keep in mind the whole time

1. **One process, one thread, one `epoll_wait`.** Only the event loop waits.
2. **Never read or write unless epoll said so.** Sockets and CGI pipes are
   non-blocking and registered in epoll. One read or one write per event.
3. **Never crash.** No `unwrap()`, `expect()` or `panic!` on input from the
   network, the disk or the config. Add to `Cargo.toml`:
   `[lints.clippy] unwrap_used = "deny"`, `expect_used = "deny"`, `panic = "deny"`.

### Ways we keep it small

- `client_max_body_size` is a plain number of bytes (no `10M` parsing).
- CGI uses `std::process::Command` with piped stdin/stdout instead of a hand-written
  fork/exec. We set the pipes non-blocking and put them in epoll.
- Big files are sent in 64 KiB pieces from the write handler. No `sendfile` needed.
- Only GET, POST, DELETE. Anything else gets 405.
- Tests are plain `cargo test` files. Use shell scripts only for siege.

---

## Phase 1: Setup

- [x] 1. Cargo project with `libc`, `.gitignore`, README, task list (`init: project skeleton`)
- [x] 2. Empty folders and `mod.rs` files (`chore: module skeleton`)

## Phase 2: Config (`src/config/`)

- [x] 3. Write `config/server.conf` and the `ServerSettings` / `RouteSettings` structs
      to match it: `listen host:port` (several allowed), `server_name`, `error_page`,
      `client_max_body_size`, and `location` with `methods`, `root`, `index`,
      `autoindex`, `redirect`, `upload_dir`, `cgi .py /usr/bin/python3`
      (`feat: config settings`)
- [x] 4. Tokenizer + parser for `server { location { } }`, with line numbers in errors
      (`feat: config parser`)
- [x] 5. Checks: no `listen`, bad port, unknown option, unclosed `{`, duplicate
      host:port:server_name, missing root folder. Print the error and exit 1
      (`feat: config checks`)
- [x] 6. Unit tests in `parser.rs` and `checks.rs` with broken configs written as
      strings: every one is rejected, and `server.conf` is accepted (`test: config`)

## Phase 3: Sockets and the loop (`src/net/`, `src/client.rs`)

- [x] 7. `epoll.rs`: safe `add` / `modify` / `delete` / `wait`, and a non-blocking
      listener for each unique host:port. Ignore `SIGPIPE` (`feat: epoll and listeners`)
- [x] 8. Event loop: accept clients, keep a `Client` (read buffer, write buffer + offset,
      deadline), switch between read and write interest, close on EOF or error, and
      send a hard-coded "Hello" (`feat: event loop`)

## Phase 4: HTTP (`src/http/`)

- [x] 9. `Method`, `Status` (200 201 204 301 302 400 403 404 405 408 413 500 504),
      and case-insensitive `Headers` (`feat: http types`)
- [x] 10. Incremental parser: request line, `%XX` decoding, query string, headers
      (32 KiB cap), body by `Content-Length` or chunked. Errors give 400, and a
      too-big body gives 413 as soon as we know (`feat: request parser`)
- [x] 11. `Response` builder (`Date`, `Server`, `Content-Length`, MIME by extension),
      keep-alive and `Connection: close` (`feat: responses and keep-alive`)
- [x] 12. `tests/http_test.rs`: split packets, chunked, malformed, oversized
      (`test: request parser`)

## Phase 5: Routing and handlers (`src/router.rs`, `src/handlers/`)

- [x] 13. Pick the server by `Host` (the first one on that port is the default), pick the
      route by longest prefix, send 405 + `Allow`, and handle redirects
      (`feat: routing`)
- [x] 14. Turn the URL into a file path under root, with 403 on `..`. Serve the file,
      send 404 if it's missing, use the index file for folders, and show the
      autoindex listing or 403 (`feat: static files`)
- [x] 15. Error pages: the ones from the config, and a built-in page as fallback.
      Any internal failure becomes 500 (`feat: error pages`)
- [x] 16. Uploads: raw body and `multipart/form-data` into `upload_dir` with safe names,
      answering 201. DELETE answers 204 / 404 / 403. Add `www/upload.html`
      (`feat: upload and delete`)

## Phase 6: Cookies, sessions, CGI

- [ ] 17. Parse `Cookie`, add `Set-Cookie`, keep a session store (random id from
      `/dev/urandom`, idle expiry), and a visit-counter demo (`feat: sessions`)
- [ ] 18. CGI: pick the script by extension and build the env (`REQUEST_METHOD`,
      `QUERY_STRING`, `PATH_INFO`, `CONTENT_LENGTH`, `CONTENT_TYPE`,
      `HTTP_COOKIE` ...). Spawn it in the script's folder, with the pipes in epoll.
      Write the body, close stdin, read the output, and split it into headers + body
      (`feat: cgi`)
- [ ] 19. CGI cleanup: kill a script after 5 s and answer 504. A script that fails gives 500.
      Reap every child with `try_wait` (`feat: cgi timeout`)
- [ ] 20. Add `www/cgi-bin/hello.py`, `form.py` and `slow.py`, with tests for GET, POST,
      query string and slow (`test: cgi`)

## Phase 7: Hardening and stress

- [ ] 21. Client timeouts: 408 for an unfinished request, close idle keep-alive. Handle
      `EINTR` / `EAGAIN` everywhere (`feat: timeouts`)
- [ ] 22. `tests/stress.sh`: `siege -b` on an empty page with availability >= 99.5%,
      and the open-fd count before and after. Fix what it finds (`test: stress`)

## Phase 8: Finish

- [ ] 23. README: how to run, config options, how the loop and CGI work, how to test
      (`docs: readme`)
- [ ] 24. `cargo fmt`, `cargo clippy --all-targets` clean, all tests green
      (`style: final check`)
- [ ] 25. Bonus (only if there's time): `.php` CGI through `/usr/bin/php` (`feat: php cgi`)

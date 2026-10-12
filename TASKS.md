# localhost — Task checklist

Every task is small enough to be one commit. Do them in order. When a task is
done, commit with the message in brackets, then move on to the next one.

## Final layout we are aiming for

```
localhost/
├── Cargo.toml               # only dependency: libc
├── README.md                # the documentation the auditor reads
├── TASKS.md                 # this file
├── config/
│   ├── server.conf          # the config we run during the audit
│   └── broken/              # bad config files, used by the tests
├── www/                     # the files our server hands out
│   ├── index.html
│   ├── upload.html          # a form to try uploads from the browser
│   ├── errors/              # 400, 403, 404, 405, 413, 500 pages
│   ├── uploads/             # where uploaded files land
│   └── cgi-bin/             # hello.py, form.py, counter.py ...
├── tests/
│   ├── run_all.sh           # runs every test below, prints pass / fail
│   ├── config_test.rs       # good and bad config files
│   ├── http_test.rs         # real requests against a running server
│   └── stress.sh            # siege + memory leak check
└── src/
    ├── main.rs              # reads the config path, starts the server
    ├── config/
    │   ├── mod.rs
    │   ├── settings.rs      # ServerSettings, RouteSettings (plain structs)
    │   ├── tokenizer.rs     # turns the file into words and { } ;
    │   ├── parser.rs        # turns the words into settings
    │   └── checks.rs        # catches mistakes before the server starts
    ├── net/
    │   ├── mod.rs
    │   ├── epoll.rs         # small safe wrapper around libc epoll
    │   ├── listener.rs      # opens a non-blocking socket on host:port
    │   └── event_loop.rs    # THE loop: one epoll_wait, then react
    ├── client.rs            # one connected browser: buffers, state, timer
    ├── http/
    │   ├── mod.rs
    │   ├── method.rs        # GET, POST, DELETE ...
    │   ├── status.rs        # 200, 404 ... and their reason text
    │   ├── headers.rs       # case-insensitive header map
    │   ├── request.rs       # reads a request piece by piece
    │   ├── chunked.rs       # decodes Transfer-Encoding: chunked
    │   ├── response.rs      # builds the bytes we send back
    │   └── mime.rs          # file extension -> Content-Type
    ├── router.rs            # which server? which route? allowed?
    ├── handlers/
    │   ├── mod.rs
    │   ├── static_files.rs  # GET a file
    │   ├── listing.rs       # the "Index of /..." page
    │   ├── upload.rs        # POST: raw body and multipart forms
    │   ├── delete.rs        # DELETE a file
    │   ├── redirect.rs      # 301 / 302 from the config
    │   └── error_page.rs    # default and custom error pages
    ├── cgi/
    │   ├── mod.rs
    │   ├── env.rs           # PATH_INFO, QUERY_STRING, CONTENT_LENGTH ...
    │   ├── process.rs       # fork, pipes, exec, kill, waitpid
    │   └── output.rs        # splits the script output into headers + body
    └── session.rs           # cookies and the session store
```

### Three rules to keep in mind the whole time

1. **One process, one thread, one `epoll_wait`.** The event loop calls
   `epoll_wait` once per turn. Nobody else is allowed to wait.
2. **Never read or write unless epoll said so.** Sockets, CGI pipes — all
   of them are non-blocking and registered in epoll.
3. **Never crash.** No `unwrap()` or `expect()` on anything that comes from the
   network, the disk or the config. Bad input becomes an error response,
   not a panic.

---

## Phase 1: Setup

- [ ] 1. Create the Cargo project with `libc`, `.gitignore`, a short README and this task list (`init: project skeleton`)
- [ ] 2. Create the empty folders and `mod.rs` files from the layout above (`chore: module skeleton`)

## Phase 2: The config file

- [ ] 3. Write `config/server.conf` by hand and add `ServerSettings` + `RouteSettings` to match it (`feat: config settings`)
- [ ] 4. Tokenizer: split the file into words, `{`, `}` and `;`, with a test (`feat: config tokenizer`)
- [ ] 5. Parser: `server` blocks with `listen`, `server_name`, `error_page`, `client_max_body_size` (sizes like `10M`) (`feat: parse server blocks`)
- [ ] 6. Parser: `location` blocks with methods, root, index, redirect, autoindex, cgi (`feat: parse routes`)
- [ ] 7. Checks: missing `listen`, bad port, unknown option, unclosed `{`, duplicate servers, with a clear message and a clean exit (`feat: config checks`)
- [ ] 8. Add bad configs to `config/broken/` and test that each is rejected and `server.conf` is accepted (`test: config parsing`)

## Phase 3: Sockets and epoll

- [ ] 9. Wrap `epoll_create1`, `epoll_ctl` and `epoll_wait` in `net/epoll.rs` (`feat: epoll wrapper`)
- [ ] 10. Open one non-blocking listener per unique host:port and ignore `SIGPIPE` (`feat: listeners`)
- [ ] 11. Event loop: accept new clients and keep a `Client` with buffers and a last-activity time (`feat: accept clients`)
- [ ] 12. Read and write only when epoll says so, switch interest with `epoll_ctl`, keep leftovers of partial writes (`feat: epoll driven io`)
- [ ] 13. Close clients cleanly on EOF or error, and send a hard-coded "Hello" to see it in the browser (`feat: hello world response`)

## Phase 4: Reading requests

- [ ] 14. Add `Method`, `Status` and a case-insensitive `Headers` map (`feat: http basic types`)
- [ ] 15. Parse the request line, path, query string (with `%20` decoding) and headers, fed piece by piece (`feat: incremental request parser`)
- [ ] 16. Read the body using `Content-Length` or `Transfer-Encoding: chunked` (`feat: request body`)
- [ ] 17. Reject broken requests with 400 and too-big bodies with 413, as early as possible (`feat: request errors`)
- [ ] 18. Test: request line, headers, split packets, chunked, oversized (`test: request parser`)

## Phase 5: Sending responses

- [ ] 19. `Response` builder with `Date`, `Server`, `Content-Length` and MIME types (`feat: response builder`)
- [ ] 20. Keep-alive and `Connection: close`, reset the client after each response (`feat: keep-alive`)

## Phase 6: Routing

- [ ] 21. Pick the server by `Host` (default: first on that port) and the route by longest prefix (`feat: routing`)
- [ ] 22. Answer 405 with `Allow`, and 301/302 redirections from the config (`feat: method check and redirects`)
- [ ] 23. Map the URL to a file under the route's root and block `..` escapes with 403 (`feat: url to file path`)
- [ ] 24. Test: virtual hosts, prefixes, 405, redirect, traversal (`test: routing`)

## Phase 7: Static files and error pages

- [ ] 25. GET a file with the right type: 404 if missing, 403 if not readable (`feat: serve static files`)
- [ ] 26. Default index file for folders, directory listing when on, 403 when off (`feat: index and listing`)
- [ ] 27. Send big files in pieces through epoll instead of all at once (`perf: stream big files`)
- [ ] 28. Built-in pages for 400, 403, 404, 405, 413, 500 plus files in `www/errors/` (`feat: default error pages`)
- [ ] 29. Use custom error pages from the config, fall back to built-in, turn internal failures into 500 (`feat: custom error pages`)

## Phase 8: Uploads and DELETE

- [ ] 30. POST saves a raw body or each `multipart/form-data` file, with safe file names, answer 201 (`feat: uploads`)
- [ ] 31. Add `www/upload.html` to try uploads from the browser (`feat: upload form`)
- [ ] 32. DELETE removes a file: 204 on success, 404 / 403 otherwise (`feat: delete method`)
- [ ] 33. Test: raw upload, multipart upload, too big, delete (`test: upload and delete`)

## Phase 9: Cookies and sessions

- [ ] 34. Parse `Cookie` and add `Set-Cookie` to responses (`feat: cookies`)
- [ ] 35. Session store with random ids and expiry, plus a visit-counter demo page (`feat: sessions`)
- [ ] 36. Test: same cookie keeps the session, new client gets a new one (`test: sessions`)

## Phase 10: CGI (Python)

- [ ] 37. Pick the CGI by file extension and build its environment (`PATH_INFO`, `QUERY_STRING`, `REQUEST_METHOD`, `CONTENT_*` ...) (`feat: cgi setup`)
- [ ] 38. Fork, connect pipes, `chdir` into the script folder, exec with the script as first argument (`feat: run cgi`)
- [ ] 39. Make the pipes non-blocking in epoll: write the body then close stdin, read the output and split headers from body (`feat: cgi io through epoll`)
- [ ] 40. Kill slow scripts, answer 504/500, and `waitpid` every child (`feat: cgi timeout and cleanup`)
- [ ] 41. Add `hello.py`, `form.py` and a broken script, and test GET, POST, query string, broken and slow (`test: cgi`)

## Phase 11: Never crash, never hang

- [ ] 42. Time out silent clients, answer 408 to unfinished requests, cap header size and client count (`feat: timeouts and limits`)
- [ ] 43. Replace every `unwrap`, `expect`, `panic!` and risky slice, handle `EINTR`/`EAGAIN` everywhere (`fix: remove panics`)

## Phase 12: Testing like the auditor

- [ ] 44. `tests/http_test.rs` with real requests, compared against NGINX, and `tests/run_all.sh` to run it all (`test: http integration`)
- [ ] 45. `tests/stress.sh`: `siege -b` with availability >= 99.5%, valgrind and open-fd checks (`test: stress and leaks`)
- [ ] 46. Fix whatever the stress test found (`fix: stress test findings`)

## Phase 13: Bonus

- [ ] 47. Add a second CGI (PHP or shell) with an example script and a test (`feat: second cgi`)

## Phase 14: Documentation and cleanup

- [ ] 48. README: features, how to run, and the config file option by option (`docs: usage and config`)
- [ ] 49. README: how the event loop and CGI work, and how to run the tests (`docs: internals and tests`)
- [ ] 50. Run `cargo fmt` and `cargo clippy`, fix every warning (`style: fmt and clippy`)

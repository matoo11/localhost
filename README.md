# localhost

A small HTTP/1.1 server written in Rust. It runs in one process with one
thread, uses `epoll` for all I/O, serves static files, handles uploads,
cookies, sessions and CGI scripts.

## Run

```sh
cargo run --release -- config/server.conf
```

See `TASKS.md` for the build plan.

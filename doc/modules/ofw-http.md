# ofw-http

This page covers the wallet's HTTP/1.1 client in `wallet/crates/ofw-http`. The crate runs one
request per connection over any blocking `Read + Write` stream. It keeps Basic auth credentials out
of plain strings through `ofw-secret` and parses responses strictly within limits. It depends on
`ofw-codec` and `ofw-secret` and forbids unsafe code.

## Requests (`request.rs`)

- `Request::new` builds a request from a method, host and origin-form path, with no headers, no
  credentials and an empty body.
- `Request::basic_auth` accepts the user and password as byte slices (`&[u8]`, such as
  `Secret::as_bytes`). It joins `user:password` in a fixed-capacity `Secret` and encodes `Basic `
  and its base64 straight into a second `Secret` through `ofw_codec::base64::encode_into`. It then
  drops the temporary `Secret`, wiping `user:password` before `basic_auth` returns. A colon in the
  user gives `HttpError::InvalidRequest`, because the server splits the credentials at the first
  colon (RFC 7617). Bitcoin Core's `.cookie` file holds `__cookie__:` followed by the password. The
  caller splits the file at the first colon, passing the part before as the user and the part after
  as the password.
- The `Authorization` value lives in a private `Option<Secret>` field apart from
  `Request::headers`. A second call to `basic_auth` that succeeds drops the first value, which
  wipes the value. A call that fails leaves the first value in place. `basic_auth` never touches
  `Request::headers`, so a plain `Authorization` header there keeps the request refused.
- `Request` has no `Clone` and no getter for the credentials. It has no `Debug` either, because
  its path, host, headers and body may hold private data, such as the descriptors in an
  `importdescriptors` call. Two `compile_fail` doctests on `Request` guard the missing `Clone` and
  `Debug` traits.
- Before a byte reaches the stream, the request checks its method, path, host, plain headers and
  authorization value. It refuses `CONNECT`, a `TRACE` with a body or credentials, and line breaks
  or control bytes in headers. A horizontal tab is the one control byte allowed in a header value.
  It also refuses fragments (`#`) in the path and userinfo (`@`) or path marks (`/`, `?`, `#`) in
  the host. Client-owned headers (`Host`, `Content-Length`, `Connection`, `Transfer-Encoding` or
  `Authorization`) placed in `Request::headers` fail the check.
- `exchange` writes the start line and headers into a fixed-capacity `Secret` sized to the exact
  head length, and sends those bytes with `write_all`. Outside tests, only `Request::write_head`
  builds the head, and the head `Secret` doesn't outlive that call. On success and on failure,
  `write_head` wipes the head buffer before the client writes the body and before the client reads
  the response. A stream that buffers writes, such as `std::io::BufWriter`, keeps a copy of the
  head that `exchange` can't wipe. So the stream must pass each write straight through, or wipe
  its own buffer. A stream must also keep written bytes out of its errors, because nothing wipes a
  dropped error payload. A TLS stream must wipe its plaintext buffers too.
- One list of parts lays out the head, first to measure the head and then to fill the buffer.
  `Authorization` is the last field, after `Connection`. Only the line ends that close the head
  follow the credentials into the buffer.
- Nothing wipes the path, the host, the plain headers or the body, which are plain `String` or
  `Vec` fields. Only the credentials from `basic_auth` live in a `Secret`, so every other field
  must hold no secret.
- Requests always send `Connection: close` and never chunk a request body. `Content-Length` is sent
  when the body isn't empty or the method expects a body. An empty `GET`, `HEAD`, `DELETE`,
  `OPTIONS` or `TRACE` request omits `Content-Length`.

## Responses (`response.rs`, `body.rs`, `line.rs`, `field.rs`)

- `Limits` caps the header section (`max_header_bytes`, 64 KiB by default, plus at most 100 header
  fields per section). It also caps the body (`max_body_bytes`, 32 MiB by default, including
  chunk-size lines and chunk framing).
- The parser accepts HTTP/1.1 and HTTP/1.0 status lines, skips valid HTTP/1.1 interim 1xx responses
  without framing headers, and refuses 101 Switching Protocols.
- Any response with conflicting framing, such as both `Content-Length` and `Transfer-Encoding` or
  repeated `Content-Length` headers, fails with `HttpError::ConflictingLength`. Folded header
  lines, malformed lengths and forbidden framing headers on 1xx or 204 responses fail with
  `HttpError::BadHeader`. Non-chunked transfer codings also fail with `HttpError::BadHeader`,
  except on HTTP/1.1 `HEAD` and 304 responses, which carry no body.
- `HEAD`, 204 and 304 responses carry no body. Chunked responses ignore chunk extensions and drop
  trailers while counting trailers against the header budget. Unframed responses run to clean EOF
  and fail on stream errors.
- `Response`'s `Debug` shows the status, the header names and the body's length. Header values
  and the body may hold private data, such as the descriptors that `listdescriptors` gives, so
  `Debug` omits header values and the body.
- `Retry` retries `ErrorKind::Interrupted` on reads, writes and flushes.
- `HttpError::Io` keeps only the kind and the OS error code of a stream error. Converting a stream
  error drops any custom payload, so error text leaks no request or response bytes.

## Tests

- Unit tests in `wallet/crates/ofw-http/src/request.rs` check decimal length formatting and exact
  fixed-capacity sizing of the serialized head `Secret`.
  `head_secret_refuses_malformed_authorization` checks that a malformed authorization value fails
  with `HttpError::InvalidRequest`.
- Through `ofw_secret::watch`, unit tests in `request.rs` check that `basic_auth` wipes the joined
  credentials before returning and wipes a replaced `Authorization` value. They also check that
  `exchange` wipes the request head before writing the body, and that a failing head write still
  wipes the head.
- `wallet/crates/ofw-http/tests/exchange.rs` runs exchanges over an in-memory stream at 1-byte,
  7-byte and 1 MiB steps with injected interrupts. Auth and redaction tests cover RFC 7617 Basic
  auth, a split `.cookie` value, colons, plain headers, stripped stream errors and response
  `Debug`. `a_trace_request_with_credentials_is_refused` sets the method to `TRACE`, `trace` or
  `Trace` before or after `basic_auth` and checks that `exchange` refuses each request.
  `a_failed_read_drops_its_custom_payload_and_keeps_its_kind` and
  `a_read_unexpected_eof_with_a_payload_gives_unexpected_eof` check read-side stream errors.
  Protocol tests cover framing validation, interim responses, chunked framing budgets, memory caps
  and EOF handling. Tests that go through the `send` helper, and the explicit `STEPS` loops, run at
  every step size. Across those step sizes, `send` checks that responses match under `PartialEq`
  and errors share the same `Debug` text. Endless-stream, single-write and targeted error tests use
  a single step size.
- `compile_fail` doctests on `Request` fail `cargo test` if `Request` gains `Clone` or `Debug`.
- No test makes the allocator fail, so the `HttpError::InvalidRequest` branches for a failed
  allocation have no test.
- `wallet-tools/fuzz` holds the `http_response` fuzz target in a separate workspace. Run that
  target from `wallet-tools/fuzz` with `cargo +nightly fuzz run --fuzz-dir . http_response`.

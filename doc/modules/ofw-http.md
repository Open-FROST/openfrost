# ofw-http

This page covers the wallet's HTTP/1.1 client in `wallet/crates/ofw-http`. The crate runs one
request per connection over any blocking `Read + Write` stream, keeps Basic auth credentials out
of plain strings through `ofw-secret`, and parses responses strictly within limits. It depends on
`ofw-codec` and `ofw-secret` and forbids unsafe code.

## Requests (`request.rs`)

- `Request::new` builds a request from a method, host and origin-form path, with no headers, no
  credentials and an empty body.
- `Request::basic_auth` accepts the user and password as byte slices (`&[u8]`, such as
  `Secret::as_bytes`). It joins `user:password` in a fixed-capacity `Secret`, encodes `Basic `
  and its base64 straight into a second `Secret` through `ofw_codec::base64::encode_into`, and
  drops the temporary `Secret` so `user:password` is wiped before `basic_auth` returns. A colon in
  the user gives `HttpError::InvalidRequest`, because the server splits the credentials at the
  first colon (RFC 7617).
- The `Authorization` value lives in a private `Option<Secret>` field apart from
  `Request::headers`. A second call to `basic_auth` that succeeds drops the first value, which
  wipes the value. A call that fails leaves the first value in place. `basic_auth` never touches
  `Request::headers`, so a plain `Authorization` header there keeps the request refused.
- `Request` has no `Clone`, so callers can't copy a request's secret. It has no `Debug` either,
  because its path, headers and body may hold private data, such as the descriptors in an
  `importdescriptors` call. Two `compile_fail` doctests on `Request` keep `Clone` and `Debug` out.
- Before a byte reaches the stream, the request checks its method, path, host, plain headers and
  authorization value. It refuses `CONNECT`, a `TRACE` with a body, line breaks or control bytes in
  headers, fragments (`#`) in the path, userinfo (`@`) or path marks (`/`, `?`, `#`) in the host,
  and any client-owned header (`Host`, `Content-Length`, `Connection`, `Transfer-Encoding` or
  `Authorization`) placed in `Request::headers`.
- `exchange` writes the start line and headers into a fixed-capacity `Secret` sized to the exact
  head length, and sends those bytes with `write_all`. Outside tests, only `Request::write_head`
  builds the head, and the head `Secret` doesn't outlive that call. So the head buffer wipes
  before the body is written or the client waits on the server, on success and on failure. A stream that buffers writes, such as
  `std::io::BufWriter`, keeps a copy of the head that `exchange` can't wipe. So the stream must
  pass each write straight through, or wipe its own buffer. A TLS stream must wipe its plaintext
  buffers too.
- One list of parts lays out the head, first to measure the head and then to fill the buffer.
  `Authorization` is the last field, after `Connection`. Only the line ends that close the head
  follow the credentials into the buffer.
- The path, the plain headers and the body are a plain `String` or `Vec`, and nothing wipes them.
  So `basic_auth` is the one way a secret goes into a request, and a body must never carry a
  secret.
- Requests always send `Connection: close` and never chunk a request body. `Content-Length` is sent
  when the body isn't empty or the method expects a body, and omitted on an empty `GET`, `HEAD`,
  `DELETE`, `OPTIONS` or `TRACE` request.

## Responses (`response.rs`, `body.rs`, `line.rs`, `field.rs`)

- `Limits` caps the header section (`max_header_bytes`, 64 KiB by default, plus at most 100 header
  fields per section) and the body (`max_body_bytes`, 32 MiB by default, including chunk-size lines
  and chunk framing).
- The parser accepts HTTP/1.1 and HTTP/1.0 status lines, skips valid HTTP/1.1 interim 1xx responses
  without framing headers, and refuses 101 Switching Protocols.
- Any response with conflicting framing, such as both `Content-Length` and `Transfer-Encoding` or
  repeated `Content-Length` headers, fails with `HttpError::ConflictingLength`. Folded header
  lines, malformed lengths, non-chunked transfer codings and forbidden framing headers on 1xx or
  204 responses fail with `HttpError::BadHeader`.
- `HEAD`, 204 and 304 responses carry no body. Chunked responses ignore chunk extensions and drop
  trailers while counting trailers against the header budget. Unframed responses run to clean EOF
  and fail on stream errors.
- `Response`'s `Debug` shows the status, the header names and the body's length. Header values
  and the body may hold private data, such as the descriptors that `listdescriptors` gives, so
  `Debug` leaves them out.
- `Retry` retries `ErrorKind::Interrupted` on reads, writes and flushes.
- `HttpError::Io` keeps only the kind and the OS error code of a stream error. Converting a stream
  error drops any custom payload, so a failed write never leaks credentials or a body.

## Tests

- Unit tests in `wallet/crates/ofw-http/src/request.rs` check decimal length formatting and exact
  fixed-capacity sizing of the serialized head `Secret`.
- `wallet/crates/ofw-http/tests/exchange.rs` runs exchanges over an in-memory stream at 1-byte,
  7-byte and 1 MiB steps with injected interrupts. The tests cover RFC 7617 Basic auth (`Aladdin`
  and `open sesame`), the credentials as the head's last field, a colon refused in the user and
  allowed in the password, absence of credentials from plain headers, refusal of plain
  `Authorization` headers, stream errors stripped of custom payloads, a response's `Debug` without
  header values or body, framing validation, interim responses, chunked framing budgets, memory
  caps and EOF handling. Each response is read at every step size. The responses must be equal
  under `PartialEq`, and the errors must have equal `Debug` text.
- `compile_fail` doctests on `Request` fail the build if `Request` gains `Clone` or `Debug`.
- No test here sees the head `Secret` or the joined credentials wiped. Both are `Secret`s, whose
  wipe on drop `ofw-secret` tests. The head is dropped before `write_head` returns, and the
  joined credentials before `basic_auth` returns.
- `wallet-tools/fuzz` holds the `http_response` fuzz target, in a workspace of its own. Run that
  target from `wallet-tools/fuzz` with `cargo +nightly fuzz run --fuzz-dir . http_response`.

//! These tests run `exchange` against an in-memory stream, which records the request and serves a
//! canned response a few bytes at a time.

#![forbid(unsafe_code)]

use std::io::{self, Read, Write};

use ofw_http::{exchange, HttpError, Limits, Request, Response};
use ofw_secret::Secret;

/// The `send` helper and the `STEPS` loops run at each of these sizes, from one byte to a whole
/// buffer.
const STEPS: [usize; 3] = [1, 7, 1 << 20];

/// This is a stream that serves a canned response and records every byte the client writes.
struct Canned {
    response: Vec<u8>,
    served: usize,
    /// This is the most a single read or write moves, so the client crosses every boundary.
    step: usize,
    /// This byte follows the response forever when it's set, like a server that never stops.
    filler: Option<u8>,
    /// The stream fails with this error after the response, like a connection that breaks.
    failure: Option<io::ErrorKind>,
    /// The first read, write and flush each fail once as interrupted, like calls a signal cut
    /// short.
    read_interrupted: bool,
    write_interrupted: bool,
    flush_interrupted: bool,
    written: Vec<u8>,
}

impl Canned {
    fn new(response: &[u8], step: usize) -> Self {
        Self {
            response: response.to_vec(),
            served: 0,
            step,
            filler: None,
            failure: None,
            read_interrupted: false,
            write_interrupted: false,
            flush_interrupted: false,
            written: Vec::new(),
        }
    }
}

impl Read for Canned {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.read_interrupted {
            self.read_interrupted = true;
            return Err(io::ErrorKind::Interrupted.into());
        }
        let rest = &self.response[self.served..];
        let count = buf.len().min(self.step);
        if rest.is_empty() {
            return match (self.filler, self.failure) {
                (Some(filler), _) => {
                    buf[..count].fill(filler);
                    Ok(count)
                }
                (None, Some(kind)) => Err(kind.into()),
                (None, None) => Ok(0),
            };
        }
        let count = count.min(rest.len());
        buf[..count].copy_from_slice(&rest[..count]);
        self.served += count;
        Ok(count)
    }
}

impl Write for Canned {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !self.write_interrupted {
            self.write_interrupted = true;
            return Err(io::ErrorKind::Interrupted.into());
        }
        let count = buf.len().min(self.step);
        self.written.extend_from_slice(&buf[..count]);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.flush_interrupted {
            self.flush_interrupted = true;
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    }
}

fn get() -> Request {
    Request::new("GET", "example.com", "/")
}

/// This sends a request to a server that answers with `response`, at every read size, and
/// checks that every size gives the same answer.
fn send(request: &Request, response: &[u8], limits: Limits) -> Result<Response, HttpError> {
    let answers = STEPS.map(|step| exchange(&mut Canned::new(response, step), request, limits));
    let [first, rest @ ..] = &answers;
    for answer in rest {
        // A response's Debug leaves out its body, so whole responses compare with PartialEq.
        let agree = match (first, answer) {
            (Ok(first), Ok(answer)) => first == answer,
            (Err(first), Err(answer)) => format!("{first:?}") == format!("{answer:?}"),
            _ => false,
        };
        assert!(agree, "read sizes disagree");
    }
    let [answer, ..] = answers;
    answer
}

fn fetch(response: &[u8]) -> Result<Response, HttpError> {
    send(&get(), response, Limits::default())
}

fn fails(response: &[u8]) -> HttpError {
    match fetch(response) {
        Ok(answer) => panic!("{:?} gave {answer:?}", String::from_utf8_lossy(response)),
        Err(error) => error,
    }
}

fn body(response: &[u8]) -> Vec<u8> {
    fetch(response)
        .unwrap_or_else(|error| panic!("{:?} failed: {error:?}", String::from_utf8_lossy(response)))
        .body
}

fn small(max_header_bytes: usize, max_body_bytes: usize) -> Limits {
    Limits {
        max_header_bytes,
        max_body_bytes,
    }
}

/// This serves `head` and then the byte `filler` without end, and gives the client's answer.
fn endless(head: &[u8], filler: u8, limits: Limits) -> Result<Response, HttpError> {
    let mut stream = Canned::new(head, 4096);
    stream.filler = Some(filler);
    exchange(&mut stream, &get(), limits)
}

const CHUNKED: &[u8] = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
    5;name=value\r\nhello\r\nA ; ext\r\n, world!!!\r\n0;last\r\nX-Trailer: yes\r\n\r\n";

const LENGTH: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello";

#[test]
fn a_post_writes_the_exact_request_bytes() {
    let mut request = Request::new("POST", "127.0.0.1:18443", "/wallet/hot");
    request
        .headers
        .push(("Content-Type".into(), "application/json".into()));
    request.body = br#"{"id":1}"#.to_vec();
    request
        .basic_auth(b"user", b"pass")
        .expect("the user holds no colon");

    for step in STEPS {
        let mut stream = Canned::new(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n", step);
        exchange(&mut stream, &request, Limits::default()).expect("the exchange succeeds");
        assert_eq!(
            String::from_utf8(stream.written).expect("the request is UTF-8"),
            "POST /wallet/hot HTTP/1.1\r\n\
             Host: 127.0.0.1:18443\r\n\
             Content-Type: application/json\r\n\
             Content-Length: 8\r\n\
             Connection: close\r\n\
             Authorization: Basic dXNlcjpwYXNz\r\n\
             \r\n\
             {\"id\":1}"
        );
    }
}

#[test]
fn a_request_that_would_break_its_framing_is_refused() {
    let header = |name: &str, value: &str| {
        let mut request = get();
        request.headers.push((name.into(), value.into()));
        request
    };
    let with_path = |path: &str| {
        let mut request = get();
        request.path = path.into();
        request
    };
    let with_host = |host: &str| {
        let mut request = get();
        request.host = host.into();
        request
    };
    let with_method = |method: &'static str| {
        let mut request = get();
        request.method = method;
        request
    };
    let mut trace_body = Request::new("TRACE", "example.com", "/");
    trace_body.body = b"hi".to_vec();
    let refused = [
        header("X-A", "one\r\nX-B: two"),
        header("X-A", "one\ntwo"),
        header("X-A", "nul\0"),
        header("X A", "one"),
        header("", "one"),
        header("Content-Length", "0"),
        header("connection", "keep-alive"),
        header("HOST", "example.org"),
        header("Transfer-Encoding", "chunked"),
        header("Authorization", "Basic dXNlcjpwYXNz"),
        with_path("/a b"),
        with_path(""),
        with_path("/\r\n"),
        with_path("http://other-host:8332/"),
        with_path("wallet/hot"),
        with_path("*"),
        with_path("/wallet/a#b"),
        with_host(""),
        with_host("a\r\nX-B: two"),
        with_host("user@127.0.0.1:8332"),
        with_host("127.0.0.1/path"),
        with_host("127.0.0.1?q"),
        with_host("127.0.0.1#frag"),
        with_method("GET /"),
        with_method("CONNECT"),
        Request::new("CONNECT", "example.com", "node.example:8332"),
        trace_body,
        with_method(""),
    ];
    for request in refused {
        let mut stream = Canned::new(LENGTH, 1 << 20);
        let answer = exchange(&mut stream, &request, Limits::default());
        assert!(
            matches!(answer, Err(HttpError::InvalidRequest)),
            "{:?} {:?} {:?} gave {answer:?}",
            request.method,
            request.path,
            request.headers
        );
        assert!(stream.written.is_empty(), "a refused request wrote bytes");
    }
}

#[test]
fn a_content_length_body_decodes() {
    let answer = fetch(
        b"HTTP/1.1 201 Created\r\nContent-Type:  text/plain \t\r\nContent-Length: 5\r\n\r\nhello",
    );
    assert_eq!(
        answer.expect("the response is valid"),
        Response {
            status: 201,
            headers: vec![
                ("Content-Type".into(), "text/plain".into()),
                ("Content-Length".into(), "5".into()),
            ],
            body: b"hello".to_vec(),
        }
    );
}

#[test]
fn a_chunked_body_decodes_and_ignores_extensions() {
    let answer = fetch(CHUNKED).expect("the response is valid");
    assert_eq!(answer.body, b"hello, world!!!");
    assert_eq!(
        answer.headers,
        vec![("Transfer-Encoding".to_string(), "chunked".to_string())],
        "trailers don't join the headers"
    );
    assert_eq!(
        body(b"HTTP/1.1 200 OK\r\ntransfer-encoding: Chunked\r\n\r\n0\r\n\r\n"),
        b""
    );
}

#[test]
fn a_body_without_a_length_runs_to_the_end_of_the_stream() {
    assert_eq!(body(b"HTTP/1.1 200 OK\r\n\r\nall of it"), b"all of it");
    assert_eq!(body(b"HTTP/1.0 200 OK\r\n\r\n"), b"");
}

#[test]
fn responses_without_a_body_ignore_their_length() {
    let head = Request::new("HEAD", "example.com", "/");
    let answer = send(
        &head,
        LENGTH.strip_suffix(b"hello").unwrap(),
        Limits::default(),
    );
    assert_eq!(answer.expect("the response is valid").body, b"");
    let conflict =
        b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nTransfer-Encoding: chunked\r\n\r\n";
    let error = fails(conflict);
    assert!(matches!(error, HttpError::ConflictingLength), "{error:?}");
    // A response without a body may name the codings a GET would have used.
    let codings = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip, chunked\r\n\r\n";
    let answer = send(&head, codings, Limits::default());
    assert_eq!(answer.expect("the response is valid").body, b"");
    assert_eq!(
        body(b"HTTP/1.1 304 Not Modified\r\nTransfer-Encoding: gzip\r\n\r\n"),
        b""
    );
    assert_eq!(body(b"HTTP/1.1 204 No Content\r\n\r\nextra"), b"");
    assert_eq!(
        body(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n"),
        b""
    );
    for bad_204 in [
        &b"HTTP/1.1 204 No Content\r\nTransfer-Encoding: chunked\r\n\r\n"[..],
        b"HTTP/1.1 204 No Content\r\nTransfer-Encoding: gzip\r\n\r\n",
        b"HTTP/1.1 204 No Content\r\nContent-Length: 5\r\n\r\n",
        b"HTTP/1.0 204 No Content\r\nContent-Length: 5\r\n\r\n",
    ] {
        let error = fails(bad_204);
        assert!(matches!(error, HttpError::BadHeader), "{error:?}");
    }
    let head_204 = send(
        &head,
        b"HTTP/1.1 204 No Content\r\nContent-Length: 5\r\n\r\n",
        Limits::default(),
    );
    assert!(
        matches!(head_204, Err(HttpError::BadHeader)),
        "{head_204:?}"
    );
    assert_eq!(
        body(b"HTTP/1.1 304 Not Modified\r\nContent-Length: 9\r\n\r\n"),
        b""
    );
}

#[test]
fn interim_responses_are_skipped() {
    let answer = fetch(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early Hints\r\nLink: </a>\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    let answer = answer.expect("the response is valid");
    assert_eq!((answer.status, answer.body), (200, b"ok".to_vec()));
}

#[test]
fn bad_interim_responses_are_refused() {
    let ok = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
    for bad_status in [
        &b"HTTP/1.0 100 Continue\r\n\r\n"[..],
        b"HTTP/1.0 100 Continue\r\nContent-Length: 43\r\n\r\n",
        b"HTTP/1.0 103 Early Hints\r\n\r\n",
    ] {
        let error = fails(&[bad_status, ok].concat());
        assert!(matches!(error, HttpError::BadStatusLine), "{error:?}");
    }
    for conflict in [
        &b"HTTP/1.1 100 Continue\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n"[..],
        b"HTTP/1.1 100 Continue\r\nContent-Length: 0\r\nContent-Length: 0\r\n\r\n",
    ] {
        let error = fails(&[conflict, ok].concat());
        assert!(matches!(error, HttpError::ConflictingLength), "{error:?}");
    }
    for bad_header in [
        &b"HTTP/1.1 100 Continue\r\nContent-Length: 0\r\n\r\n"[..],
        b"HTTP/1.1 100 Continue\r\nContent-Length: 5\r\n\r\n",
        b"HTTP/1.1 100 Continue\r\nContent-Length: garbage\r\n\r\n",
        b"HTTP/1.1 100 Continue\r\nTransfer-Encoding: chunked\r\n\r\n",
    ] {
        let error = fails(&[bad_header, ok].concat());
        assert!(matches!(error, HttpError::BadHeader), "{error:?}");
    }
}

#[test]
fn both_lengths_together_conflict() {
    for response in [
        &b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n"[..],
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 5\r\n\r\nhello",
        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Length: 5\r\n\r\nhello",
        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\ncontent-length: 6\r\n\r\nhello!",
    ] {
        let error = fails(response);
        assert!(matches!(error, HttpError::ConflictingLength), "{error:?}");
    }
}

#[test]
fn a_length_that_isnt_a_plain_number_is_a_bad_header() {
    for length in [
        "99999999999999999999",
        "18446744073709551616",
        "+5",
        "-1",
        "",
        "5 5",
        "5, 5",
        "0x5",
    ] {
        let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\nhello");
        let error = fails(response.as_bytes());
        assert!(
            matches!(error, HttpError::BadHeader),
            "{length:?} gave {error:?}"
        );
    }
}

#[test]
fn folded_headers_are_bad() {
    for response in [
        &b"HTTP/1.1 200 OK\r\nX-A: one\r\n two\r\nContent-Length: 0\r\n\r\n"[..],
        b"HTTP/1.1 200 OK\r\nX-A: one\r\n\ttwo\r\nContent-Length: 0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\n Content-Length: 0\r\n\r\n",
    ] {
        let error = fails(response);
        assert!(matches!(error, HttpError::BadHeader), "{error:?}");
    }
}

#[test]
fn malformed_headers_are_bad() {
    for line in [
        &b"Content-Length : 0"[..],
        b"X-A",
        b": empty name",
        b"X A: space in the name",
        b"X-A: nul \0 inside",
        b"X-A: bare \r inside",
        b"X-A: delete \x7f inside",
        b"X-A: not \xff UTF-8",
        b"X-A: bare LF\nX-B: two",
    ] {
        let response = [
            b"HTTP/1.1 200 OK\r\n",
            line,
            b"\r\nContent-Length: 0\r\n\r\n",
        ]
        .concat();
        let error = fails(&response);
        assert!(
            matches!(error, HttpError::BadHeader),
            "{:?} gave {error:?}",
            String::from_utf8_lossy(line)
        );
    }
}

#[test]
fn an_unknown_transfer_coding_is_a_bad_header() {
    for codings in [
        &b"Transfer-Encoding: gzip"[..],
        b"Transfer-Encoding: gzip, chunked",
        b"Transfer-Encoding: chunked, chunked",
        b"Transfer-Encoding: chunked\r\nTransfer-Encoding: chunked",
        b"Transfer-Encoding: ",
    ] {
        let response = [b"HTTP/1.1 200 OK\r\n", codings, b"\r\n\r\n0\r\n\r\n"].concat();
        let error = fails(&response);
        assert!(matches!(error, HttpError::BadHeader), "{error:?}");
    }
    let old = fails(b"HTTP/1.0 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n");
    assert!(matches!(old, HttpError::BadHeader), "HTTP/1.0 gave {old:?}");
}

#[test]
fn bad_status_lines_are_refused() {
    for line in [
        &b"HTTP/2 200 OK"[..],
        b"HTTP/1.2 200 OK",
        b"http/1.1 200 OK",
        b"ICY 200 OK",
        b"HTTP/1.1 20 OK",
        b"HTTP/1.1 2000 OK",
        b"HTTP/1.1  200 OK",
        b"HTTP/1.1 600 Six",
        b"HTTP/1.1 099 Low",
        b"HTTP/1.1 2x0 OK",
        b"HTTP/1.1 200OK",
        b"HTTP/1.1 200 nul \0",
        b"HTTP/1.1 200 OK\r",
        b"HTTP/1.1 200 OK\nContent-Length: 0\n",
        b"",
    ] {
        let response = [line, b"\r\nContent-Length: 0\r\n\r\n"].concat();
        let error = fails(&response);
        assert!(
            matches!(error, HttpError::BadStatusLine),
            "{:?} gave {error:?}",
            String::from_utf8_lossy(line)
        );
    }
}

#[test]
fn a_status_line_needs_no_reason() {
    for line in [
        &b"HTTP/1.1 200"[..],
        b"HTTP/1.1 200 ",
        b"HTTP/1.0 404 Not Found",
    ] {
        let response = [line, b"\r\nContent-Length: 0\r\n\r\n"].concat();
        assert!(
            fetch(&response).is_ok(),
            "{:?}",
            String::from_utf8_lossy(line)
        );
    }
}

#[test]
fn eof_mid_chunk_is_an_unexpected_eof() {
    let error = fails(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhel");
    assert!(matches!(error, HttpError::UnexpectedEof), "{error:?}");
}

#[test]
fn every_response_cut_short_is_an_unexpected_eof() {
    for response in [CHUNKED, LENGTH] {
        for end in 0..response.len() {
            let error = fails(&response[..end]);
            assert!(
                matches!(error, HttpError::UnexpectedEof),
                "{:?} gave {error:?}",
                String::from_utf8_lossy(&response[..end])
            );
        }
    }
}

#[test]
fn bad_chunks_are_refused() {
    for chunks in [
        &b"zz\r\n"[..],
        b"\r\n",
        b" 5\r\nhello\r\n0\r\n\r\n",
        b"+5\r\nhello\r\n0\r\n\r\n",
        b"10000000000000000\r\n",
        b"5\r\nhello!\r\n0\r\n\r\n",
        b"5\r\nhelloXY0\r\n\r\n",
        b"5\r\nhello\n0\r\n\r\n",
        b"5\nhello\r\n0\r\n\r\n",
        b"5;\0\r\nhello\r\n0\r\n\r\n",
        b"5 x\r\nhello\r\n0\r\n\r\n",
    ] {
        let response = [
            &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n"[..],
            chunks,
        ]
        .concat();
        let error = fails(&response);
        assert!(
            matches!(error, HttpError::BadChunk),
            "{:?} gave {error:?}",
            String::from_utf8_lossy(chunks)
        );
    }
}

#[test]
fn a_70_kib_header_is_too_large() {
    let response = format!(
        "HTTP/1.1 200 OK\r\nX-Big: {}\r\nContent-Length: 0\r\n\r\n",
        "a".repeat(70 * 1024)
    );
    let error = fails(response.as_bytes());
    assert!(matches!(error, HttpError::HeaderTooLarge), "{error:?}");
}

#[test]
fn the_header_limit_covers_the_whole_header_section() {
    let response = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
    let exact = send(&get(), response, small(response.len(), 0));
    assert!(exact.is_ok(), "{exact:?}");

    let over = send(&get(), response, small(response.len() - 1, 0));
    assert!(matches!(over, Err(HttpError::HeaderTooLarge)), "{over:?}");

    let trailers = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nX-T: 1\r\n\r\n";
    // The last chunk's line takes three bytes of the body limit.
    let over = send(&get(), trailers, small(48, 3));
    assert!(matches!(over, Err(HttpError::HeaderTooLarge)), "{over:?}");
}

#[test]
fn a_header_that_never_ends_stops_at_the_limit() {
    let answer = endless(b"HTTP/1.1 200 OK\r\nX-A: ", b'a', Limits::default());
    assert!(
        matches!(answer, Err(HttpError::HeaderTooLarge)),
        "{answer:?}"
    );
}

#[test]
fn bodies_over_the_limit_are_refused() {
    // The chunked body's framing counts toward the limit, so its five bytes take 18.
    let cases: [(&[u8], &[u8], usize); 3] = [
        (b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello", b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nhello!", 5),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhe\r\n3\r\nllo\r\n0\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhe\r\n4\r\nllo!\r\n0\r\n\r\n",
            18,
        ),
        (b"HTTP/1.1 200 OK\r\n\r\nhello", b"HTTP/1.1 200 OK\r\n\r\nhello!", 5),
    ];
    for (fits, over, limit) in cases {
        let answer = send(&get(), fits, small(1024, limit));
        assert_eq!(answer.expect("the body fits").body, b"hello");
        let answer = send(&get(), over, small(1024, limit));
        assert!(matches!(answer, Err(HttpError::BodyTooLarge)), "{answer:?}");
    }
}

#[test]
fn a_huge_length_is_refused_before_any_body_arrives() {
    let error = fails(b"HTTP/1.1 200 OK\r\nContent-Length: 18446744073709551615\r\n\r\n");
    assert!(matches!(error, HttpError::BodyTooLarge), "{error:?}");
    let error = fails(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\n");
    assert!(matches!(error, HttpError::BodyTooLarge), "{error:?}");
    // The size line takes three of the ten bytes, so eight bytes of data can't fit.
    let chunk = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n8\r\n";
    let answer = send(&get(), chunk, small(1024, 10));
    assert!(matches!(answer, Err(HttpError::BodyTooLarge)), "{answer:?}");
}

#[test]
fn a_body_that_never_ends_stops_at_the_limit() {
    let answer = endless(b"HTTP/1.1 200 OK\r\n\r\n", b'a', small(1024, 100_000));
    assert!(matches!(answer, Err(HttpError::BodyTooLarge)), "{answer:?}");
}

#[test]
fn a_body_never_takes_more_memory_than_its_limit() {
    let limits = small(1024, 100_000);
    let mut chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
    for _ in 0..70 {
        chunked.extend_from_slice(b"3e8\r\n");
        chunked.extend_from_slice(&[b'a'; 1000]);
        chunked.extend_from_slice(b"\r\n");
    }
    chunked.extend_from_slice(b"0\r\n\r\n");
    for response in [
        [&b"HTTP/1.1 200 OK\r\n\r\n"[..], &[b'a'; 70_000]].concat(),
        [
            &b"HTTP/1.1 200 OK\r\nContent-Length: 100000\r\n\r\n"[..],
            &[b'a'; 100_000],
        ]
        .concat(),
        chunked,
    ] {
        for step in STEPS {
            let mut stream = Canned::new(&response, step);
            let body = exchange(&mut stream, &get(), limits)
                .expect("the body fits")
                .body;
            assert!(
                body.capacity() <= limits.max_body_bytes,
                "step {step} took {} bytes",
                body.capacity()
            );
        }
    }
}

#[test]
fn a_body_ends_where_its_framing_says() {
    assert_eq!(body(&[LENGTH, b"JUNK"].concat()), b"hello");
    assert_eq!(body(&[CHUNKED, b"JUNK"].concat()), b"hello, world!!!");

    // A stream that times out right after the framed end fails if the client reads one byte past
    // the boundary.
    let head = Request::new("HEAD", "example.com", "/");
    let cases: [(&Request, &[u8], &[u8]); 5] = [
        (&get(), LENGTH, b"hello"),
        (&get(), CHUNKED, b"hello, world!!!"),
        (&head, LENGTH.strip_suffix(b"hello").unwrap(), b""),
        (&get(), b"HTTP/1.1 204 No Content\r\n\r\n", b""),
        (
            &get(),
            b"HTTP/1.1 304 Not Modified\r\nContent-Length: 9\r\n\r\n",
            b"",
        ),
    ];
    for (request, response, expected) in cases {
        let mut stream = Canned::new(response, 1);
        stream.failure = Some(io::ErrorKind::TimedOut);
        let answer = exchange(&mut stream, request, Limits::default()).expect("stops at the end");
        assert_eq!(answer.body, expected);
        assert_eq!(stream.served, response.len());
    }
}

#[test]
fn a_101_response_is_refused() {
    let error = fails(
        b"HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n\
          HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
    );
    assert!(matches!(error, HttpError::BadStatusLine), "{error:?}");
}

#[test]
fn a_broken_stream_never_ends_a_body_cleanly() {
    let response = b"HTTP/1.1 200 OK\r\n\r\npartial";
    let cases = [
        (io::ErrorKind::UnexpectedEof, None),
        (
            io::ErrorKind::ConnectionReset,
            Some(io::ErrorKind::ConnectionReset),
        ),
        (io::ErrorKind::TimedOut, Some(io::ErrorKind::TimedOut)),
    ];
    for (failure, expected) in cases {
        let mut stream = Canned::new(response, 4);
        stream.failure = Some(failure);
        let answer = exchange(&mut stream, &get(), Limits::default());
        let kind = match &answer {
            Err(HttpError::UnexpectedEof) => None,
            Err(HttpError::Io(error)) => Some(error.kind()),
            _ => panic!("{failure:?} gave {answer:?}"),
        };
        assert_eq!(kind, expected, "{failure:?} gave {answer:?}");
    }
}

#[test]
fn a_header_section_holds_at_most_100_fields() {
    let section = |count: usize| "X-A: 1\r\n".repeat(count);
    let head = |count: usize| {
        format!(
            "HTTP/1.1 200 OK\r\n{}Content-Length: 0\r\n\r\n",
            section(count)
        )
    };
    assert!(fetch(head(99).as_bytes()).is_ok());
    let error = fails(head(100).as_bytes());
    assert!(matches!(error, HttpError::HeaderTooLarge), "{error:?}");

    let trailers = |count: usize| {
        format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n{}\r\n",
            section(count)
        )
    };
    assert!(fetch(trailers(100).as_bytes()).is_ok());
    let error = fails(trailers(101).as_bytes());
    assert!(matches!(error, HttpError::HeaderTooLarge), "{error:?}");
}

#[test]
fn a_chunk_size_line_holds_at_most_4096_bytes() {
    let line = |length: usize| {
        let extension = "x".repeat(length - "1;\r\n".len());
        format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1;{extension}\r\na\r\n0\r\n\r\n"
        )
    };
    assert_eq!(body(line(4096).as_bytes()), b"a");
    let error = fails(line(4097).as_bytes());
    assert!(matches!(error, HttpError::BadChunk), "{error:?}");

    let answer = endless(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1;",
        b'x',
        Limits::default(),
    );
    assert!(matches!(answer, Err(HttpError::BadChunk)), "{answer:?}");
}

#[test]
fn a_failed_write_is_an_io_error() {
    struct Closed;
    impl Read for Closed {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Ok(0)
        }
    }
    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let answer = exchange(&mut Closed, &get(), Limits::default());
    assert!(
        matches!(&answer, Err(HttpError::Io(error)) if error.kind() == io::ErrorKind::BrokenPipe),
        "{answer:?}"
    );
}

#[test]
fn chunk_framing_counts_toward_the_body_limit() {
    let head = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
    for chunk in ["1\r\na\r\n", "1;xxxxxxxxxx\r\na\r\n", "00000001\r\na\r\n"] {
        let chunks = format!("{}0\r\n", chunk.repeat(10));
        let response = format!("{head}{chunks}\r\n");
        let fits = send(&get(), response.as_bytes(), small(1024, chunks.len()));
        assert_eq!(fits.expect("the chunks fit").body, b"aaaaaaaaaa");
        let over = send(&get(), response.as_bytes(), small(1024, chunks.len() - 1));
        assert!(matches!(over, Err(HttpError::BodyTooLarge)), "{over:?}");
    }
}

#[test]
fn chunk_size_lines_and_payloads_stop_at_the_body_limit() {
    let head = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";

    // A chunk-size line past max_body_bytes fails as too large without waiting for LF.
    let long_unterminated = [head.as_slice(), b"1;xxxxxxxxxxxxxxx"].concat();
    let answer = send(&get(), &long_unterminated, small(1024, 10));
    assert!(matches!(answer, Err(HttpError::BodyTooLarge)), "{answer:?}");
    for step in STEPS {
        let mut stream = Canned::new(&long_unterminated, step);
        stream.failure = Some(io::ErrorKind::TimedOut);
        let answer = exchange(&mut stream, &get(), small(1024, 10));
        assert!(matches!(answer, Err(HttpError::BodyTooLarge)), "{answer:?}");
    }

    // When the remaining body budget is at most 4096 bytes, an overlong line fails as too large
    // rather than as a bad chunk.
    let line_4097 = format!("1;{}\r\na\r\n0\r\n\r\n", "x".repeat(4097 - "1;\r\n".len()));
    let response_4097 = [head.as_slice(), line_4097.as_bytes()].concat();
    let answer = send(&get(), &response_4097, small(1024, 10));
    assert!(matches!(answer, Err(HttpError::BodyTooLarge)), "{answer:?}");
    let answer = send(&get(), &response_4097, small(1024, 4096));
    assert!(matches!(answer, Err(HttpError::BodyTooLarge)), "{answer:?}");
    let answer = send(&get(), &response_4097, small(1024, 4097));
    assert!(matches!(answer, Err(HttpError::BadChunk)), "{answer:?}");
    let answer = endless(&[head.as_slice(), b"1;"].concat(), b'x', small(1024, 10));
    assert!(matches!(answer, Err(HttpError::BodyTooLarge)), "{answer:?}");

    // A chunk whose data plus trailing CRLF and final `0\r\n` can't fit fails before any payload
    // byte is read.
    for size_line in [&b"7\r\n"[..], b"3\r\n"] {
        let response = [head.as_slice(), size_line].concat();
        let answer = send(&get(), &response, small(1024, 10));
        assert!(matches!(answer, Err(HttpError::BodyTooLarge)), "{answer:?}");
        let mut stream = Canned::new(&response, 1);
        stream.failure = Some(io::ErrorKind::TimedOut);
        let answer = exchange(&mut stream, &get(), small(1024, 10));
        assert!(matches!(answer, Err(HttpError::BodyTooLarge)), "{answer:?}");
    }

    // Two data bytes plus framing (`2\r\nab\r\n0\r\n`) take ten bytes exactly.
    let fits = [head.as_slice(), b"2\r\nab\r\n0\r\n\r\n"].concat();
    assert_eq!(
        send(&get(), &fits, small(1024, 10))
            .expect("the chunk fits")
            .body,
        b"ab"
    );
    let over = send(&get(), &fits, small(1024, 9));
    assert!(matches!(over, Err(HttpError::BodyTooLarge)), "{over:?}");

    // Even an empty chunked body takes three bytes for `0\r\n`, so a smaller limit fails up front.
    let mut stream = Canned::new(head, 1);
    stream.failure = Some(io::ErrorKind::TimedOut);
    let answer = exchange(&mut stream, &get(), small(1024, 2));
    assert!(matches!(answer, Err(HttpError::BodyTooLarge)), "{answer:?}");
}

#[test]
fn bodyless_methods_omit_content_length_when_empty() {
    let ok = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
    let empty_cases = [
        ("GET", "/rest/chaininfo.json"),
        ("HEAD", "/"),
        ("DELETE", "/item/1"),
        ("OPTIONS", "/"),
        ("OPTIONS", "*"),
        ("TRACE", "/"),
    ];
    for (method, path) in empty_cases {
        let request = Request::new(method, "[::1]:8332", path);
        let mut stream = Canned::new(ok, 1 << 20);
        exchange(&mut stream, &request, Limits::default()).expect("the exchange succeeds");
        assert_eq!(
            String::from_utf8(stream.written).expect("the request is UTF-8"),
            format!(
                "{method} {path} HTTP/1.1\r\n\
                 Host: [::1]:8332\r\n\
                 Connection: close\r\n\
                 \r\n"
            )
        );
    }

    for method in ["POST", "PUT", "PATCH"] {
        let request = Request::new(method, "example.com", "/");
        let mut stream = Canned::new(ok, 1 << 20);
        exchange(&mut stream, &request, Limits::default()).expect("the exchange succeeds");
        assert_eq!(
            String::from_utf8(stream.written).expect("the request is UTF-8"),
            format!(
                "{method} / HTTP/1.1\r\n\
                 Host: example.com\r\n\
                 Content-Length: 0\r\n\
                 Connection: close\r\n\
                 \r\n"
            )
        );
    }

    let mut request = Request::new("DELETE", "example.com", "/");
    request.body = b"hi".to_vec();
    let mut stream = Canned::new(ok, 1 << 20);
    exchange(&mut stream, &request, Limits::default()).expect("the exchange succeeds");
    assert_eq!(
        String::from_utf8(stream.written).expect("the request is UTF-8"),
        "DELETE / HTTP/1.1\r\n\
         Host: example.com\r\n\
         Content-Length: 2\r\n\
         Connection: close\r\n\
         \r\n\
         hi"
    );
}

#[test]
fn valid_utf8_field_values_and_extensions_are_accepted() {
    // `Ā` encodes as `0xC4 0x80`, exercising the `0x80` lower bound of obs-text.
    let text = "Ā";
    assert_eq!(text.as_bytes(), [0xc4, 0x80]);
    let mut request = get();
    request.headers.push(("X-Note".into(), text.into()));
    let response = format!(
        "HTTP/1.1 200 {text}\r\n\
         X-Note: {text}\r\n\
         Transfer-Encoding: chunked\r\n\
         \r\n\
         1;ext={text}\r\na\r\n0\r\n\r\n"
    );
    let mut stream = Canned::new(response.as_bytes(), 3);
    let answer = exchange(&mut stream, &request, Limits::default()).expect("valid UTF-8 passes");
    assert!(
        String::from_utf8(stream.written)
            .expect("the request is UTF-8")
            .contains(&format!("X-Note: {text}\r\n")),
        "the request header was written"
    );
    assert_eq!(answer.status, 200);
    assert_eq!(answer.body, b"a");
    assert_eq!(
        answer.headers,
        vec![
            ("X-Note".into(), text.into()),
            ("Transfer-Encoding".into(), "chunked".into()),
        ]
    );
}

#[test]
fn interrupted_writes_and_flushes_are_retried() {
    struct Flaky {
        write_interrupts: usize,
        flush_interrupts: usize,
        flushed: bool,
        written: Vec<u8>,
        response: &'static [u8],
        served: usize,
    }
    impl Read for Flaky {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let rest = &self.response[self.served..];
            let count = rest.len().min(buf.len());
            buf[..count].copy_from_slice(&rest[..count]);
            self.served += count;
            Ok(count)
        }
    }
    impl Write for Flaky {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.write_interrupts > 0 {
                self.write_interrupts -= 1;
                return Err(io::ErrorKind::Interrupted.into());
            }
            self.written.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            if self.flush_interrupts > 0 {
                self.flush_interrupts -= 1;
                return Err(io::ErrorKind::Interrupted.into());
            }
            self.flushed = true;
            Ok(())
        }
    }

    let mut stream = Flaky {
        write_interrupts: 3,
        flush_interrupts: 3,
        flushed: false,
        written: Vec::new(),
        response: LENGTH,
        served: 0,
    };
    let answer = exchange(&mut stream, &get(), Limits::default()).expect("retries succeed");
    assert!(stream.flushed);
    assert_eq!(answer.body, b"hello");
    assert!(!stream.written.is_empty());
}

#[test]
fn basic_auth_matches_rfc_7617_and_stays_out_of_plain_headers() {
    let user = Secret::from_bytes(b"Aladdin");
    let password = Secret::from_bytes(b"open sesame");

    let mut request = Request::new("POST", "127.0.0.1:8332", "/");
    request
        .headers
        .push(("Content-Type".into(), "application/json".into()));
    request
        .basic_auth(user.as_bytes(), password.as_bytes())
        .expect("the user holds no colon");

    // Plain headers never carry the credentials.
    assert_eq!(
        request.headers,
        vec![("Content-Type".into(), "application/json".into())]
    );

    // The wire request carries RFC 7617 section 2's exact Authorization header value, as the
    // head's last field.
    for step in STEPS {
        let mut stream = Canned::new(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n", step);
        exchange(&mut stream, &request, Limits::default()).expect("the exchange succeeds");
        let sent = String::from_utf8(stream.written).expect("the request is UTF-8");
        assert!(
            sent.ends_with("\r\nAuthorization: Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==\r\n\r\n"),
            "sent request was {sent:?}"
        );
    }
}

#[test]
fn a_response_debug_leaves_out_header_values_and_the_body() {
    let answer = fetch(
        b"HTTP/1.1 200 OK\r\nX-Label: cold-storage\r\nContent-Length: 19\r\n\r\ntr(xpub-descriptor)",
    )
    .expect("the response is valid");
    assert_eq!(answer.body, b"tr(xpub-descriptor)");
    assert_eq!(
        format!("{answer:?}"),
        r#"Response { status: 200, header_names: ["X-Label", "Content-Length"], body_len: 19 }"#
    );
    assert_eq!(
        format!("{answer:#?}"),
        "Response {\n    status: 200,\n    header_names: [\n        \"X-Label\",\n        \
         \"Content-Length\",\n    ],\n    body_len: 19,\n}"
    );
}

#[test]
fn basic_auth_takes_empty_credentials_and_replaces_earlier_ones() {
    let mut request = get();
    request
        .basic_auth(b"someone", b"else")
        .expect("the user holds no colon");
    request
        .basic_auth(b"", b"")
        .expect("an empty user is valid");
    let mut stream = Canned::new(LENGTH, 1 << 20);
    exchange(&mut stream, &request, Limits::default()).expect("the exchange succeeds");
    let sent = String::from_utf8(stream.written).expect("the request is UTF-8");
    assert!(
        sent.ends_with("\r\nConnection: close\r\nAuthorization: Basic Og==\r\n\r\n"),
        "sent request was {sent:?}"
    );
}

#[test]
fn a_colon_in_the_basic_auth_user_is_refused() {
    let mut request = get();
    request
        .basic_auth(b"Aladdin", b"open sesame")
        .expect("the user holds no colon");
    let answer = request.basic_auth(b"Aladdin:open", b"sesame");
    assert!(
        matches!(answer, Err(HttpError::InvalidRequest)),
        "a colon in the user gave {answer:?}"
    );

    // The refused call leaves the earlier credentials in place.
    let mut stream = Canned::new(LENGTH, 1 << 20);
    exchange(&mut stream, &request, Limits::default()).expect("the exchange succeeds");
    let sent = String::from_utf8(stream.written).expect("the request is UTF-8");
    assert!(
        sent.ends_with("\r\nAuthorization: Basic QWxhZGRpbjpvcGVuIHNlc2FtZQ==\r\n\r\n"),
        "sent request was {sent:?}"
    );

    // A request with no earlier credentials goes out with none.
    let mut fresh = get();
    let answer = fresh.basic_auth(b"a:b", b"c");
    assert!(matches!(answer, Err(HttpError::InvalidRequest)));
    let mut stream = Canned::new(LENGTH, 1 << 20);
    exchange(&mut stream, &fresh, Limits::default()).expect("the exchange succeeds");
    let sent = String::from_utf8(stream.written).expect("the request is UTF-8");
    assert!(!sent.contains("Authorization"), "sent request was {sent:?}");
}

#[test]
fn a_colon_in_the_basic_auth_password_is_kept() {
    let mut request = get();
    request
        .basic_auth(b"Aladdin", b"open:sesame")
        .expect("a password may hold a colon");
    let mut stream = Canned::new(LENGTH, 1 << 20);
    exchange(&mut stream, &request, Limits::default()).expect("the exchange succeeds");
    let sent = String::from_utf8(stream.written).expect("the request is UTF-8");
    assert!(
        sent.ends_with("\r\nAuthorization: Basic QWxhZGRpbjpvcGVuOnNlc2FtZQ==\r\n\r\n"),
        "sent request was {sent:?}"
    );
}

#[test]
fn a_plain_authorization_header_is_refused() {
    let mut plain = get();
    plain
        .headers
        .push(("Authorization".into(), "Basic dXNlcjpwYXNz".into()));

    // basic_auth doesn't remove a plain Authorization header, so the request stays refused.
    let mut before = get();
    before
        .headers
        .push(("authorization".into(), "Basic dXNlcjpwYXNz".into()));
    before
        .basic_auth(b"Aladdin", b"open sesame")
        .expect("the user holds no colon");

    let mut after = get();
    after
        .basic_auth(b"Aladdin", b"open sesame")
        .expect("the user holds no colon");
    after
        .headers
        .push(("authorization".into(), "Basic dXNlcjpwYXNz".into()));

    for request in [plain, before, after] {
        let mut stream = Canned::new(LENGTH, 1 << 20);
        let answer = exchange(&mut stream, &request, Limits::default());
        assert!(
            matches!(answer, Err(HttpError::InvalidRequest)),
            "plain Authorization header gave {answer:?}"
        );
        assert!(stream.written.is_empty(), "a refused request wrote bytes");
    }
}

/// This stream fails on one chosen write by echoing the given bytes into a custom error.
struct EchoingFail {
    fail_on_call: usize,
    calls: usize,
    kind: io::ErrorKind,
}

impl Read for EchoingFail {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Ok(0)
    }
}

impl Write for EchoingFail {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let call = self.calls;
        self.calls += 1;
        if call == self.fail_on_call {
            return Err(io::Error::new(
                self.kind,
                String::from_utf8_lossy(buf).into_owned(),
            ));
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// This stream fails on write with a fixed OS error code.
struct RawOsFail(i32);

impl Read for RawOsFail {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Ok(0)
    }
}

impl Write for RawOsFail {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::from_raw_os_error(self.0))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// This stream serves a response prefix, then fails the next read by echoing those bytes into a
/// custom error.
struct EchoingReadFail {
    prefix: &'static [u8],
    served: usize,
    kind: io::ErrorKind,
}

impl Read for EchoingReadFail {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let rest = &self.prefix[self.served..];
        if !rest.is_empty() {
            let count = rest.len().min(buf.len());
            buf[..count].copy_from_slice(&rest[..count]);
            self.served += count;
            return Ok(count);
        }
        Err(io::Error::new(
            self.kind,
            String::from_utf8_lossy(self.prefix).into_owned(),
        ))
    }
}

impl Write for EchoingReadFail {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// This checks that `HttpError::Io` keeps `expected_kind`, drops any payload and leaks no
/// forbidden text.
fn assert_stripped_io_error(
    answer: Result<Response, HttpError>,
    expected_kind: io::ErrorKind,
    forbidden: &[&str],
) {
    let Err(error) = answer else {
        panic!("expected an IO error, got {answer:?}");
    };
    let HttpError::Io(io_error) = &error else {
        panic!("expected HttpError::Io, got {error:?}");
    };
    assert_eq!(io_error.kind(), expected_kind);
    assert!(io_error.get_ref().is_none(), "error kept a custom payload");

    let mut texts = vec![
        format!("{error:?}"),
        format!("{error:#?}"),
        error.to_string(),
    ];
    let mut source = std::error::Error::source(&error);
    while let Some(inner) = source {
        texts.push(format!("{inner:?}"));
        texts.push(format!("{inner:#?}"));
        texts.push(inner.to_string());
        source = inner.source();
    }
    for text in &texts {
        for needle in forbidden {
            assert!(
                !text.contains(needle),
                "error text leaked {needle:?}: {text:?}"
            );
        }
    }
}

#[test]
fn a_failed_head_write_drops_its_custom_payload_and_keeps_its_kind() {
    const HEAD_WRITE: usize = 0;
    const BASE64_CREDS: &str = "QWxhZGRpbjpvcGVuIHNlc2FtZQ==";
    let user = Secret::from_bytes(b"Aladdin");
    let password = Secret::from_bytes(b"open sesame");
    let forbidden = [BASE64_CREDS, "open sesame"];

    let mut request = Request::new("POST", "127.0.0.1:8332", "/");
    request
        .basic_auth(user.as_bytes(), password.as_bytes())
        .expect("the user holds no colon");
    let mut stream = EchoingFail {
        fail_on_call: HEAD_WRITE,
        calls: 0,
        kind: io::ErrorKind::Other,
    };
    assert_stripped_io_error(
        exchange(&mut stream, &request, Limits::default()),
        io::ErrorKind::Other,
        &forbidden,
    );
}

#[test]
fn a_failed_body_write_drops_its_custom_payload_and_keeps_its_kind() {
    const BODY_WRITE: usize = 1;
    const DESCRIPTOR: &str = "tr(xpub-descriptor)";

    let mut request = Request::new("POST", "127.0.0.1:8332", "/");
    request.body = DESCRIPTOR.as_bytes().to_vec();
    let mut stream = EchoingFail {
        fail_on_call: BODY_WRITE,
        calls: 0,
        kind: io::ErrorKind::BrokenPipe,
    };
    assert_stripped_io_error(
        exchange(&mut stream, &request, Limits::default()),
        io::ErrorKind::BrokenPipe,
        &[DESCRIPTOR],
    );
}

#[test]
fn a_stream_error_keeps_its_raw_os_code() {
    // EPERM is 1 on both macOS and Linux.
    const RAW_OS_CODE: i32 = 1;
    let expected = io::Error::from_raw_os_error(RAW_OS_CODE);
    let answer = exchange(&mut RawOsFail(RAW_OS_CODE), &get(), Limits::default());
    match answer {
        Err(HttpError::Io(error)) => {
            assert_eq!(error.raw_os_error(), Some(RAW_OS_CODE));
            assert_eq!(error.kind(), expected.kind());
        }
        other => panic!("expected HttpError::Io, got {other:?}"),
    }
}

#[test]
fn basic_auth_accepts_a_split_bitcoin_core_cookie() {
    const SEPARATOR: u8 = b':';
    let cookie = Secret::from_bytes(b"__cookie__:deadbeef01234567");
    let bytes = cookie.as_bytes();
    let colon = bytes
        .iter()
        .position(|&byte| byte == SEPARATOR)
        .expect("the cookie holds a colon");
    let (user, rest) = bytes.split_at(colon);
    let password = rest
        .strip_prefix(&[SEPARATOR])
        .expect("the rest starts with the colon");
    assert_eq!(user, b"__cookie__");

    let mut request = Request::new("POST", "127.0.0.1:8332", "/");
    request
        .basic_auth(user, password)
        .expect("the split cookie passes");
    let mut stream = Canned::new(LENGTH, 1 << 20);
    exchange(&mut stream, &request, Limits::default()).expect("the exchange succeeds");
    let sent = String::from_utf8(stream.written).expect("the request is UTF-8");
    assert!(
        sent.ends_with("\r\nAuthorization: Basic X19jb29raWVfXzpkZWFkYmVlZjAxMjM0NTY3\r\n\r\n"),
        "sent request was {sent:?}"
    );
}

#[test]
fn a_trace_request_with_credentials_is_refused() {
    const ONE_MIB: usize = 1 << 20;
    const TRACE_METHODS: [&str; 3] = ["TRACE", "trace", "Trace"];

    for method in TRACE_METHODS {
        let mut trace_first = Request::new(method, "example.com", "/");
        trace_first
            .basic_auth(b"Aladdin", b"open sesame")
            .expect("the user holds no colon");

        let mut changed_after = Request::new("POST", "example.com", "/");
        changed_after
            .basic_auth(b"Aladdin", b"open sesame")
            .expect("the user holds no colon");
        changed_after.method = method;

        for request in [trace_first, changed_after] {
            let mut stream = Canned::new(LENGTH, ONE_MIB);
            let answer = exchange(&mut stream, &request, Limits::default());
            assert!(
                matches!(answer, Err(HttpError::InvalidRequest)),
                "{method} with credentials gave {answer:?}"
            );
            assert!(stream.written.is_empty(), "a refused request wrote bytes");
        }
    }
}

#[test]
fn a_connect_request_is_refused_in_any_case() {
    const ONE_MIB: usize = 1 << 20;
    const CONNECT_METHODS: [&str; 3] = ["CONNECT", "connect", "Connect"];

    for method in CONNECT_METHODS {
        let request = Request::new(method, "example.com", "/");
        let mut stream = Canned::new(LENGTH, ONE_MIB);
        let answer = exchange(&mut stream, &request, Limits::default());
        assert!(
            matches!(answer, Err(HttpError::InvalidRequest)),
            "{method} gave {answer:?}"
        );
        assert!(stream.written.is_empty(), "a refused request wrote bytes");
    }
}

#[test]
fn a_failed_read_drops_its_custom_payload_and_keeps_its_kind() {
    const LABEL: &str = "cold-storage";
    const DESCRIPTOR: &str = "tr(xpub-descriptor)";
    const PARTIAL_RESPONSE: &[u8] =
        b"HTTP/1.1 200 OK\r\nX-Label: cold-storage\r\n\r\ntr(xpub-descriptor)";

    let mut stream = EchoingReadFail {
        prefix: PARTIAL_RESPONSE,
        served: 0,
        kind: io::ErrorKind::ConnectionReset,
    };
    assert_stripped_io_error(
        exchange(&mut stream, &get(), Limits::default()),
        io::ErrorKind::ConnectionReset,
        &[LABEL, DESCRIPTOR],
    );
    assert_eq!(stream.served, PARTIAL_RESPONSE.len());
}

#[test]
fn a_read_unexpected_eof_with_a_payload_gives_unexpected_eof() {
    const PARTIAL_RESPONSE: &[u8] =
        b"HTTP/1.1 200 OK\r\nX-Label: cold-storage\r\n\r\ntr(xpub-descriptor)";

    let mut stream = EchoingReadFail {
        prefix: PARTIAL_RESPONSE,
        served: 0,
        kind: io::ErrorKind::UnexpectedEof,
    };
    let answer = exchange(&mut stream, &get(), Limits::default());
    assert!(
        matches!(answer, Err(HttpError::UnexpectedEof)),
        "expected HttpError::UnexpectedEof, got {answer:?}"
    );
    assert_eq!(stream.served, PARTIAL_RESPONSE.len());
}

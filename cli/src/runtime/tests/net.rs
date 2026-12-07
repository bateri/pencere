//! The network, run against servers this makes on the loopback interface: a status is data, the
//! failures of a connection have their codes, a body goes to a file whole or not at all, and `https`
//! holds with the test's own certificate. Nothing leaves the machine.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use super::{Exit, directory, run};

trait Duplex: Read + Write {}

impl<T: Read + Write> Duplex for T {}

/// What a client asked.
struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

fn read_request(stream: &mut dyn Duplex) -> Option<Request> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte).ok()? == 0 {
            return None;
        }
        head.push(byte[0]);
    }
    let text = String::from_utf8_lossy(&head).into_owned();
    let mut lines = text.lines();
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_owned();
    let path = first.next()?.to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        .collect();
    let mut request = Request {
        method,
        path,
        headers,
        body: Vec::new(),
    };
    if let Some(length) = request
        .header("content-length")
        .and_then(|n| n.parse::<usize>().ok())
    {
        request.body = vec![0; length];
        stream.read_exact(&mut request.body).ok()?;
    }
    Some(request)
}

fn respond(stream: &mut dyn Duplex, status: u16, headers: &[(&str, &str)], body: &[u8]) {
    let mut out = format!(
        "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n",
        body.len()
    );
    for (name, value) in headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str("\r\n");
    let _ = stream.write_all(out.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

type Handler = Arc<dyn Fn(Request, &mut dyn Duplex) + Send + Sync>;

/// What a server of the tests says to a client that asks for TLS: the repository's certificate.
pub(super) fn tls_server() -> Arc<rustls::ServerConfig> {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
    let certs: Vec<CertificateDer<'static>> =
        CertificateDer::pem_slice_iter(include_bytes!("net-cert.pem"))
            .collect::<Result<_, _>>()
            .expect("a certificate");
    let key = PrivateKeyDer::from_pem_slice(include_bytes!("net-key.pem")).expect("a key");
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    Arc::new(
        rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .expect("a server"),
    )
}

/// A server on a port of the loopback interface, which answers each connection with `handler`, as plain
/// text or (given the test's certificate) as TLS.
fn serve(secure: bool, handler: Handler) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
    let port = listener.local_addr().expect("an address").port();
    let tls = secure.then(tls_server);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let handler = Arc::clone(&handler);
            let tls = tls.clone();
            std::thread::spawn(move || match tls {
                None => {
                    let mut stream = stream;
                    if let Some(request) = read_request(&mut stream) {
                        handler(request, &mut stream);
                    }
                }
                Some(config) => {
                    let Ok(connection) = rustls::ServerConnection::new(config) else {
                        return;
                    };
                    let mut stream = rustls::StreamOwned::new(connection, stream);
                    if let Some(request) = read_request(&mut stream) {
                        handler(request, &mut stream);
                    }
                }
            });
        }
    });
    port
}

fn outcome(exit: &Exit, printed: &str) {
    assert_eq!(*exit, Exit::Done(0), "{printed}");
}

#[test]
fn a_status_is_data_and_a_body_goes_and_comes_back_whole() {
    let dir = directory("http-data");
    std::fs::write(dir.join("up.txt"), "from a file").expect("written");
    let port = serve(
        false,
        Arc::new(
            |request, stream| match (request.method.as_str(), request.path.as_str()) {
                ("GET", "/hello") => respond(
                    stream,
                    200,
                    &[("x-answer", "42"), ("x-twice", "a"), ("x-twice", "b")],
                    format!("hi {}", request.header("x-test").unwrap_or("")).as_bytes(),
                ),
                ("POST", "/echo") => respond(stream, 201, &[], &request.body),
                ("GET", "/old") => respond(stream, 302, &[("location", "/hello")], b""),
                _ => respond(stream, 404, &[], b"nope"),
            },
        ),
    );
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local http, fs = pencere.http, pencere.fs
        local base = "http://127.0.0.1:{port}"
        local got = http.request({{ url = base .. "/hello", headers = {{ ["X-Test"] = "yes" }} }})
        print(got.status, got.body, got.headers["x-answer"], got.headers["x-twice"])
        local posted = http.request({{ url = base .. "/echo", method = "post", body = "ping\0pong" }})
        print(posted.status, #posted.body, posted.body == "ping\0pong")
        local filed = http.request({{ url = base .. "/echo", method = "POST", body_file = "{dir}/up.txt" }})
        print(filed.status, filed.body)
        local missing = http.request({{ url = base .. "/missing" }})
        print(missing.status, missing.body)
        print(http.request({{ url = base .. "/old" }}).body, http.request({{ url = base .. "/old", redirects = 0 }}).status)
        print(pcall(http.request, {{ url = "ftp://x" }}))
        print(pcall(http.request, {{ url = base, body = "a", body_file = "b" }}))
        local ok, err = pcall(http.request, {{ url = base .. "/too-big", max_body = 2 }})
        print(ok, err.code)
        "#,
        dir = dir.display(),
    ));
    let _ = std::fs::remove_dir_all(&dir);
    outcome(&exit, &printed);
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(
        lines.get(..5),
        Some(
            &[
                "200\thi yes\t42\ta, b",
                "201\t9\ttrue",
                "201\tfrom a file",
                "404\tnope",
                "hi \t302",
            ][..]
        ),
        "{printed}"
    );
    assert!(
        lines[5].starts_with("false") && lines[5].contains("url is an http:// or https:// address"),
        "{printed}"
    );
    assert!(
        lines[6].contains("give body or body_file, not both"),
        "{printed}"
    );
    assert_eq!(lines[7], "false\ttoo-large", "{printed}");
}

#[test]
fn a_connection_that_fails_says_how_and_a_task_that_waits_is_freed() {
    let dead = {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
        listener.local_addr().expect("an address").port()
    };
    let silent = TcpListener::bind("127.0.0.1:0").expect("bound");
    let silent_port = silent.local_addr().expect("an address").port();
    let held = std::thread::spawn(move || {
        // Takes each connection and says nothing, until the process ends.
        let mut kept = Vec::new();
        for stream in silent.incoming().flatten() {
            kept.push(stream);
        }
    });
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local http, net, task, time = pencere.http, pencere.net, pencere.task, pencere.time
        local function code(options)
            local ok, err = pcall(http.request, options)
            return ok, err.code
        end
        print(code({{ url = "http://127.0.0.1:{dead}/" }}))
        print(code({{ url = "http://no-such-name.invalid/", timeout = 5 }}))
        local started = time.monotonic()
        print(code({{ url = "http://127.0.0.1:{silent_port}/", timeout = 0.3 }}))
        local ticks = 0
        local timer = time.every(0.01, function() ticks = ticks + 1 end)
        local ok, err = pcall(task.timeout, 0.2, http.request, {{ url = "http://127.0.0.1:{silent_port}/" }})
        timer:stop()
        print(ok, err.code, ticks > 5, time.monotonic() - started < 3)
        print(net.reachable("127.0.0.1", {silent_port}), net.reachable("127.0.0.1", {dead}), net.reachable("no-such-name.invalid", 80, {{ timeout = 2 }}))
        "#,
    ));
    drop(held);
    outcome(&exit, &printed);
    assert_eq!(
        printed.lines().collect::<Vec<_>>(),
        [
            "false\trefused",
            "false\tno-host",
            "false\ttimeout",
            "false\ttimeout\ttrue\ttrue",
            "true\tfalse\tfalse",
        ],
        "{printed}"
    );
}

#[test]
fn a_big_body_goes_to_a_file_whole_and_one_given_up_leaves_no_part_and_a_failure_is_not_written() {
    let dir = directory("http-into");
    let port = serve(
        false,
        Arc::new(|request, stream| match request.path.as_str() {
            "/big" => {
                let piece = vec![7u8; 1 << 20];
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        8 << 20
                    )
                    .as_bytes(),
                );
                for _ in 0..8 {
                    if stream.write_all(&piece).is_err() {
                        return;
                    }
                }
            }
            "/slow" => {
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-length: 1000000000\r\nconnection: close\r\n\r\n",
                );
                let piece = vec![1u8; 64 << 10];
                for _ in 0..400 {
                    if stream.write_all(&piece).is_err() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            _ => respond(stream, 404, &[], b"not here"),
        }),
    );
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local http, fs, task, time = pencere.http, pencere.fs, pencere.task, pencere.time
        local dir = "{dir}"
        local base = "http://127.0.0.1:{port}"
        local made = http.request({{ url = base .. "/big", into = dir .. "/big.bin" }})
        print(made.status, made.body, fs.stat(dir .. "/big.bin").size)
        local missing = http.request({{ url = base .. "/gone", into = dir .. "/gone.bin" }})
        print(missing.status, missing.body, fs.exists(dir .. "/gone.bin"))
        local ok, err = pcall(task.timeout, 0.3, http.request, {{ url = base .. "/slow", into = dir .. "/slow.bin" }})
        print(ok, err.code)
        time.sleep(0.5)
        local names = {{}}
        for _, entry in fs.list(dir) do names[#names + 1] = entry.name end
        table.sort(names)
        print(table.concat(names, " "))
        "#,
        dir = dir.display(),
    ));
    let _ = std::fs::remove_dir_all(&dir);
    outcome(&exit, &printed);
    assert_eq!(
        printed.lines().collect::<Vec<_>>(),
        [
            "200\tnil\t8388608",
            "404\tnot here\tfalse",
            "false\ttimeout",
            "big.bin"
        ],
        "{printed}"
    );
}

#[test]
fn https_holds_with_the_certificate_the_file_names_and_not_without_it() {
    let dir = directory("http-tls");
    let ca = dir.join("ca.pem");
    std::fs::write(&ca, include_bytes!("net-ca.pem")).expect("written");
    let empty = dir.join("none.pem");
    std::fs::write(&empty, "nothing here").expect("written");
    let port = serve(
        true,
        Arc::new(|_, stream| respond(stream, 200, &[], b"secure")),
    );
    // A plain address that sends the call on to the secure one: the secure hop is checked as any is.
    let hop = serve(
        false,
        Arc::new(move |_, stream| {
            respond(
                stream,
                302,
                &[("location", &format!("https://localhost:{port}/"))],
                b"",
            );
        }),
    );
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local http = pencere.http
        local url = "https://localhost:{port}/"
        local got = http.request({{ url = url, ca_file = "{ca}" }})
        print(got.status, got.body)
        local ok, err = pcall(http.request, {{ url = url }})
        print(ok, err.code)
        local ok2, err2 = pcall(http.request, {{ url = url, ca_file = "{empty}" }})
        print(ok2, err2.code)
        local ok3, err3 = pcall(http.request, {{ url = url, ca_file = "{dir}/missing.pem" }})
        print(ok3, err3.code)
        print(http.request({{ url = "http://127.0.0.1:{hop}/", ca_file = "{ca}" }}).body)
        local ok4, err4 = pcall(http.request, {{ url = "http://127.0.0.1:{hop}/" }})
        print(ok4, err4.code)
        "#,
        ca = ca.display(),
        empty = empty.display(),
        dir = dir.display(),
    ));
    let _ = std::fs::remove_dir_all(&dir);
    outcome(&exit, &printed);
    assert_eq!(
        printed.lines().collect::<Vec<_>>(),
        [
            "200\tsecure",
            "false\ttls",
            "false\ttls",
            "false\tnot-found",
            "secure",
            "false\ttls"
        ],
        "{printed}"
    );
}

#[test]
fn the_pieces_of_a_body_are_given_in_order_and_a_function_that_says_no_stops_the_call_and_a_socket_is_a_place()
 {
    let port = serve(
        false,
        Arc::new(|_, stream| {
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\ncontent-length: 400000\r\nconnection: close\r\n\r\n",
            );
            for number in 0..4u8 {
                if stream.write_all(&vec![b'a' + number; 100_000]).is_err() {
                    return;
                }
            }
        }),
    );
    let dir = directory("http-unix");
    let socket = dir.join("s.sock");
    let listener = std::os::unix::net::UnixListener::bind(&socket).expect("bound");
    let unix = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept()
            && let Some(request) = read_request(&mut stream)
        {
            let seen = format!(
                "{} {} {}",
                request.method,
                request.path,
                request.header("host").unwrap_or("")
            );
            respond(&mut stream, 200, &[], seen.as_bytes());
        }
    });
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local http = pencere.http
        local base = "http://127.0.0.1:{port}/"
        local seen, total = {{}}, 0
        local got = http.request({{ url = base, on_chunk = function(chunk)
            total = total + #chunk
            seen[#seen + 1] = chunk:sub(1, 1)
        end }})
        local order = table.concat(seen)
        local sorted = true
        for at = 2, #order do
            if order:byte(at) < order:byte(at - 1) then sorted = false end
        end
        print(got.status, got.body, total, sorted, order:sub(1, 1), order:sub(-1))
        local count = 0
        local ok, err = pcall(http.request, {{ url = base, on_chunk = function()
            count = count + 1
            return false
        end }})
        print(ok, err.code, count)
        local over = http.request({{ url = "/where?x=1", unix = "{socket}" }})
        print(over.status, over.body)
        "#,
        socket = socket.display(),
    ));
    unix.join().expect("the socket's server ended");
    let _ = std::fs::remove_dir_all(&dir);
    outcome(&exit, &printed);
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.len(), 3, "{printed}");
    assert!(
        lines[0].starts_with("200\tnil\t400000\ttrue\ta\td"),
        "{printed}"
    );
    assert_eq!(lines[1], "false\tstopped\t1", "{printed}");
    assert_eq!(lines[2], "200\tGET /where?x=1 localhost", "{printed}");
}

#[test]
fn a_socket_that_is_not_there_is_not_found() {
    let (exit, printed) = run(r#"
        local pencere = require("pencere")
        local ok, err = pcall(pencere.http.request, { url = "/x", unix = "/no/such/socket" })
        print(ok, err.code)
    "#);
    outcome(&exit, &printed);
    assert_eq!(printed.trim(), "false\tnot-found", "{printed}");
}

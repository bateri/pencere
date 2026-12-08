//! Web sockets, run against servers this makes on the loopback interface: messages go and come back, a
//! task may send while another waits, a closing says how, a wait that ends leaves the socket open, `wss`
//! holds with the test's own certificate.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

use tungstenite::handshake::server::{Request, Response};
use tungstenite::protocol::CloseFrame;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::{Message, WebSocket};

use super::net::tls_server;
use super::{Exit, directory, run};

/// What a server's connection is: the socket, or the socket under TLS.
enum Wire {
    Plain(TcpStream),
    Secure(Box<rustls::StreamOwned<rustls::ServerConnection, TcpStream>>),
}

impl Read for Wire {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(buffer),
            Self::Secure(stream) => stream.read(buffer),
        }
    }
}

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(bytes),
            Self::Secure(stream) => stream.write(bytes),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Secure(stream) => stream.flush(),
        }
    }
}

/// What the server does with a client: it is given the connection once the handshake is made.
type Behave = Arc<dyn Fn(WebSocket<Wire>) + Send + Sync>;

/// A web socket server on a port of the loopback interface. It picks the last protocol a client asks for,
/// and tells the client, as its first message, what the header `x-test` of the request said.
fn serve(secure: bool, behave: Behave) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
    let port = listener.local_addr().expect("an address").port();
    let tls = secure.then(tls_server);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let behave = Arc::clone(&behave);
            let tls = tls.clone();
            std::thread::spawn(move || {
                let wire = match tls {
                    None => Wire::Plain(stream),
                    Some(config) => {
                        let Ok(connection) = rustls::ServerConnection::new(config) else {
                            return;
                        };
                        Wire::Secure(Box::new(rustls::StreamOwned::new(connection, stream)))
                    }
                };
                let mut said = String::new();
                let accepted =
                    tungstenite::accept_hdr(wire, |request: &Request, mut response: Response| {
                        if let Some(value) = request
                            .headers()
                            .get("x-test")
                            .and_then(|v| v.to_str().ok())
                        {
                            said = format!("x-test={value}");
                        }
                        let asked = request
                            .headers()
                            .get("sec-websocket-protocol")
                            .and_then(|v| v.to_str().ok())
                            .and_then(|list| list.split(',').next_back())
                            .map(|name| name.trim().to_owned());
                        if let Some(name) = asked
                            && let Ok(value) = name.parse()
                        {
                            response
                                .headers_mut()
                                .insert("sec-websocket-protocol", value);
                        }
                        Ok(response)
                    });
                let Ok(mut socket) = accepted else { return };
                if !said.is_empty() {
                    let _ = socket.send(Message::text(said));
                }
                behave(socket);
            });
        }
    });
    port
}

/// A server that echoes every message, and says goodbye with code 4001 to the text `bye`.
fn echo() -> Behave {
    Arc::new(|mut socket| {
        loop {
            match socket.read() {
                Ok(Message::Text(text)) if text.as_str() == "bye" => {
                    let _ = socket.close(Some(CloseFrame {
                        code: CloseCode::Library(4001),
                        reason: "bye".into(),
                    }));
                }
                Ok(message @ (Message::Text(_) | Message::Binary(_))) => {
                    if socket.send(message).is_err() {
                        return;
                    }
                }
                Ok(_) => {}
                Err(_) => return,
            }
        }
    })
}

/// A server of the guard test of the reference: it does nothing until the client goes.
pub(super) fn quiet_server() -> u16 {
    serve(false, Arc::new(|mut socket| while socket.read().is_ok() {}))
}

fn outcome(exit: &Exit, printed: &str) {
    assert_eq!(*exit, Exit::Done(0), "{printed}");
}

#[test]
fn text_and_bytes_go_and_come_back_and_the_server_chooses_the_protocol() {
    let port = serve(false, echo());
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local ws = pencere.ws
        local socket = ws.connect("ws://127.0.0.1:{port}/", {{
            headers = {{ ["X-Test"] = "yes" }}, protocols = {{ "chat.v2", "chat.v1" }},
        }})
        print(socket.protocol, socket.closed)
        print(socket:receive(5).text)
        socket:send("h\u{{e9}}llo")
        print(socket:receive(5).text)
        socket:send({{ binary = "a\0b\255" }})
        local reply = socket:receive(5)
        print(reply.binary == "a\0b\255", reply.text)
        socket:ping()
        print(pcall(socket.send, socket, 5))
        print(pcall(socket.send, socket, {{ other = "x" }}))
        print(pcall(socket.close, socket, 999))
        socket:close()
        print(socket.closed.code, pcall(socket.send, socket, "late"))
        print(select(2, pcall(socket.ping, socket)).code)
        print(pcall(ws.connect, "http://127.0.0.1/"))
        print(pcall(ws.connect, "ws://127.0.0.1/", {{ nope = 1 }}))
        "#,
    ));
    outcome(&exit, &printed);
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(
        lines.get(..4),
        Some(&["chat.v1\tnil", "x-test=yes", "h\u{e9}llo", "true\tnil"][..]),
        "{printed}"
    );
    assert!(
        lines[4].starts_with("false") && lines[4].contains("a message is a text or"),
        "{printed}"
    );
    assert!(
        lines[5].starts_with("false") && lines[5].contains("a message is a text or"),
        "{printed}"
    );
    assert!(
        lines[6].starts_with("false") && lines[6].contains("the code is a whole number"),
        "{printed}"
    );
    assert!(
        lines[7].starts_with("1000\tfalse") && lines[7].contains("closed"),
        "{printed}"
    );
    assert_eq!(lines[8], "closed", "{printed}");
    assert!(
        lines[9].starts_with("false") && lines[9].contains("ws:// or wss://"),
        "{printed}"
    );
    assert!(
        lines[10].starts_with("false") && lines[10].contains("nope"),
        "{printed}"
    );
}

#[test]
fn one_task_sends_while_another_waits_and_a_closing_says_how() {
    let port = serve(false, echo());
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local ws, task, time = pencere.ws, pencere.task, pencere.time
        local socket = ws.connect("ws://127.0.0.1:{port}/")
        local waiter = task.spawn(function()
            return socket:receive(5).text
        end)
        time.sleep(0.2)
        socket:send("for the waiter")
        print(waiter:wait())
        socket:send("bye")
        print(socket:receive(5))
        print(socket.closed.code, socket.closed.reason)
        local ok, err = pcall(socket.send, socket, "x")
        print(ok, err.code, err.message:find("4001", 1, true) ~= nil)
        print(socket:receive())
        "#,
    ));
    outcome(&exit, &printed);
    assert_eq!(
        printed.lines().collect::<Vec<_>>(),
        [
            "for the waiter",
            "nil",
            "4001\tbye",
            "false\tclosed\ttrue",
            "nil"
        ],
        "{printed}"
    );
}

#[test]
fn a_wait_that_runs_out_is_a_timeout_and_one_given_up_leaves_the_socket_open() {
    let port = serve(false, echo());
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local ws, task, time = pencere.ws, pencere.task, pencere.time
        local socket = ws.connect("ws://127.0.0.1:{port}/")
        local ok, err = pcall(socket.receive, socket, 0.2)
        print(ok, err.code)
        local ok2, err2 = pcall(task.timeout, 0.2, function()
            return socket:receive()
        end)
        print(ok2, err2.code)
        socket:send("after")
        print(socket:receive(5).text)
        print(socket.closed)
        local ticks = 0
        local timer = time.every(0.02, function() ticks = ticks + 1 end)
        local ok3, err3 = pcall(socket.receive, socket, 0.5)
        timer:stop()
        print(ok3, err3.code, ticks >= 10)
        print(pcall(ws.connect, "ws://127.0.0.1:1/"))
        "#,
    ));
    outcome(&exit, &printed);
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(
        lines.get(..5),
        Some(
            &[
                "false\ttimeout",
                "false\ttimeout",
                "after",
                "nil",
                "false\ttimeout\ttrue"
            ][..]
        ),
        "{printed}"
    );
    assert!(
        lines[5].starts_with("false") && lines[5].contains("refused"),
        "{printed}"
    );
}

#[test]
fn wss_holds_with_the_certificate_the_file_names_and_not_without_it() {
    let dir = directory("ws-tls");
    let ca = dir.join("ca.pem");
    std::fs::write(&ca, include_bytes!("net-ca.pem")).expect("written");
    let port = serve(true, echo());
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local ws = pencere.ws
        local url = "wss://localhost:{port}/"
        local socket = ws.connect(url, {{ ca_file = "{ca}" }})
        socket:send("secure")
        print(socket:receive(5).text)
        socket:close()
        local ok, err = pcall(ws.connect, url)
        print(ok, err.code)
        "#,
        ca = ca.display(),
    ));
    let _ = std::fs::remove_dir_all(&dir);
    outcome(&exit, &printed);
    assert!(printed.starts_with("secure\nfalse\ttls"), "{printed}");
}

#[test]
fn a_connection_made_after_the_call_was_given_up_is_closed_with_a_closing_and_not_cut() {
    // The server holds the first client's handshake until a second client has come (which the app makes after
    // it has given the first up), then says what the first did with the connection it was given.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
    let port = listener.local_addr().expect("an address").port();
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = Arc::new(std::sync::Mutex::new(gate));
    let (told, heard) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (release, gate, told) = (release.clone(), Arc::clone(&gate), told.clone());
            std::thread::spawn(move || {
                let mut holds = false;
                let accepted =
                    tungstenite::accept_hdr(stream, |request: &Request, response: Response| {
                        holds = request
                            .headers()
                            .get("x-test")
                            .and_then(|v| v.to_str().ok())
                            == Some("hold");
                        if holds {
                            let _ = gate.lock().expect("a gate").recv();
                        } else {
                            let _ = release.send(());
                        }
                        Ok(response)
                    });
                let Ok(mut socket) = accepted else { return };
                if !holds {
                    while socket.read().is_ok() {}
                    return;
                }
                let end = match socket.read() {
                    Ok(Message::Close(_)) => "closing",
                    _ => "cut",
                };
                let _ = told.send(end.to_owned());
            });
        }
    });
    let (exit, printed) = run(&format!(
        r#"
        local pencere = require("pencere")
        local ws, task = pencere.ws, pencere.task
        local url = "ws://127.0.0.1:{port}/"
        local first = task.spawn(function()
            return pcall(ws.connect, url, {{ headers = {{ ["X-Test"] = "hold" }} }})
        end)
        first:cancel({{ wait = true }})
        local second = ws.connect(url)
        second:close()
        print("done")
        "#,
    ));
    outcome(&exit, &printed);
    assert_eq!(printed, "done\n");
    assert_eq!(
        heard
            .recv_timeout(std::time::Duration::from_secs(10))
            .as_deref(),
        Ok("closing")
    );
}

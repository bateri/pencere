//! `ws`: a web socket, `ws://` and `wss://`.
//!
//! One thread of the runner owns a connection. It reads and writes the socket without blocking, and is
//! woken by the socket or by what the app hands over (a message to send, a closing): a task may send
//! while another waits to receive, and a connection that has nothing to say does not wake the loop.
//! What comes in is kept in a queue the waiting `receive` takes from; pings are answered by the
//! library; messages are not compressed.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use mlua::{Function, Lua, MultiValue, Table, UserData, UserDataMethods, Value};
use rustls::pki_types::ServerName;
use tungstenite::protocol::CloseFrame;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::{Error as WsError, Message, WebSocket};

use super::fs::path_of;
use super::net::{provider, roots};
use crate::runtime::core::Core;
use crate::runtime::failure::Failure;
use crate::runtime::work::{self, Reply};

/// How long a connection may be made, seconds, unless the call says another time.
const CONNECT: f64 = 30.0;

/// How long a closing waits for the other side to answer it.
const CLOSING: Duration = Duration::from_secs(3);

/// How long `close` waits in all: the owner ends a closing that is not answered in `CLOSING`.
const CLOSE_BOUND: Duration = Duration::from_secs(5);

/// The code of a connection that ended without a closing from the other side.
const ABNORMAL: u16 = 1006;

/// What the stream of a connection is: the socket, or the socket under TLS.
enum Stream {
    Plain(TcpStream),
    Secure(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Stream {
    fn socket(&self) -> &TcpStream {
        match self {
            Self::Plain(socket) => socket,
            Self::Secure(stream) => &stream.sock,
        }
    }
}

impl Read for Stream {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(socket) => socket.read(buffer),
            Self::Secure(stream) => stream.read(buffer),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(socket) => socket.write(bytes),
            Self::Secure(stream) => stream.write(bytes),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(socket) => socket.flush(),
            Self::Secure(stream) => stream.flush(),
        }
    }
}

/// A message that came in.
enum Incoming {
    Text(String),
    Binary(Vec<u8>),
}

/// A message taken from the queue that is not yet in the hands of the app: if the reply that carries it is
/// dropped, the message goes back to the front of the queue.
struct Held {
    message: Option<Incoming>,
    shared: Arc<Shared>,
}

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(message) = self.message.take() {
            self.shared.inbox().messages.push_front(message);
            self.shared.arrived.notify_all();
        }
    }
}

/// What the app hands to the thread that owns the connection.
enum Outgoing {
    Message(Message),
    Close(Option<(u16, String)>),
}

#[derive(Default)]
struct Inbox {
    messages: VecDeque<Incoming>,
    /// How the connection ended: the code and the reason, once it has.
    closed: Option<(u16, String)>,
}

struct Shared {
    inbox: Mutex<Inbox>,
    arrived: Condvar,
    outbox: Mutex<VecDeque<Outgoing>>,
    wake: UnixStream,
    protocol: Option<String>,
}

impl Shared {
    fn inbox(&self) -> MutexGuard<'_, Inbox> {
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn hand_over(&self, item: Outgoing) {
        self.outbox
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(item);
        // A byte in the pipe wakes the owner; a pipe that is full has it awake already.
        let _ = (&self.wake).write(&[1]);
    }
}

/// How the owner's loop ended.
enum Ended {
    Closed(u16, String),
    Failed(String),
}

fn would_block(error: &WsError) -> bool {
    matches!(error, WsError::Io(why) if why.kind() == std::io::ErrorKind::WouldBlock)
}

/// How a connection ended by a closing: what the other side said, or `none` when it said no code.
fn closing(heard: &mut Option<(u16, String)>, none: u16) -> Ended {
    match heard.take() {
        Some((code, reason)) => Ended::Closed(code, reason),
        None => Ended::Closed(none, String::new()),
    }
}

/// Waits for the socket (and for what the app hands over), for `within` at most (without a limit when
/// it is `None`).
fn wait_for(socket: RawFd, wake: RawFd, write: bool, within: Option<Duration>) {
    let mut fds = [
        libc::pollfd {
            fd: socket,
            events: libc::POLLIN | if write { libc::POLLOUT } else { 0 },
            revents: 0,
        },
        libc::pollfd {
            fd: wake,
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    let millis = within.map_or(-1, |within| {
        i32::try_from(within.as_millis().saturating_add(1)).unwrap_or(i32::MAX)
    });
    // SAFETY: two descriptors this thread owns, in an array of that length.
    unsafe { libc::poll(fds.as_mut_ptr(), 2, millis) };
}

/// The thread that owns a connection, until it ends: it hands over what the app has given, takes in what
/// has come, and sleeps in `poll` when there is neither.
fn own(mut socket: WebSocket<Stream>, shared: &Shared, mut wake: UnixStream) {
    let fd = socket.get_ref().socket().as_raw_fd();
    let wake_fd = wake.as_raw_fd();
    let mut heard: Option<(u16, String)> = None;
    let mut peer_closed = false;
    let mut waiting_for_the_closing: Option<Instant> = None;
    let ended = 'life: loop {
        // Whether the connection took less than it was given: the thread waits for it to be writable.
        let mut stalled = false;
        // What the app has handed over goes into the connection.
        loop {
            let item = shared
                .outbox
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front();
            let Some(item) = item else { break };
            let sent = match item {
                Outgoing::Message(message) => socket.write(message),
                Outgoing::Close(frame) => {
                    waiting_for_the_closing.get_or_insert_with(|| Instant::now() + CLOSING);
                    socket.close(frame.map(|(code, reason)| CloseFrame {
                        code: CloseCode::from(code),
                        reason: reason.into(),
                    }))
                }
            };
            match sent {
                Ok(()) => {}
                Err(WsError::WriteBufferFull(message)) => {
                    shared
                        .outbox
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push_front(Outgoing::Message(*message));
                    stalled = true;
                    break;
                }
                Err(error) if would_block(&error) => {}
                // What is said after the closing has begun is not sent.
                Err(WsError::Protocol(tungstenite::error::ProtocolError::SendAfterClosing)) => {}
                Err(WsError::ConnectionClosed | WsError::AlreadyClosed) => {
                    break 'life closing(&mut heard, ABNORMAL);
                }
                Err(error) => break 'life Ended::Failed(error.to_string()),
            }
        }
        let mut pending = false;
        match socket.flush() {
            Ok(()) => {}
            Err(error) if would_block(&error) => pending = true,
            Err(WsError::ConnectionClosed | WsError::AlreadyClosed) => {}
            Err(error) => break 'life Ended::Failed(error.to_string()),
        }
        // What has come in goes to the queue the app takes from.
        loop {
            match socket.read() {
                Ok(Message::Text(text)) => {
                    shared
                        .inbox()
                        .messages
                        .push_back(Incoming::Text(text.to_string()));
                    shared.arrived.notify_all();
                }
                Ok(Message::Binary(bytes)) => {
                    shared
                        .inbox()
                        .messages
                        .push_back(Incoming::Binary(bytes.to_vec()));
                    shared.arrived.notify_all();
                }
                Ok(Message::Close(frame)) => {
                    peer_closed = true;
                    heard = frame.map(|frame| (u16::from(frame.code), frame.reason.to_string()));
                }
                Ok(_) => {}
                Err(error) if would_block(&error) => break,
                Err(WsError::ConnectionClosed | WsError::AlreadyClosed) => {
                    break 'life closing(&mut heard, 1005);
                }
                Err(WsError::Protocol(
                    tungstenite::error::ProtocolError::ResetWithoutClosingHandshake,
                )) => {
                    break 'life Ended::Closed(
                        ABNORMAL,
                        "the connection ended without a closing".to_owned(),
                    );
                }
                Err(error) => break 'life Ended::Failed(error.to_string()),
            }
        }
        // A pong or the answer to a closing, made while reading, is sent now.
        match socket.flush() {
            Ok(()) => {}
            Err(error) if would_block(&error) => pending = true,
            Err(_) => {}
        }
        // The closing is done when the other side has said its part and ours is out: the connection is let go.
        if peer_closed && !pending {
            break 'life closing(&mut heard, 1005);
        }
        let mut within = None;
        if let Some(until) = waiting_for_the_closing {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break 'life Ended::Closed(
                    ABNORMAL,
                    "the other side did not answer the closing".to_owned(),
                );
            }
            within = Some(left);
        }
        let nothing_to_send = shared
            .outbox
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty();
        if nothing_to_send || stalled {
            wait_for(fd, wake_fd, pending || stalled, within);
        }
        let mut drained = [0u8; 64];
        while wake.read(&mut drained).is_ok_and(|got| got > 0) {}
    };
    let (code, reason) = match ended {
        Ended::Closed(code, reason) => (code, reason),
        Ended::Failed(why) => (ABNORMAL, why),
    };
    let mut inbox = shared.inbox();
    inbox.closed = Some((code, reason));
    shared.arrived.notify_all();
}

/// What `ws.connect` is asked.
struct Dial {
    url: String,
    headers: Vec<(String, String)>,
    protocols: Vec<String>,
    timeout: Duration,
    ca_file: Option<std::path::PathBuf>,
}

fn io_failure(what: &str, url: &str, error: &WsError) -> Failure {
    let (code, said): (&'static str, String) = match error {
        WsError::Io(why)
            if why
                .get_ref()
                .is_some_and(|inner| inner.is::<rustls::Error>()) =>
        {
            ("tls", why.to_string())
        }
        WsError::Io(why) if why.kind() == std::io::ErrorKind::ConnectionRefused => {
            ("refused", "the connection was refused".to_owned())
        }
        WsError::Io(why)
            if matches!(
                why.kind(),
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
            ) =>
        {
            ("timeout", "it took too long".to_owned())
        }
        WsError::Http(response) => (
            "refused",
            format!(
                "the server answered {} and not a web socket",
                response.status()
            ),
        ),
        WsError::Tls(why) => ("tls", why.to_string()),
        other => ("invalid", other.to_string()),
    };
    Failure::new(code, format!("{what}: {url}: {said}"))
}

/// Makes the connection and the handshake, which is a blocking thing with a time to it.
fn dial(call: &Dial) -> Result<(WebSocket<Stream>, Option<String>), Failure> {
    use tungstenite::client::IntoClientRequest as _;
    let what = "ws.connect";
    let mut request = call
        .url
        .as_str()
        .into_client_request()
        .map_err(|why| Failure::new("invalid", format!("{what}: {}: {why}", call.url)))?;
    for (name, value) in &call.headers {
        let name = tungstenite::http::HeaderName::try_from(name.as_str()).map_err(|_| {
            Failure::new("invalid", format!("{what}: {name} is not a header's name"))
        })?;
        let value = tungstenite::http::HeaderValue::try_from(value.as_str()).map_err(|_| {
            Failure::new(
                "invalid",
                format!("{what}: a header's value is not text it may be"),
            )
        })?;
        request.headers_mut().insert(name, value);
    }
    if !call.protocols.is_empty()
        && let Ok(value) = tungstenite::http::HeaderValue::try_from(call.protocols.join(", "))
    {
        request
            .headers_mut()
            .insert("Sec-WebSocket-Protocol", value);
    }
    let secure = request.uri().scheme_str() == Some("wss");
    let host = request
        .uri()
        .host()
        .unwrap_or_default()
        .trim_matches(['[', ']'])
        .to_owned();
    let port = request
        .uri()
        .port_u16()
        .unwrap_or(if secure { 443 } else { 80 });
    let addresses: Vec<_> = (host.as_str(), port)
        .to_socket_addrs()
        .map(Iterator::collect)
        .unwrap_or_default();
    if addresses.is_empty() {
        return Err(Failure::new(
            "no-host",
            format!(
                "{what}: {}: the address of {host} could not be found",
                call.url
            ),
        ));
    }
    let began = Instant::now();
    let mut last = None;
    let mut connected = None;
    for address in addresses {
        match TcpStream::connect_timeout(&address, call.timeout) {
            Ok(socket) => {
                connected = Some(socket);
                break;
            }
            Err(why) => last = Some(why),
        }
    }
    let Some(tcp) = connected else {
        let why = last.map_or_else(
            || "it could not be reached".to_owned(),
            |why| why.to_string(),
        );
        let code = if why.contains("timed out") {
            "timeout"
        } else {
            "refused"
        };
        return Err(Failure::new(code, format!("{what}: {}: {why}", call.url)));
    };
    let left = call
        .timeout
        .saturating_sub(began.elapsed())
        .max(Duration::from_millis(1));
    tcp.set_read_timeout(Some(left))
        .and_then(|()| tcp.set_write_timeout(Some(left)))
        .map_err(|why| Failure::new("io", format!("{what}: {}: {why}", call.url)))?;
    let _ = tcp.set_nodelay(true);
    let stream = if secure {
        let mut store = rustls::RootCertStore::empty();
        for certificate in roots(what, call.ca_file.as_deref())?.iter() {
            let _ = store.add(certificate.clone());
        }
        let config = rustls::ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .map_err(|why| Failure::new("tls", format!("{what}: {why}")))?
            .with_root_certificates(store)
            .with_no_client_auth();
        let name = ServerName::try_from(host.clone())
            .map_err(|why| Failure::new("invalid", format!("{what}: {}: {why}", call.url)))?;
        let connection = rustls::ClientConnection::new(Arc::new(config), name)
            .map_err(|why| Failure::new("tls", format!("{what}: {why}")))?;
        Stream::Secure(Box::new(rustls::StreamOwned::new(connection, tcp)))
    } else {
        Stream::Plain(tcp)
    };
    let (socket, response) =
        tungstenite::client::client(request, stream).map_err(|why| match why {
            tungstenite::HandshakeError::Failure(error) => io_failure(what, &call.url, &error),
            tungstenite::HandshakeError::Interrupted(_) => {
                Failure::new("timeout", format!("{what}: {}: it took too long", call.url))
            }
        })?;
    let protocol = response
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let tcp = socket.get_ref().socket();
    tcp.set_read_timeout(None)
        .and_then(|()| tcp.set_write_timeout(None))
        .and_then(|()| tcp.set_nonblocking(true))
        .map_err(|why| Failure::new("io", format!("{what}: {}: {why}", call.url)))?;
    Ok((socket, protocol))
}

/// A web socket the app holds: made when `ws.connect` is called, dialled by `:opening` (which waits).
struct Socket {
    core: Rc<Core>,
    dial: RefCell<Option<Dial>>,
    shared: Arc<OnceLock<Arc<Shared>>>,
}

impl Socket {
    fn live(&self) -> mlua::Result<Arc<Shared>> {
        self.shared
            .get()
            .cloned()
            .ok_or_else(|| crate::runtime::fault("ws.connect: the socket is not connected yet"))
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        // The last of the app's holds on it: the connection is closed, and its thread ends.
        if let Some(shared) = self.shared.get()
            && shared.inbox().closed.is_none()
        {
            shared.hand_over(Outgoing::Close(None));
        }
    }
}

fn closed(what: &str, code: u16, reason: &str) -> Failure {
    Failure::new(
        "closed",
        format!(
            "{what}: the socket has closed ({code}{})",
            if reason.is_empty() {
                String::new()
            } else {
                format!(": {reason}")
            }
        ),
    )
}

impl UserData for Socket {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // socket:opening(done): makes the connection and the handshake, and starts the thread that owns it
        methods.add_method("opening", |_, this, done: Function| {
            let what = "ws.connect";
            let Some(call) = this.dial.borrow_mut().take() else {
                return Err(crate::runtime::fault(format!(
                    "{what}: it is connected already"
                )));
            };
            let cell = Arc::clone(&this.shared);
            Ok(work::start(&this.core, done, None, move |cancel| {
                let (socket, protocol) = dial(&call)?;
                // A connection made after the call was given up is let go, and not left with no one to own it:
                // the server is told that it is over (a closing, which is not waited for), and not cut off.
                if let Some(why) = cancel.why() {
                    let mut socket = socket;
                    let _ = socket.close(None);
                    let _ = socket.flush();
                    return Err(Failure::new(why, format!("{what}: it was given up")));
                }
                let (wake_write, wake_read) = UnixStream::pair()
                    .map_err(|why| Failure::new("io", format!("{what}: {why}")))?;
                wake_write
                    .set_nonblocking(true)
                    .and_then(|()| wake_read.set_nonblocking(true))
                    .map_err(|why| Failure::new("io", format!("{what}: {why}")))?;
                let shared = Arc::new(Shared {
                    inbox: Mutex::new(Inbox::default()),
                    arrived: Condvar::new(),
                    outbox: Mutex::new(VecDeque::new()),
                    wake: wake_write,
                    protocol,
                });
                let owner = Arc::clone(&shared);
                std::thread::Builder::new()
                    .name("pencere-ws".into())
                    .spawn(move || own(socket, &owner, wake_read))
                    .map_err(|why| {
                        Failure::new(
                            "io",
                            format!(
                                "{what}: a thread to own the connection could not be made: {why}"
                            ),
                        )
                    })?;
                let _ = cell.set(Arc::clone(&shared));
                // Given up since it was looked at above: the app's hold on the socket may be gone already, and its
                // `Drop` closes only what it finds there. What has an owner now is closed here, and not left open
                // with a thread that nothing will ever end.
                if let Some(why) = cancel.why() {
                    shared.hand_over(Outgoing::Close(None));
                    return Err(Failure::new(why, format!("{what}: it was given up")));
                }
                let reply: Reply = Box::new(|_| Ok(MultiValue::new()));
                Ok(reply)
            }))
        });
        // socket:send(message): a text, or { binary = bytes }; handed over, not waited for
        methods.add_method("send", |_, this, message: Value| {
            let what = "socket:send";
            let message = match message {
                Value::String(text) => match text.to_str() {
                    Ok(text) => Message::text(text.to_owned()),
                    Err(_) => {
                        return Err(crate::runtime::fault(format!(
                            "{what}: a text is UTF-8 (bytes are `{{ binary = bytes }}`)"
                        )));
                    }
                },
                Value::Table(table) => {
                    let mut binary = None;
                    for pair in table.pairs::<Value, Value>() {
                        match pair? {
                            (Value::String(key), Value::String(bytes))
                                if &*key.as_bytes() == b"binary" =>
                            {
                                binary = Some(bytes.as_bytes().to_vec());
                            }
                            _ => {
                                return Err(crate::runtime::fault(format!(
                                    "{what}: a message is a text or `{{ binary = bytes }}`"
                                )));
                            }
                        }
                    }
                    let Some(bytes) = binary else {
                        return Err(crate::runtime::fault(format!(
                            "{what}: a message is a text or `{{ binary = bytes }}`"
                        )));
                    };
                    Message::binary(bytes)
                }
                _ => {
                    return Err(crate::runtime::fault(format!(
                        "{what}: a message is a text or `{{ binary = bytes }}`"
                    )));
                }
            };
            let shared = this.live()?;
            if let Some((code, reason)) = shared.inbox().closed.clone() {
                return Err(closed(what, code, &reason).raise());
            }
            shared.hand_over(Outgoing::Message(message));
            Ok(())
        });
        // socket:ping()
        methods.add_method("ping", |_, this, ()| {
            let shared = this.live()?;
            if let Some((code, reason)) = shared.inbox().closed.clone() {
                return Err(closed("socket:ping", code, &reason).raise());
            }
            shared.hand_over(Outgoing::Message(Message::Ping(Vec::new().into())));
            Ok(())
        });
        // socket:receiving(done[, seconds]) -> { text } | { binary } | nil
        methods.add_method(
            "receiving",
            |_, this, (done, seconds): (Function, Option<f64>)| {
                let what = "socket:receive";
                let limit = match seconds {
                    None => None,
                    Some(n) if n.is_finite() && n >= 0.0 => {
                        Some(Duration::try_from_secs_f64(n).unwrap_or(Duration::MAX))
                    }
                    Some(_) => {
                        return Err(crate::runtime::fault(format!(
                            "{what}: the seconds are a number from 0"
                        )));
                    }
                };
                let shared = this.live()?;
                Ok(work::start(&this.core, done, None, move |cancel| {
                    let deadline = limit.and_then(|limit| Instant::now().checked_add(limit));
                    let again = Arc::clone(&shared);
                    cancel.on_unwanted(move || {
                        drop(again.inbox());
                        again.arrived.notify_all();
                    });
                    let mut inbox = shared.inbox();
                    loop {
                        if let Some(why) = cancel.why() {
                            return Err(Failure::new(why, format!("{what}: it was given up")));
                        }
                        if let Some(message) = inbox.messages.pop_front() {
                            // A task given up on meanwhile does not take what comes after: it is put back.
                            if cancel.why().is_some() {
                                inbox.messages.push_front(message);
                                continue;
                            }
                            // A reply that is dropped (the wait ran out as it was ready) gives the message back.
                            let mut held = Held {
                                message: Some(message),
                                shared: Arc::clone(&shared),
                            };
                            let reply: Reply = Box::new(move |lua| {
                                let table = lua.create_table()?;
                                match held.message.take() {
                                    Some(Incoming::Text(text)) => {
                                        table.set("text", lua.create_string(text.as_bytes())?)?;
                                    }
                                    Some(Incoming::Binary(bytes)) => {
                                        table.set("binary", lua.create_string(&bytes)?)?;
                                    }
                                    None => {}
                                }
                                Ok(MultiValue::from_iter([Value::Table(table)]))
                            });
                            return Ok(reply);
                        }
                        if inbox.closed.is_some() {
                            let reply: Reply =
                                Box::new(|_| Ok(MultiValue::from_iter([Value::Nil])));
                            return Ok(reply);
                        }
                        let wait = match deadline {
                            None => Duration::from_secs(3600),
                            Some(deadline) => {
                                let left = deadline.saturating_duration_since(Instant::now());
                                if left.is_zero() {
                                    return Err(Failure::new(
                                        "timeout",
                                        format!("{what}: no message came in time"),
                                    ));
                                }
                                left
                            }
                        };
                        inbox = shared
                            .arrived
                            .wait_timeout(inbox, wait)
                            .unwrap_or_else(PoisonError::into_inner)
                            .0;
                    }
                }))
            },
        );
        // socket:closing(done[, code[, reason]]): asks for the closing and waits for it to end
        methods.add_method(
            "closing",
            |_, this, (done, code, reason): (Function, Option<f64>, Option<String>)| {
                let what = "socket:close";
                // A closing with no code is an ordinary one.
                let frame = match code {
                    None => Some((1000, reason.unwrap_or_default())),
                    Some(n)
                        if n.fract() == 0.0
                            && ((1000.0..=1003.0).contains(&n)
                                || (1007.0..=1014.0).contains(&n)
                                || (3000.0..=4999.0).contains(&n)) =>
                    {
                        Some((n as u16, reason.unwrap_or_default()))
                    }
                    Some(_) => {
                        return Err(crate::runtime::fault(format!(
                            "{what}: the code is a whole number of 1000 to 1003, 1007 to 1014 or 3000 to 4999"
                        )));
                    }
                };
                if frame.as_ref().is_some_and(|(_, reason)| reason.len() > 123) {
                    return Err(crate::runtime::fault(format!(
                        "{what}: the reason is at most 123 bytes"
                    )));
                }
                let shared = this.live()?;
                Ok(work::start(&this.core, done, None, move |_| {
                    if shared.inbox().closed.is_none() {
                        shared.hand_over(Outgoing::Close(frame));
                    }
                    let end = Instant::now() + CLOSE_BOUND;
                    let mut inbox = shared.inbox();
                    while inbox.closed.is_none() {
                        let left = end.saturating_duration_since(Instant::now());
                        if left.is_zero() {
                            break;
                        }
                        inbox = shared
                            .arrived
                            .wait_timeout(inbox, left)
                            .unwrap_or_else(PoisonError::into_inner)
                            .0;
                    }
                    let reply: Reply = Box::new(|_| Ok(MultiValue::new()));
                    Ok(reply)
                }))
            },
        );
        // socket:protocol() -> the protocol the server chose, if it did
        methods.add_method("protocol", |_, this, ()| Ok(this.live()?.protocol.clone()));
        // socket:closed_state() -> { code, reason } once the connection has ended
        methods.add_method("closed_state", |lua, this, ()| {
            match this.live()?.inbox().closed.clone() {
                None => Ok(Value::Nil),
                Some((code, reason)) => {
                    let table = lua.create_table()?;
                    table.set("code", code)?;
                    table.set("reason", lua.create_string(reason.as_bytes())?)?;
                    Ok(Value::Table(table))
                }
            }
        });
    }
}

pub(super) fn natives(lua: &Lua, core: &Rc<Core>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    // ws.connect(url[, { headers, protocols, timeout, ca_file }]) -> a socket (waits)
    let at = Rc::clone(core);
    table.set(
        "connect",
        lua.create_function(move |_, (url, options): (mlua::String, Option<Table>)| {
            let what = "ws.connect";
            let url = url.to_str()?.to_owned();
            let lower = url.to_ascii_lowercase();
            if !(lower.starts_with("ws://") || lower.starts_with("wss://")) {
                return Err(crate::runtime::fault(format!(
                    "{what}: the first argument is a ws:// or wss:// address"
                )));
            }
            let mut dial_call = Dial {
                url,
                headers: Vec::new(),
                protocols: Vec::new(),
                timeout: Duration::from_secs_f64(CONNECT),
                ca_file: None,
            };
            if let Some(options) = &options {
                crate::runtime::options::check(what, options)?;
                if let Some(headers) = options.get::<Option<Table>>("headers")? {
                    for pair in headers.pairs::<mlua::String, mlua::String>() {
                        let (name, value) = pair.map_err(|_| {
                            crate::runtime::fault(format!(
                                "{what}: headers is a table of names and texts"
                            ))
                        })?;
                        dial_call
                            .headers
                            .push((name.to_str()?.to_owned(), value.to_str()?.to_owned()));
                    }
                }
                if let Some(list) = options.get::<Option<Table>>("protocols")? {
                    for item in list.sequence_values::<mlua::String>() {
                        let item = item.map_err(|_| {
                            crate::runtime::fault(format!("{what}: protocols is a list of names"))
                        })?;
                        dial_call.protocols.push(item.to_str()?.to_owned());
                    }
                }
                if let Some(seconds) = options.get::<Option<f64>>("timeout")? {
                    if !(seconds.is_finite() && seconds > 0.0) {
                        return Err(crate::runtime::fault(format!(
                            "{what}: timeout is a number of seconds above 0"
                        )));
                    }
                    dial_call.timeout =
                        Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX);
                }
                if let Some(path) = options.get::<Option<mlua::String>>("ca_file")? {
                    dial_call.ca_file = Some(path_of(&at, &path));
                }
            }
            Ok(Socket {
                core: Rc::clone(&at),
                dial: RefCell::new(Some(dial_call)),
                shared: Arc::new(OnceLock::new()),
            })
        })?,
    )?;
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The time the calling thread has used, by its own clock.
    fn thread_time() -> Duration {
        let mut now = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: a pointer to a `timespec` of this thread's own.
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut now) };
        Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
    }

    #[test]
    fn a_connection_with_nothing_to_say_costs_its_thread_no_time() {
        // The owner of a connection sleeps in `poll` while nothing comes: over the half second the server
        // keeps the connection, its own clock does not move past what looking at it a few times takes.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bound");
        let port = listener.local_addr().expect("an address").port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("a client");
            let mut socket = tungstenite::accept(stream).expect("a handshake");
            std::thread::sleep(Duration::from_millis(500));
            let _ = socket.close(None);
            while socket.read().is_ok() {}
        });
        let stream = TcpStream::connect(("127.0.0.1", port)).expect("connected");
        let (socket, _) =
            tungstenite::client(format!("ws://127.0.0.1:{port}/"), stream).expect("a handshake");
        socket
            .get_ref()
            .set_nonblocking(true)
            .expect("not blocking");
        let socket = WebSocket::from_raw_socket(
            Stream::Plain(socket.into_inner()),
            tungstenite::protocol::Role::Client,
            None,
        );
        let (wake_write, wake_read) = UnixStream::pair().expect("a pipe");
        wake_read.set_nonblocking(true).expect("not blocking");
        let shared = Arc::new(Shared {
            inbox: Mutex::new(Inbox::default()),
            arrived: Condvar::new(),
            outbox: Mutex::new(VecDeque::new()),
            wake: wake_write,
            protocol: None,
        });
        let owner = {
            let shared = Arc::clone(&shared);
            std::thread::spawn(move || {
                let before = thread_time();
                own(socket, &shared, wake_read);
                thread_time() - before
            })
        };
        let spent = owner.join().expect("the owner ended");
        server.join().expect("the server ended");
        assert!(
            spent < Duration::from_millis(100),
            "the owner spent {spent:?} of CPU in half a second"
        );
        assert!(shared.inbox().closed.is_some());
    }
}

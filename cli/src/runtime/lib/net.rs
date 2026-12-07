//! `http` and `net`: a client of the network, and a check that a door is open.
//!
//! One TLS stack serves them (and the web sockets of `ws`): `rustls` with the `ring` provider, and the
//! root certificates of the machine (the system's own list, read once), or the PEM file the call names
//! (`ca_file`). No list of roots is built in: a machine that has none says so in the failure, and
//! `ca_file` is the way out.
//!
//! A request is made on a thread of its own: the app is never held, and a task that is given up on is
//! freed at once (the connection ends by its own timeout, or when the server answers). A status is data,
//! never a failure; what fails is the connection.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use mlua::{Function, Lua, MultiValue, Table, Value};
use rustls::pki_types::{CertificateDer, pem::PemObject};
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, Transport,
};

use super::fs::{path_of, wanted};
use crate::runtime::core::Core;
use crate::runtime::failure::{Failure, machine_failure};
use crate::runtime::work::{self, Cancel, Hooks, Reply};

/// How long a connection may be made, seconds, unless the call says another time as a whole.
const CONNECT: u64 = 30;

/// The most bytes a body is kept in memory, unless the call says another number.
const MAX_BODY: u64 = 64 << 20;

/// How much of a body is read at a time.
const PIECE: usize = 64 << 10;

/// The provider the TLS of this runner is made with: `ring`, which has no post-quantum key exchange (`rustls`
/// marks its constructor so); it is the one the runner is built with, for its small size and its plain build.
#[allow(deprecated)]
pub(super) fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    static PROVIDER: OnceLock<Arc<rustls::crypto::CryptoProvider>> = OnceLock::new();
    Arc::clone(PROVIDER.get_or_init(|| Arc::new(rustls::crypto::ring::default_provider())))
}

/// The failure of a machine that has no certificates to check a server with: it says what to give.
fn no_roots(what: &str, why: Option<String>) -> Failure {
    let why = why.map_or_else(String::new, |why| format!(" ({why})"));
    Failure::new(
        "tls",
        format!(
            "{what}: this machine has no CA certificates to check a server with{why}: give `ca_file`, the path of a PEM file of them"
        ),
    )
}

/// The certificates a server is checked against: the PEM file's, or the machine's own.
pub(super) fn roots(
    what: &str,
    ca_file: Option<&Path>,
) -> Result<Arc<Vec<CertificateDer<'static>>>, Failure> {
    if let Some(path) = ca_file {
        let bytes = std::fs::read(path).map_err(|why| machine_failure(what, path, &why))?;
        let found: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(&bytes)
            .filter_map(Result::ok)
            .collect();
        if found.is_empty() {
            return Err(Failure::new(
                "tls",
                format!("{what}: {}: there is no certificate in it", path.display()),
            )
            .path(path));
        }
        return Ok(Arc::new(found));
    }
    static SYSTEM: Mutex<Option<Arc<Vec<CertificateDer<'static>>>>> = Mutex::new(None);
    let mut held = SYSTEM.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(known) = held.as_ref() {
        return Ok(Arc::clone(known));
    }
    let loaded = rustls_native_certs::load_native_certs();
    if loaded.certs.is_empty() {
        let why = loaded.errors.first().map(ToString::to_string);
        return Err(no_roots(what, why));
    }
    let all = Arc::new(loaded.certs);
    *held = Some(Arc::clone(&all));
    Ok(all)
}

/// The words of a failure of the network, in the codes the library has for them.
fn failed(what: &str, url: &str, error: ureq::Error) -> Failure {
    use ureq::Error as E;
    let (code, said): (&'static str, String) = match &error {
        E::HostNotFound => (
            "no-host",
            "the host's address could not be found".to_owned(),
        ),
        E::ConnectionFailed => ("refused", "the connection was refused".to_owned()),
        E::Timeout(_) => ("timeout", error.to_string()),
        E::Io(why)
            if why
                .get_ref()
                .is_some_and(|inner| inner.is::<rustls::Error>()) =>
        {
            ("tls", why.to_string())
        }
        E::Io(why) => match why.kind() {
            std::io::ErrorKind::ConnectionRefused => {
                ("refused", "the connection was refused".to_owned())
            }
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => {
                ("timeout", "it took too long".to_owned())
            }
            std::io::ErrorKind::NotFound => ("not-found", "there is no such socket".to_owned()),
            std::io::ErrorKind::PermissionDenied => ("denied", "it is not allowed".to_owned()),
            _ => ("io", why.to_string()),
        },
        E::BodyExceedsLimit(most) => (
            "too-large",
            format!("the body is more than the {most} bytes it may be"),
        ),
        E::Tls(_) | E::Pem(_) | E::Rustls(_) => ("tls", error.to_string()),
        E::TooManyRedirects => (
            "invalid",
            "it was sent on more times than `redirects` allows".to_owned(),
        ),
        other => ("invalid", other.to_string()),
    };
    Failure::new(code, format!("{what}: {url}: {said}"))
}

/// What a call is told to do.
struct Call {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Body,
    timeout: Option<Duration>,
    redirects: u32,
    max_body: u64,
    into: Option<PathBuf>,
    unix: Option<PathBuf>,
    ca_file: Option<PathBuf>,
    chunks: bool,
}

enum Body {
    None,
    Bytes(Vec<u8>),
    File(PathBuf),
}

/// A number option that is whole, within bounds.
fn whole(options: &Table, what: &str, key: &str, most: f64) -> mlua::Result<Option<u64>> {
    match options.get::<Option<f64>>(key)? {
        None => Ok(None),
        Some(n) if n.fract() == 0.0 && (0.0..=most).contains(&n) => Ok(Some(n as u64)),
        Some(_) => Err(crate::runtime::fault(format!(
            "{what}: {key} is a whole number from 0"
        ))),
    }
}

fn text(options: &Table, what: &str, key: &str) -> mlua::Result<Option<mlua::String>> {
    match options.get::<Value>(key)? {
        Value::Nil => Ok(None),
        Value::String(text) => Ok(Some(text)),
        _ => Err(crate::runtime::fault(format!("{what}: {key} is a text"))),
    }
}

fn call_of(core: &Core, options: &Table) -> mlua::Result<Call> {
    let what = "http.request";
    crate::runtime::options::check(what, options)?;
    let url = text(options, what, "url")?
        .ok_or_else(|| crate::runtime::fault(format!("{what}: url is required")))?
        .to_str()?
        .to_owned();
    let unix = text(options, what, "unix")?.map(|path| path_of(core, &path));
    let url = if unix.is_some() && url.starts_with('/') {
        format!("http://localhost{url}")
    } else {
        url
    };
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(crate::runtime::fault(format!(
            "{what}: url is an http:// or https:// address{}",
            if unix.is_some() {
                " (or a path, for a socket)"
            } else {
                ""
            }
        )));
    }
    if unix.is_some() && lower.starts_with("https://") {
        return Err(crate::runtime::fault(format!(
            "{what}: a socket speaks http, not https"
        )));
    }
    let method = match text(options, what, "method")? {
        None => "GET".to_owned(),
        Some(method) => {
            let method = method.to_str()?.to_ascii_uppercase();
            if method.is_empty() || !method.bytes().all(|byte| byte.is_ascii_uppercase()) {
                return Err(crate::runtime::fault(format!(
                    "{what}: method is a word such as \"GET\" or \"POST\""
                )));
            }
            method
        }
    };
    let mut headers = Vec::new();
    if let Some(table) = options.get::<Option<Table>>("headers")? {
        for pair in table.pairs::<mlua::String, mlua::String>() {
            let (name, value) = pair.map_err(|_| {
                crate::runtime::fault(format!("{what}: headers is a table of names and texts"))
            })?;
            headers.push((name.to_str()?.to_owned(), value.to_str()?.to_owned()));
        }
    }
    let bytes = text(options, what, "body")?;
    let file = text(options, what, "body_file")?;
    let body = match (bytes, file) {
        (Some(_), Some(_)) => {
            return Err(crate::runtime::fault(format!(
                "{what}: give body or body_file, not both"
            )));
        }
        (Some(bytes), None) => Body::Bytes(bytes.as_bytes().to_vec()),
        (None, Some(path)) => Body::File(path_of(core, &path)),
        (None, None) => Body::None,
    };
    let timeout = match options.get::<Option<f64>>("timeout")? {
        None => None,
        Some(seconds) if seconds.is_finite() && seconds > 0.0 => {
            Some(Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX))
        }
        Some(_) => {
            return Err(crate::runtime::fault(format!(
                "{what}: timeout is a number of seconds above 0"
            )));
        }
    };
    let on_chunk = options.get::<Value>("on_chunk")?;
    if !matches!(on_chunk, Value::Nil | Value::Function(_)) {
        return Err(crate::runtime::fault(format!(
            "{what}: on_chunk is a function"
        )));
    }
    Ok(Call {
        method,
        url,
        headers,
        body,
        timeout,
        redirects: u32::try_from(whole(options, what, "redirects", 100.0)?.unwrap_or(5))
            .unwrap_or(5),
        max_body: whole(options, what, "max_body", 9e15)?.unwrap_or(MAX_BODY),
        into: text(options, what, "into")?.map(|path| path_of(core, &path)),
        unix,
        ca_file: text(options, what, "ca_file")?.map(|path| path_of(core, &path)),
        chunks: !matches!(on_chunk, Value::Nil),
    })
}

/// A transport over a socket of the file system, for a server that listens on one.
#[derive(Debug)]
struct SocketTransport {
    stream: Arc<UnixStream>,
    buffers: LazyBuffers,
}

fn after(timeout: &NextTimeout) -> Result<Option<Duration>, ureq::Error> {
    let left: Duration = *timeout.after;
    if left.is_zero() {
        return Err(ureq::Error::Timeout(timeout.reason));
    }
    Ok(if timeout.after.is_not_happening() {
        None
    } else {
        Some(left)
    })
}

impl Transport for SocketTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        let timeout = timeout.for_write();
        self.stream.set_write_timeout(after(&timeout)?)?;
        let output = self.buffers.output().get(..amount).unwrap_or_default();
        match (&*self.stream).write_all(output) {
            Ok(()) => Ok(()),
            Err(why) if why.kind() == std::io::ErrorKind::TimedOut => {
                Err(ureq::Error::Timeout(timeout.reason))
            }
            Err(why) => Err(why.into()),
        }
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        let timeout = timeout.for_read();
        self.stream.set_read_timeout(after(&timeout)?)?;
        let input = self.buffers.input_append_buf();
        let got = match (&*self.stream).read(input) {
            Ok(got) => got,
            Err(why)
                if matches!(
                    why.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                return Err(ureq::Error::Timeout(timeout.reason));
            }
            Err(why) => return Err(why.into()),
        };
        self.buffers.input_appended(got);
        Ok(got > 0)
    }

    fn is_open(&mut self) -> bool {
        // A connection is made for each call and ended with it.
        true
    }
}

#[derive(Debug)]
struct SocketConnector(PathBuf);

impl Connector for SocketConnector {
    type Out = SocketTransport;

    fn connect(
        &self,
        _: &ConnectionDetails,
        _: Option<()>,
    ) -> Result<Option<SocketTransport>, ureq::Error> {
        let stream = UnixStream::connect(&self.0)?;
        Ok(Some(SocketTransport {
            stream: Arc::new(stream),
            buffers: LazyBuffers::new(64 << 10, 64 << 10),
        }))
    }
}

/// A file made beside the one it is for, and taken away again if it is not kept.
struct Partial {
    path: PathBuf,
    file: Option<std::fs::File>,
    kept: bool,
}

impl Partial {
    fn beside(target: &Path, what: &str) -> Result<Self, Failure> {
        let name = target.file_name().map_or_else(
            || "download".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        let dir = target
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        for attempt in 0..100u32 {
            let path = dir.join(format!(".{name}.{}-{attempt}.part", std::process::id()));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => {
                    return Ok(Self {
                        path,
                        file: Some(file),
                        kept: false,
                    });
                }
                Err(why) if why.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(why) => return Err(machine_failure(what, target, &why)),
            }
        }
        Err(Failure::new(
            "exists",
            format!(
                "{what}: {}: no name for a file beside it could be made",
                target.display()
            ),
        ))
    }

    fn keep_as(mut self, target: &Path, what: &str) -> Result<(), Failure> {
        if let Some(file) = self.file.take() {
            file.sync_all()
                .map_err(|why| machine_failure(what, target, &why))?;
        }
        std::fs::rename(&self.path, target).map_err(|why| machine_failure(what, target, &why))?;
        self.kept = true;
        Ok(())
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if !self.kept {
            self.file.take();
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Runs one call, to its end.
fn run(call: Call, cancel: &Cancel) -> Result<Reply, Failure> {
    let what = "http.request";
    let secure = call.url.to_ascii_lowercase().starts_with("https://");
    let mut config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(call.redirects)
        .max_redirects_will_error(false)
        .proxy(None)
        .user_agent(format!("pencere/{}", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(CONNECT)))
        .timeout_global(call.timeout);
    if call.unix.is_none() {
        // Always set: an `http://` address may redirect to an `https://` one, and a call that has no provider
        // and no roots of its own does not fail, it panics. Where the roots cannot be had, only a call that
        // is `https` from the start says so; one that is redirected to `https` has none and fails on it.
        let certificates: Vec<ureq::tls::Certificate<'static>> =
            match roots(what, call.ca_file.as_deref()) {
                Ok(found) => found
                    .iter()
                    .map(|der| ureq::tls::Certificate::from_der(der.as_ref()).to_owned())
                    .collect(),
                Err(failure) if secure => return Err(failure),
                Err(_) => Vec::new(),
            };
        config = config.tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::Rustls)
                .unversioned_rustls_crypto_provider(provider())
                .root_certs(ureq::tls::RootCerts::new_with_certs(&certificates))
                .build(),
        );
    }
    let config = config.build();
    if call.unix.is_none() {
        // A name that has no address is said so before anything is tried.
        let uri: ureq::http::Uri = call
            .url
            .parse()
            .map_err(|why| Failure::new("invalid", format!("{what}: {}: {why}", call.url)))?;
        let host = uri
            .host()
            .unwrap_or_default()
            .trim_matches(['[', ']'])
            .to_owned();
        let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
        let found = (host.as_str(), port)
            .to_socket_addrs()
            .is_ok_and(|mut addresses| addresses.next().is_some());
        if !found {
            return Err(Failure::new(
                "no-host",
                format!(
                    "{what}: {}: the address of {host} could not be found",
                    call.url
                ),
            ));
        }
    }
    let (agent, url) = match &call.unix {
        Some(socket) => {
            // The socket is the place; what follows the host of the address is what is asked of it.
            let rest = call
                .url
                .split_once("://")
                .and_then(|(_, rest)| rest.find('/').map(|at| rest.get(at..).unwrap_or("/")))
                .unwrap_or("/");
            (
                ureq::Agent::with_parts(
                    config,
                    SocketConnector(socket.clone()),
                    ureq::unversioned::resolver::DefaultResolver::default(),
                ),
                format!("http://localhost{rest}"),
            )
        }
        None => (ureq::Agent::new_with_config(config), call.url.clone()),
    };
    let mut builder = ureq::http::Request::builder()
        .method(call.method.as_str())
        .uri(url.as_str());
    for (name, value) in &call.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let sent = match &call.body {
        Body::None => builder.body(()).map(|request| agent.run(request)),
        Body::Bytes(bytes) => builder
            .body(bytes.as_slice())
            .map(|request| agent.run(request)),
        Body::File(path) => {
            let file =
                std::fs::File::open(path).map_err(|why| machine_failure(what, path, &why))?;
            builder.body(file).map(|request| agent.run(request))
        }
    };
    let response = match sent {
        Ok(Ok(response)) => response,
        Ok(Err(error)) => return Err(failed(what, &call.url, error)),
        Err(error) => {
            return Err(Failure::new(
                "invalid",
                format!("{what}: {}: {error}", call.url),
            ));
        }
    };
    wanted(cancel, what)?;
    let status = response.status().as_u16();
    let mut headers: Vec<(String, String)> = Vec::new();
    for (name, value) in response.headers() {
        let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
        match headers.iter_mut().find(|(known, _)| known == name.as_str()) {
            Some((_, kept)) => {
                kept.push_str(", ");
                kept.push_str(&value);
            }
            None => headers.push((name.as_str().to_owned(), value)),
        }
    }
    // A file is only made of a body that is a success: what the server says of a failure is the answer.
    let mut file = match (&call.into, (200..300).contains(&status)) {
        (Some(target), true) => Some((Partial::beside(target, what)?, target.clone())),
        _ => None,
    };
    let mut kept: Vec<u8> = Vec::new();
    let mut body = response.into_body();
    let mut reader = body.with_config().limit(u64::MAX).reader();
    let mut total: u64 = 0;
    let mut piece = vec![0u8; PIECE];
    loop {
        wanted(cancel, what)?;
        let got = match reader.read(&mut piece) {
            Ok(0) => break,
            Ok(got) => got,
            Err(why) if why.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(why) => {
                return Err(
                    match why
                        .get_ref()
                        .and_then(|inner| inner.downcast_ref::<ureq::Error>())
                    {
                        Some(_) => {
                            let inner = why
                                .into_inner()
                                .and_then(|inner| inner.downcast::<ureq::Error>().ok());
                            match inner {
                                Some(error) => failed(what, &call.url, *error),
                                None => Failure::new(
                                    "io",
                                    format!("{what}: {}: the body could not be read", call.url),
                                ),
                            }
                        }
                        None if why.kind() == std::io::ErrorKind::TimedOut => Failure::new(
                            "timeout",
                            format!("{what}: {}: it took too long", call.url),
                        ),
                        None => Failure::new("io", format!("{what}: {}: {why}", call.url)),
                    },
                );
            }
        };
        let chunk = piece.get(..got).unwrap_or_default();
        total += got as u64;
        match file.as_mut() {
            Some((partial, target)) => {
                if let Some(open) = partial.file.as_mut() {
                    open.write_all(chunk)
                        .map_err(|why| machine_failure(what, &*target, &why))?;
                }
            }
            None if !call.chunks || !(200..300).contains(&status) => {
                if total > call.max_body {
                    return Err(Failure::new(
                        "too-large",
                        format!(
                            "{what}: {}: the body is more than the {} bytes it may be here: give a larger max_body, or `into`",
                            call.url, call.max_body
                        ),
                    ));
                }
                kept.extend_from_slice(chunk);
            }
            None => {}
        }
        if call.chunks {
            let bytes = chunk.to_vec();
            let delivered = cancel.deliver(Box::new(move |lua| {
                Ok(Value::String(lua.create_string(&bytes)?))
            }));
            if !delivered {
                wanted(cancel, what)?;
            }
        }
    }
    let saved = file.is_some();
    if let Some((partial, target)) = file {
        partial.keep_as(&target, what)?;
    }
    Ok(Box::new(move |lua| {
        let result = lua.create_table()?;
        result.set("status", status)?;
        let table = lua.create_table()?;
        for (name, value) in headers {
            table.set(name, lua.create_string(value.as_bytes())?)?;
        }
        result.set("headers", table)?;
        if !saved && !(call.chunks && (200..300).contains(&status)) {
            result.set("body", lua.create_string(&kept)?)?;
        }
        Ok(MultiValue::from_iter([Value::Table(result)]))
    }))
}

/// Whether a connection to the door is made within the time.
fn reachable(host: &str, port: u16, within: Duration) -> bool {
    let Ok(addresses) = (host, port).to_socket_addrs() else {
        return false;
    };
    addresses
        .into_iter()
        .any(|address| TcpStream::connect_timeout(&address, within).is_ok())
}

pub(super) fn natives(lua: &Lua, core: &Rc<Core>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    // http.request(options) -> { status, headers, body }
    let at = Rc::clone(core);
    table.set(
        "request",
        lua.create_function(move |_, (done, options): (Function, Table)| {
            let call = call_of(&at, &options)?;
            let pieces = options.get::<Option<Function>>("on_chunk")?;
            let hooks = Hooks {
                progress: None,
                pieces,
            };
            Ok(work::start_with(&at, done, hooks, move |cancel| {
                run(call, cancel)
            }))
        })?,
    )?;
    // net.reachable(host, port[, { timeout }]) -> boolean
    let at = Rc::clone(core);
    table.set(
        "reachable",
        lua.create_function(
            move |_, (done, host, port, options): (Function, mlua::String, f64, Option<Table>)| {
                let what = "net.reachable";
                let host = host.to_str()?.to_owned();
                if !(port.fract() == 0.0 && (1.0..=65535.0).contains(&port)) {
                    return Err(crate::runtime::fault(format!(
                        "{what}: port is a whole number from 1 to 65535"
                    )));
                }
                let mut within = Duration::from_secs(1);
                if let Some(options) = &options {
                    crate::runtime::options::check(what, options)?;
                    if let Some(seconds) = options.get::<Option<f64>>("timeout")? {
                        if !(seconds.is_finite() && seconds > 0.0) {
                            return Err(crate::runtime::fault(format!(
                                "{what}: timeout is a number of seconds above 0"
                            )));
                        }
                        within = Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX);
                    }
                }
                let port = port as u16;
                Ok(work::start(&at, done, None, move |_| {
                    let open = reachable(&host, port, within);
                    let reply: Reply =
                        Box::new(move |_| Ok(MultiValue::from_iter([Value::Boolean(open)])));
                    Ok(reply)
                }))
            },
        )?,
    )?;
    Ok(table)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_machine_without_roots_says_to_give_a_file_of_them() {
        let failure = super::no_roots("ws.connect", Some("no store".to_owned()));
        let marked = failure.marked();
        assert!(marked.contains("tls"), "{marked}");
        assert!(
            marked.contains("`ca_file`")
                && marked.contains("ws.connect")
                && marked.contains("no store"),
            "{marked}"
        );
    }
}
